mod pdftotext;

use std::sync::Arc;

use facturas_backend::application::statements::banesco::BanescoTxtParser;
use facturas_backend::application::statements::bdv::BdvPdfParser;
use facturas_backend::application::statements::{
    Confidence, ParserRegistry, StatementInput, StatementParser, decode_text,
};
use facturas_backend::domain::error::{DomainResult, ErrorCode, ErrorParam};
use facturas_backend::domain::statement::{ParsedStatement, StatementFormat};

const BANESCO: &[u8] = include_bytes!("../fixtures/statements/banesco_synthetic.txt");
const BDV: &str = include_str!("../fixtures/statements/bdv_synthetic.txt");

fn banesco_input(text: &str) -> StatementInput {
    StatementInput {
        file_name: "movimientos.txt".into(),
        text: text.to_string(),
        is_pdf: false,
    }
}

fn bdv_input(text: &str) -> StatementInput {
    StatementInput {
        file_name: "estado.pdf".into(),
        text: text.to_string(),
        is_pdf: true,
    }
}

fn banesco_text() -> String {
    decode_text(BANESCO)
}

fn parse_banesco(text: &str) -> DomainResult<ParsedStatement> {
    BanescoTxtParser.parse(&banesco_input(text))
}

fn parse_bdv(text: &str) -> DomainResult<ParsedStatement> {
    BdvPdfParser.parse(&bdv_input(text))
}

#[test]
fn banesco_reads_every_row_of_a_bom_crlf_file() {
    assert!(BANESCO.starts_with(&[0xEF, 0xBB, 0xBF]));
    assert!(BANESCO.windows(2).any(|pair| pair == b"\r\n"));
    let statement = parse_banesco(&banesco_text()).unwrap();
    assert_eq!(statement.format, StatementFormat::BanescoTxt);
    assert_eq!(statement.rows.len(), 5);
    let first = &statement.rows[0];
    assert_eq!(first.booked_on.to_string(), "2026-09-02");
    assert_eq!(first.reference, "100000000001");
    assert_eq!(first.description, "COMPRA POS CTACTE");
    assert_eq!(first.amount_cents, -1_020_000);
    assert_eq!(first.balance_cents, Some(26_411_808));
    assert_eq!(first.line_no, 2);
    assert!(!first.raw_line.ends_with('\r'));
    assert_eq!(statement.rows[1].amount_cents, 10_118_100);
    assert_eq!(
        statement.rows[1].description,
        "TRFMB 0134 V000000001 JOHN DOE 4508"
    );
    // The first row has no predecessor: the opening balance is derived.
    assert_eq!(statement.opening_balance_cents, Some(27_431_808));
    assert_eq!(statement.closing_balance_cents, Some(524_908));
    assert_eq!(statement.period_from.unwrap().to_string(), "2026-09-02");
    assert_eq!(statement.period_to.unwrap().to_string(), "2026-09-07");
    statement.validate().unwrap();
}

#[test]
fn banesco_keeps_rows_that_share_a_reference_and_negative_balances() {
    let statement = parse_banesco(&banesco_text()).unwrap();
    assert_eq!(statement.rows[1].reference, statement.rows[2].reference);
    assert_eq!(statement.rows[3].balance_cents, Some(-1_475_092));
    let prints = statement.fingerprints();
    let unique: std::collections::HashSet<_> = prints.iter().collect();
    assert_eq!(unique.len(), prints.len());
}

#[test]
fn banesco_falls_back_to_latin_1() {
    let utf8 = banesco_text();
    let latin1: Vec<u8> = utf8.chars().map(|c| c as u32 as u8).collect();
    assert!(std::str::from_utf8(&latin1).is_err());
    let text = decode_text(&latin1);
    assert!(text.contains("Descripción"));
    assert_eq!(parse_banesco(&text).unwrap().rows.len(), 5);
}

#[test]
fn banesco_broken_balance_chain_names_the_line() {
    let broken = banesco_text().replace("365.249,08", "365.249,09");
    let statement = parse_banesco(&broken).unwrap();
    let failure = statement.validate().unwrap_err();
    assert_eq!(failure.code, ErrorCode::StatementValidationFailed);
    assert_eq!(failure.param(ErrorParam::Line), Some("4"));
}

#[test]
fn banesco_rejects_a_line_it_cannot_read_with_its_number() {
    let broken = format!("{}this is not a movement\r\n", banesco_text());
    let failure = parse_banesco(&broken).unwrap_err();
    assert_eq!(failure.code, ErrorCode::StatementParseFailed);
    assert_eq!(failure.param(ErrorParam::Line), Some("7"));
    // An unsigned amount is not accepted either.
    let unsigned = banesco_text().replace("+20.000,00", " 20.000,00");
    assert_eq!(
        parse_banesco(&unsigned).unwrap_err().code,
        ErrorCode::StatementParseFailed
    );
}

#[test]
fn bdv_reads_rows_across_pages_and_skips_the_opening_row() {
    let statement = parse_bdv(BDV).unwrap();
    assert_eq!(statement.format, StatementFormat::BdvPdf);
    assert_eq!(statement.rows.len(), 3);
    assert_eq!(statement.opening_balance_cents, Some(100_000));
    assert_eq!(statement.closing_balance_cents, Some(169_000));
    assert_eq!(statement.period_from.unwrap().to_string(), "2026-09-01");
    assert_eq!(statement.period_to.unwrap().to_string(), "2026-09-30");
    let debit = &statement.rows[0];
    assert_eq!(debit.reference, "9000000000001");
    assert_eq!(debit.description, "COM BANCA MOVIL BDV");
    assert_eq!(debit.amount_cents, -5_400);
    assert_eq!(debit.bank_tx_code.as_deref(), Some("ND"));
    assert_eq!(statement.rows[1].amount_cents, 100_000);
    assert_eq!(statement.rows[2].amount_cents, -25_600);
    assert_eq!(statement.total_credits_cents(), 100_000);
    assert_eq!(statement.total_debits_cents(), -31_000);
    statement.validate().unwrap();
}

#[test]
fn bdv_totals_that_do_not_match_the_rows_are_rejected() {
    for (from, to, check) in [
        (
            "1.000,00           1.500,00            1.690,00         -310,00            1.000,00",
            "1.000,00           1.500,00            1.690,00         -310,00            1.001,00",
            "credits",
        ),
        (
            "-310,00            1.000,00            3",
            "-311,00            1.000,00            3",
            "debits",
        ),
        (
            "1.000,00            3\n",
            "1.000,00            4\n",
            "count",
        ),
    ] {
        let broken = BDV.replace(from, to);
        assert_ne!(broken, BDV, "{check}");
        let failure = parse_bdv(&broken).and_then(|s| s.validate()).unwrap_err();
        assert_eq!(failure.code, ErrorCode::StatementTotalsMismatch, "{check}");
        assert_eq!(failure.param(ErrorParam::Check), Some(check));
    }
    let opening = BDV.replace(
        "0,00                0,00               1.000,00\n",
        "0,00                0,00               1.001,00\n",
    );
    assert_eq!(
        parse_bdv(&opening).unwrap_err().param(ErrorParam::Check),
        Some("opening_balance")
    );
}

#[test]
fn bdv_broken_chain_and_missing_totals_fail() {
    let chain = BDV.replace("1.946,00", "1.947,00");
    assert_eq!(
        parse_bdv(&chain).unwrap().validate().unwrap_err().code,
        ErrorCode::StatementValidationFailed
    );
    let no_totals = BDV.replace("Total transacciones", "Total otra cosa");
    assert_eq!(
        parse_bdv(&no_totals).unwrap_err().code,
        ErrorCode::StatementParseFailed
    );
}

#[test]
fn the_dot_decimal_interest_line_does_not_disturb_the_rows() {
    // "0.00" appears in the interests line; it must not become a row.
    assert!(BDV.contains("0.00"));
    assert_eq!(parse_bdv(BDV).unwrap().rows.len(), 3);
}

#[test]
fn the_registry_detects_the_format_by_confidence() {
    let registry = ParserRegistry::standard();
    let banesco = registry.detect(&banesco_input(&banesco_text())).unwrap();
    assert_eq!(banesco.format(), StatementFormat::BanescoTxt);
    let bdv = registry.detect(&bdv_input(BDV)).unwrap();
    assert_eq!(bdv.format(), StatementFormat::BdvPdf);
    assert!(
        registry
            .detect(&banesco_input("hello,world\n1,2\n"))
            .is_none()
    );
    assert!(registry.detect(&banesco_input("")).is_none());
    // A PDF whose text is a Banesco listing is not a Banesco TXT.
    assert!(registry.detect(&bdv_input(&banesco_text())).is_none());
}

#[test]
fn an_explicit_format_overrides_detection() {
    let registry = ParserRegistry::standard();
    let input = banesco_input(&banesco_text());
    let forced = registry
        .select(&input, Some(StatementFormat::BdvPdf))
        .unwrap();
    assert_eq!(forced.format(), StatementFormat::BdvPdf);
    let detected = registry.select(&input, None).unwrap();
    assert_eq!(detected.format(), StatementFormat::BanescoTxt);
    let failure = registry
        .select(&banesco_input("nothing"), None)
        .err()
        .unwrap();
    assert_eq!(failure.code, ErrorCode::StatementUnsupportedFormat);
    assert!(
        ParserRegistry::new()
            .select(&input, Some(StatementFormat::BdvPdf))
            .is_err()
    );
}

/// A future format needs only a parser and a registration.
struct Sure(StatementFormat, u8);

impl StatementParser for Sure {
    fn format(&self) -> StatementFormat {
        self.0
    }

    fn sniff(&self, _input: &StatementInput) -> Confidence {
        Confidence(self.1)
    }

    fn parse(&self, _input: &StatementInput) -> DomainResult<ParsedStatement> {
        unreachable!("only detection is exercised")
    }
}

#[test]
fn the_registry_picks_the_most_confident_parser_above_the_threshold() {
    let registry = ParserRegistry::new()
        .with(Arc::new(Sure(StatementFormat::BanescoTxt, 49)))
        .with(Arc::new(Sure(StatementFormat::BdvPdf, 60)));
    let input = banesco_input("x");
    assert_eq!(
        registry.detect(&input).unwrap().format(),
        StatementFormat::BdvPdf
    );
    let registry = registry.with(Arc::new(Sure(StatementFormat::BanescoTxt, 80)));
    assert_eq!(
        registry.detect(&input).unwrap().format(),
        StatementFormat::BanescoTxt
    );
    let below = ParserRegistry::new().with(Arc::new(Sure(StatementFormat::BdvPdf, 49)));
    assert!(below.detect(&input).is_none());
}

#[test]
fn overlapping_files_share_fingerprints() {
    let full = parse_banesco(&banesco_text()).unwrap();
    let text = banesco_text();
    let mut lines = text.lines();
    let header = lines.next().unwrap();
    let tail: Vec<&str> = lines.skip(2).collect();
    let partial = parse_banesco(&format!("{header}\r\n{}\r\n", tail.join("\r\n"))).unwrap();
    assert_eq!(partial.rows.len(), 3);
    let full_prints = full.fingerprints();
    assert_eq!(&full_prints[2..], partial.fingerprints().as_slice());
}

fn parsed_row(
    line_no: usize,
    reference: &str,
    description: &str,
    amount_cents: i64,
    balance_cents: Option<i64>,
) -> facturas_backend::domain::statement::ParsedRow {
    facturas_backend::domain::statement::ParsedRow {
        line_no,
        booked_on: chrono::NaiveDate::from_ymd_opt(2026, 11, 24).unwrap(),
        reference: reference.into(),
        description: description.into(),
        amount_cents,
        balance_cents,
        bank_tx_code: None,
        raw_line: String::new(),
    }
}

fn parsed(rows: Vec<facturas_backend::domain::statement::ParsedRow>) -> ParsedStatement {
    ParsedStatement {
        format: StatementFormat::BanescoTxt,
        period_from: None,
        period_to: None,
        opening_balance_cents: None,
        closing_balance_cents: None,
        declared: None,
        rows,
    }
}

#[test]
fn the_same_movement_keeps_its_fingerprint_whatever_the_running_balance_or_description() {
    let first = parsed(vec![parsed_row(1, "0363", "PAGO MOVIL", -500, Some(9_500))]);
    let reordered = parsed(vec![parsed_row(
        7,
        "0363",
        "PAGO MOVIL 4508",
        -500,
        Some(1_200),
    )]);
    assert_eq!(first.fingerprints(), reordered.fingerprints());
    let other_amount = parsed(vec![parsed_row(1, "0363", "PAGO MOVIL", -501, Some(9_500))]);
    assert_ne!(first.fingerprints(), other_amount.fingerprints());
}

#[test]
fn identical_rows_of_one_file_stay_distinct_through_an_occurrence_index() {
    let file = parsed(vec![
        parsed_row(1, "0424", "MOVISTAR", -20_000, Some(56_477)),
        parsed_row(2, "0424", "MOVISTAR", -20_000, Some(36_477)),
    ]);
    let prints = file.fingerprints();
    assert_ne!(prints[0], prints[1]);
    // A later file that carries only the first charge dedupes against it.
    let later = parsed(vec![parsed_row(4, "0424", "MOVISTAR", -20_000, Some(99))]);
    assert_eq!(later.fingerprints()[0], prints[0]);
}

#[test]
fn rows_without_a_balance_dedupe_against_themselves_and_later_imports() {
    let bare = parsed(vec![
        parsed_row(1, "9", "A", -100, None),
        parsed_row(2, "9", "A", -100, None),
    ]);
    let prints = bare.fingerprints();
    assert_ne!(prints[0], prints[1]);
    let again = parsed(vec![
        parsed_row(5, "9", "A", -100, None),
        parsed_row(6, "9", "A", -100, None),
    ]);
    assert_eq!(again.fingerprints(), prints);
    let with_balance = parsed(vec![parsed_row(1, "9", "A", -100, Some(5))]);
    assert_eq!(with_balance.fingerprints()[0], prints[0]);
}

#[test]
fn the_fingerprint_is_the_sha256_of_date_reference_amount_and_occurrence() {
    use facturas_backend::domain::statement::hash_hex;
    let file = parsed(vec![
        parsed_row(1, "R", "D", -100, Some(1)),
        parsed_row(2, "R", "D", -100, Some(2)),
    ]);
    let prints = file.fingerprints();
    assert_eq!(prints[0], hash_hex("2026-11-24|R|-100|0"));
    assert_eq!(prints[1], hash_hex("2026-11-24|R|-100|1"));
}
