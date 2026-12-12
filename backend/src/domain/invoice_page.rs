//! The paged invoice list and the dashboard summary: what the browser used to
//! compute over the full lists of an account, computed here over the same
//! notes with the same rules.
//!
//! Every amount comes from `Invoice::totals()` (so each note uses its own
//! rounding version) and every sum across notes from `DisplayTotals` /
//! `round_sum`; nothing here is a second way to compute a total.

use std::cmp::Ordering;

use chrono::{Datelike, NaiveDate};
use serde::Deserialize;

use super::error::{DomainResult, ErrorCode};
use super::invoice::{DisplayTotals, Invoice, InvoiceFilter, InvoiceFilterInput, InvoiceStatus};
use super::money::round_sum;

/// Rows of a page when the request names none.
pub const DEFAULT_PAGE_SIZE: u32 = 25;
/// The most rows a page may hold; a larger `page_size` is cut to it.
pub const MAX_PAGE_SIZE: u32 = 100;
/// The most ids a page answer carries for the whole filtered set (the same
/// bound as the most notes one export takes).
pub const MAX_PAGE_IDS: usize = 500;
/// How many of the latest notes the summary lists.
pub const RECENT_COUNT: usize = 6;
/// How many months the summary's series covers, the month of `today` last.
pub const SERIES_MONTHS: u32 = 6;

/// The order of a page: the column, ascending or descending. Ties are broken
/// by id, in the same direction, so a page boundary never moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvoiceSort {
    DateAsc,
    /// Date, then id, newest first: the order of the full list.
    #[default]
    DateDesc,
    NumberAsc,
    NumberDesc,
    ClientAsc,
    ClientDesc,
    TotalAsc,
    TotalDesc,
}

/// What a request for a page says, as it came in.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct InvoicePageInput {
    pub filter: InvoiceFilterInput,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
    pub sort: InvoiceSort,
}

/// A validated request for a page; `page` starts at 1.
#[derive(Debug, Clone, PartialEq)]
pub struct PageRequest {
    pub page: u32,
    pub page_size: u32,
    pub sort: InvoiceSort,
}

impl InvoicePageInput {
    /// The filter the full list would use, and the page asked for. A `page`
    /// or `page_size` of 0 is refused; a `page_size` above the cap is cut.
    pub fn prepare(&self) -> DomainResult<(InvoiceFilter, PageRequest)> {
        let filter = self.filter.prepare()?;
        let page = self.page.unwrap_or(1);
        let page_size = self.page_size.unwrap_or(DEFAULT_PAGE_SIZE);
        if page == 0 || page_size == 0 {
            return Err(ErrorCode::RequestInvalidQuery.into());
        }
        Ok((
            filter,
            PageRequest {
                page,
                page_size: page_size.min(MAX_PAGE_SIZE),
                sort: self.sort,
            },
        ))
    }
}

/// A note of the filtered set with the name the client sort reads.
#[derive(Debug, Clone, PartialEq)]
pub struct InvoiceEntry {
    pub invoice: Invoice,
    pub client_name: String,
}

/// Everything about the filtered set that a page answer carries.
#[derive(Debug, Clone, PartialEq)]
pub struct PageSlice {
    /// How many notes the filter matches.
    pub count: usize,
    /// Display totals of every matching note (voided ones included, as the
    /// list header always showed them).
    pub totals: DisplayTotals,
    /// Ids of the matching notes in the requested order, at most
    /// `MAX_PAGE_IDS`.
    pub ids: Vec<i64>,
    /// Whether `ids` was cut at the cap.
    pub ids_truncated: bool,
    /// Ids of the notes of the page, in the requested order.
    pub page_ids: Vec<i64>,
}

/// Orders the filtered set, counts it, totals it and cuts the page.
pub fn arrange(
    entries: &[InvoiceEntry],
    request: &PageRequest,
    display_currency: &str,
) -> PageSlice {
    let mut order: Vec<usize> = (0..entries.len()).collect();
    // The total a note sorts by is its total before withholdings, in its own
    // currency (never converted), as the browser sorted the column.
    let totals: Vec<f64> = match request.sort {
        InvoiceSort::TotalAsc | InvoiceSort::TotalDesc => entries
            .iter()
            .map(|entry| entry.invoice.totals().total)
            .collect(),
        _ => Vec::new(),
    };
    let (descending, by) = match request.sort {
        InvoiceSort::DateAsc => (false, Column::Date),
        InvoiceSort::DateDesc => (true, Column::Date),
        InvoiceSort::NumberAsc => (false, Column::Number),
        InvoiceSort::NumberDesc => (true, Column::Number),
        InvoiceSort::ClientAsc => (false, Column::Client),
        InvoiceSort::ClientDesc => (true, Column::Client),
        InvoiceSort::TotalAsc => (false, Column::Total),
        InvoiceSort::TotalDesc => (true, Column::Total),
    };
    order.sort_by(|&a, &b| {
        let (left, right) = (&entries[a], &entries[b]);
        let by_column = match by {
            Column::Date => left.invoice.date.cmp(&right.invoice.date),
            Column::Number => {
                natural_cmp(&left.invoice.invoice_number, &right.invoice.invoice_number)
            }
            Column::Client => natural_cmp(&left.client_name, &right.client_name),
            Column::Total => totals[a].total_cmp(&totals[b]),
        };
        let by_column = if descending {
            by_column.reverse()
        } else {
            by_column
        };
        // A tie is newest first whatever the column and the direction, as the
        // browser's stable sort left it over the list's own order.
        by_column
            .then(right.invoice.date.cmp(&left.invoice.date))
            .then(right.invoice.id.cmp(&left.invoice.id))
    });
    let ids_truncated = order.len() > MAX_PAGE_IDS;
    let ids = order
        .iter()
        .take(MAX_PAGE_IDS)
        .map(|&index| entries[index].invoice.id)
        .collect();
    let start = (request.page as usize - 1).saturating_mul(request.page_size as usize);
    let page_ids = order
        .iter()
        .skip(start)
        .take(request.page_size as usize)
        .map(|&index| entries[index].invoice.id)
        .collect();
    PageSlice {
        count: entries.len(),
        totals: DisplayTotals::of(entries.iter().map(|entry| &entry.invoice), display_currency),
        ids,
        ids_truncated,
        page_ids,
    }
}

#[derive(Clone, Copy)]
enum Column {
    Date,
    Number,
    Client,
    Total,
}

/// The ordering of `localeCompare(b, undefined, { numeric: true,
/// sensitivity: 'base' })` for the texts of invoice numbers and client names:
/// case and accents do not matter, and a run of digits compares by value.
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let mut left = a.chars().map(fold).peekable();
    let mut right = b.chars().map(fold).peekable();
    loop {
        match (left.peek().copied(), right.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let x = digit_run(&mut left);
                let y = digit_run(&mut right);
                let x = x.trim_start_matches('0');
                let y = y.trim_start_matches('0');
                let order = x.len().cmp(&y.len()).then_with(|| x.cmp(y));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(x), Some(y)) => {
                if x != y {
                    return x.cmp(&y);
                }
                left.next();
                right.next();
            }
        }
    }
}

fn digit_run(chars: &mut std::iter::Peekable<impl Iterator<Item = char>>) -> String {
    let mut run = String::new();
    while let Some(digit) = chars.next_if(char::is_ascii_digit) {
        run.push(digit);
    }
    run
}

/// Lower case, and the accents of the Latin letters of Spanish text dropped.
fn fold(c: char) -> char {
    let lower = c.to_lowercase().next().unwrap_or(c);
    match lower {
        'á' | 'à' | 'â' | 'ä' => 'a',
        'é' | 'è' | 'ê' | 'ë' => 'e',
        'í' | 'ì' | 'î' | 'ï' => 'i',
        'ó' | 'ò' | 'ô' | 'ö' => 'o',
        'ú' | 'ù' | 'û' | 'ü' => 'u',
        'ñ' => 'n',
        'ç' => 'c',
        other => other,
    }
}

/// The month window and balances the dashboard shows for one direction.
#[derive(Debug, Clone, PartialEq)]
pub struct DirectionSummary {
    /// Every note of the direction, voided ones included.
    pub count: usize,
    /// Notes of the month of `today` that are not voided.
    pub month_count: usize,
    pub month: DisplayTotals,
    /// Not voided.
    pub total: DisplayTotals,
    /// Only pending notes.
    pub pending: DisplayTotals,
    /// The last `SERIES_MONTHS` months, oldest first.
    pub monthly: Vec<MonthTotal>,
    /// The latest notes of this direction, newest first.
    pub recent_ids: Vec<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MonthTotal {
    pub year: i32,
    /// 1 to 12.
    pub month: u32,
    /// The net due of the month's notes that convert to the display currency.
    pub total: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DashboardSummary {
    pub display_currency: String,
    pub today: NaiveDate,
    /// Some note that counts could not be converted to the display currency.
    pub partly_converted: bool,
    /// Receivable minus payable, in the display currency.
    pub net_balance: f64,
    pub issued: DirectionSummary,
    pub received: DirectionSummary,
    /// The latest notes of both directions together, newest first.
    pub recent_ids: Vec<i64>,
}

/// The figures of the dashboard for `today`, from every note of each
/// direction (each list in the order the full list answers it).
pub fn summarize(
    issued: &[Invoice],
    received: &[Invoice],
    display_currency: &str,
    today: NaiveDate,
) -> DashboardSummary {
    let code = display_currency.trim();
    let months = series_months(today);
    let issued_summary = summarize_direction(issued, code, today, &months);
    let received_summary = summarize_direction(received, code, today, &months);
    let counts = |invoice: &&Invoice| counts_on_dashboard(invoice);
    let partly_converted = issued
        .iter()
        .chain(received)
        .filter(counts)
        .any(|invoice| invoice.total_in(code).is_none());
    let mut recent: Vec<&Invoice> = issued.iter().chain(received).collect();
    DashboardSummary {
        display_currency: code.to_string(),
        today,
        partly_converted,
        net_balance: round_sum(issued_summary.total.converted - received_summary.total.converted),
        recent_ids: latest(&mut recent),
        issued: issued_summary,
        received: received_summary,
    }
}

/// What the dashboard still counts: a voided note is neither billed nor owed.
fn counts_on_dashboard(invoice: &Invoice) -> bool {
    invoice.status != InvoiceStatus::Voided
}

fn in_month(invoice: &Invoice, year: i32, month: u32) -> bool {
    invoice.date.year() == year && invoice.date.month() == month
}

/// The `SERIES_MONTHS` months ending with the month of `today`, oldest first.
fn series_months(today: NaiveDate) -> Vec<(i32, u32)> {
    let current = today.year() * 12 + today.month0() as i32;
    (0..SERIES_MONTHS as i32)
        .rev()
        .map(|back| {
            let index = current - back;
            (index.div_euclid(12), index.rem_euclid(12) as u32 + 1)
        })
        .collect()
}

/// The ids of the latest `RECENT_COUNT` notes, newest first, ties by id.
fn latest(notes: &mut [&Invoice]) -> Vec<i64> {
    notes.sort_by(|a, b| b.date.cmp(&a.date).then(b.id.cmp(&a.id)));
    notes
        .iter()
        .take(RECENT_COUNT)
        .map(|invoice| invoice.id)
        .collect()
}

fn summarize_direction(
    invoices: &[Invoice],
    code: &str,
    today: NaiveDate,
    months: &[(i32, u32)],
) -> DirectionSummary {
    let counted: Vec<&Invoice> = invoices.iter().filter(|i| counts_on_dashboard(i)).collect();
    let this_month: Vec<&Invoice> = counted
        .iter()
        .copied()
        .filter(|invoice| in_month(invoice, today.year(), today.month()))
        .collect();
    let monthly = months
        .iter()
        .map(|&(year, month)| MonthTotal {
            year,
            month,
            total: counted
                .iter()
                .filter(|invoice| in_month(invoice, year, month))
                .fold(0.0, |sum, invoice| match invoice.total_in(code) {
                    Some(value) => round_sum(sum + value),
                    None => sum,
                }),
        })
        .collect();
    let mut every: Vec<&Invoice> = invoices.iter().collect();
    DirectionSummary {
        count: invoices.len(),
        month_count: this_month.len(),
        month: DisplayTotals::of(this_month, code),
        total: DisplayTotals::of(counted.iter().copied(), code),
        pending: DisplayTotals::of(
            counted
                .iter()
                .copied()
                .filter(|invoice| invoice.status == InvoiceStatus::Pending),
            code,
        ),
        monthly,
        recent_ids: latest(&mut every),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::amounts_in::AmountsIn;
    use crate::domain::invoice::{InvoiceDirection, InvoiceItem, InvoiceTax, InvoiceWithholding};
    use crate::domain::money::AmountsVersion;
    use crate::domain::withholding::WithholdingBase;

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    /// The `invoice(date, price, fields)` helper of the web tests: one line of
    /// quantity 1, USD with USD rate 1, pending, current rounding.
    fn note(date: &str, price: f64) -> Invoice {
        Invoice {
            id: 0,
            direction: InvoiceDirection::Issued,
            invoice_number: String::new(),
            supplier_reference: None,
            fiscal: true,
            date: day(date),
            client_id: 0,
            notes: String::new(),
            currency_code: "USD".into(),
            currency_symbol: "$".into(),
            exchange_rate: 1.0,
            exchange_rate_source: None,
            rate_currency_code: "USD".into(),
            rate_currency_symbol: "$".into(),
            amounts_in: AmountsIn::Invoice,
            attach_pdf: true,
            amounts_version: AmountsVersion::CURRENT,
            status: InvoiceStatus::Pending,
            items: vec![InvoiceItem::new("x", 1.0, price)],
            taxes: vec![],
            withholdings: vec![],
        }
    }

    fn euros(mut invoice: Invoice) -> Invoice {
        invoice.currency_code = "EUR".into();
        invoice.currency_symbol = "€".into();
        invoice.rate_currency_code = "EUR".into();
        invoice
    }

    fn with_status(mut invoice: Invoice, status: InvoiceStatus) -> Invoice {
        invoice.status = status;
        invoice
    }

    fn received(mut invoice: Invoice) -> Invoice {
        invoice.direction = InvoiceDirection::Received;
        invoice
    }

    fn with_id(mut invoice: Invoice, id: i64) -> Invoice {
        invoice.id = id;
        invoice
    }

    fn summary_of(issued: &[Invoice], received: &[Invoice], today: &str) -> DashboardSummary {
        summarize(issued, received, "USD", day(today))
    }

    fn months(summary: &DirectionSummary) -> Vec<(i32, u32)> {
        summary.monthly.iter().map(|m| (m.year, m.month)).collect()
    }

    fn series(summary: &DirectionSummary) -> Vec<f64> {
        summary.monthly.iter().map(|m| m.total).collect()
    }

    // Ported from web-svelte/src/lib/ui/views/parts/dashboard.test.ts

    #[test]
    fn the_last_six_months_run_oldest_first_across_years() {
        let summary = summary_of(&[], &[], "2026-03-31");
        assert_eq!(
            months(&summary.issued),
            vec![
                (2025, 10),
                (2025, 11),
                (2025, 12),
                (2026, 1),
                (2026, 2),
                (2026, 3)
            ]
        );
        assert_eq!(months(&summary.received), months(&summary.issued));
    }

    #[test]
    fn the_series_ends_with_the_month_of_today_at_a_year_boundary() {
        let december = summary_of(&[], &[], "2026-12-31");
        assert_eq!(
            months(&december.issued),
            vec![
                (2026, 7),
                (2026, 8),
                (2026, 9),
                (2026, 10),
                (2026, 11),
                (2026, 12)
            ]
        );
        let january = summary_of(&[], &[], "2027-01-01");
        assert_eq!(january.issued.monthly[5].month, 1);
        assert_eq!(january.issued.monthly[5].year, 2027);
        assert_eq!(january.issued.monthly[0].month, 8);
    }

    #[test]
    fn a_month_is_taken_from_the_date_prefix_at_its_boundaries() {
        let list = [note("2026-11-01", 1.0), note("2026-10-31", 1.0)];
        let summary = summary_of(&list, &[], "2026-11-15");
        assert_eq!(summary.issued.month_count, 1);
        let last_day = summary_of(&list, &[], "2026-10-31");
        assert_eq!(last_day.issued.month_count, 1);
    }

    #[test]
    fn each_month_sums_in_the_currency_skipping_what_cannot_be_converted() {
        let list = [
            note("2026-11-02", 10.105),
            note("2026-11-20", 5.0),
            note("2026-10-05", 7.0),
            euros(note("2026-11-03", 100.0)),
        ];
        let summary = summary_of(&list, &[], "2026-11-21");
        assert_eq!(
            series(&summary.issued),
            vec![0.0, 0.0, 0.0, 0.0, 7.0, 15.11]
        );
    }

    #[test]
    fn the_caption_flag_says_whether_every_counted_amount_is_in_the_currency() {
        assert!(!summary_of(&[note("2026-11-02", 1.0)], &[], "2026-11-21").partly_converted);
        assert!(summary_of(&[euros(note("2026-11-02", 1.0))], &[], "2026-11-21").partly_converted);
        let voided_euros = with_status(euros(note("2026-11-03", 10.0)), InvoiceStatus::Voided);
        assert!(
            !summary_of(&[note("2026-11-02", 1.0), voided_euros], &[], "2026-11-21")
                .partly_converted
        );
        // Either direction counts: the caption covers both lists.
        let payable = received(euros(note("2026-11-02", 1.0)));
        assert!(summary_of(&[note("2026-11-02", 1.0)], &[payable], "2026-11-21").partly_converted);
    }

    fn per_direction() -> (Vec<Invoice>, Vec<Invoice>) {
        let issued = vec![
            note("2026-11-02", 100.0),
            with_status(note("2026-10-05", 50.0), InvoiceStatus::Paid),
            euros(note("2026-11-03", 10.0)),
        ];
        let received = vec![
            received(note("2026-11-04", 30.0)),
            with_status(received(note("2026-11-05", 20.0)), InvoiceStatus::Paid),
        ];
        (issued, received)
    }

    fn other(code: &str, symbol: &str, amount: f64) -> crate::domain::invoice::CurrencyAmount {
        crate::domain::invoice::CurrencyAmount {
            code: code.into(),
            symbol: symbol.into(),
            amount,
        }
    }

    #[test]
    fn a_direction_summarizes_the_month_the_total_and_what_is_pending() {
        let (issued, received) = per_direction();
        let summary = summary_of(&issued, &received, "2026-11-21").issued;
        assert_eq!(summary.month_count, 2);
        assert_eq!(summary.month.converted, 100.0);
        assert_eq!(summary.month.others, vec![other("EUR", "€", 10.0)]);
        assert_eq!(summary.total.converted, 150.0);
        assert_eq!(summary.pending.converted, 100.0);
        assert_eq!(summary.pending.others, vec![other("EUR", "€", 10.0)]);
    }

    #[test]
    fn the_directions_are_independent_and_the_balance_is_receivable_minus_payable() {
        let (issued, received) = per_direction();
        let summary = summary_of(&issued, &received, "2026-11-21");
        let payable = &summary.received;
        assert_eq!(payable.month.converted, 50.0);
        assert_eq!(payable.total.converted, 50.0);
        assert_eq!(payable.pending.converted, 30.0);
        assert_eq!(summary.net_balance, 100.0);
        // The same figures with the lists swapped give the opposite sign.
        let swapped = summary_of(
            &received
                .iter()
                .cloned()
                .map(|mut i| {
                    i.direction = InvoiceDirection::Issued;
                    i
                })
                .collect::<Vec<_>>(),
            &issued,
            "2026-11-21",
        );
        assert_eq!(swapped.net_balance, -100.0);
    }

    #[test]
    fn voided_notes_leave_the_month_the_total_the_balance_and_the_series() {
        let (mut issued, mut received_list) = per_direction();
        issued.push(with_status(
            note("2026-11-06", 999.0),
            InvoiceStatus::Voided,
        ));
        received_list.push(with_status(
            received(note("2026-11-07", 888.0)),
            InvoiceStatus::Voided,
        ));
        let summary = summary_of(&issued, &received_list, "2026-11-21");
        assert_eq!(summary.issued.month_count, 2);
        assert_eq!(summary.issued.month.converted, 100.0);
        assert_eq!(summary.issued.total.converted, 150.0);
        assert_eq!(summary.received.total.converted, 50.0);
        assert_eq!(summary.net_balance, 100.0);
        assert_eq!(
            series(&summary.issued),
            vec![0.0, 0.0, 0.0, 0.0, 50.0, 100.0]
        );
        assert_eq!(
            series(&summary.received),
            vec![0.0, 0.0, 0.0, 0.0, 0.0, 50.0]
        );
        // The count of a direction still includes them.
        assert_eq!(summary.issued.count, 4);
        assert_eq!(summary.received.count, 3);
    }

    #[test]
    fn an_empty_direction_is_all_zeros() {
        let summary = summary_of(&[], &[], "2026-11-21").issued;
        assert_eq!(summary.count, 0);
        assert_eq!(summary.month_count, 0);
        assert_eq!(summary.month.converted, 0.0);
        assert_eq!(summary.pending.converted, 0.0);
        assert!(summary.recent_ids.is_empty());
    }

    #[test]
    fn the_net_due_after_withholdings_is_what_sums_and_charts() {
        let mut withheld = note("2026-11-02", 100.0);
        withheld.withholdings = vec![InvoiceWithholding::new(
            Some(1),
            "ISLR",
            10.0,
            WithholdingBase::Subtotal,
        )];
        let summary = summary_of(&[withheld], &[], "2026-11-21").issued;
        assert_eq!(summary.total.converted, 90.0);
        assert_eq!(summary.monthly[5].total, 90.0);
    }

    #[test]
    fn an_amount_converts_through_its_own_rate_and_groups_the_others_by_currency() {
        let mut bolivares = note("2026-11-02", 0.0);
        bolivares.currency_code = "VES".into();
        bolivares.currency_symbol = "Bs".into();
        bolivares.exchange_rate = 40.0;
        bolivares.items = vec![InvoiceItem::new("x", 2.0, 400.0)];
        let mut other_rate = bolivares.clone();
        other_rate.exchange_rate = 20.0;
        let mut gbp = euros(note("2026-11-02", 3.0));
        gbp.currency_code = "gbp".into();
        gbp.rate_currency_code = "GBP".into();
        gbp.currency_symbol = "£".into();
        let summary = summary_of(
            &[bolivares, other_rate, gbp, euros(note("2026-11-03", 7.5))],
            &[],
            "2026-11-21",
        );
        // 800 Bs at 40 per dollar is 20 USD, at 20 per dollar is 40 USD.
        assert_eq!(summary.issued.total.converted, 60.0);
        assert_eq!(
            summary.issued.total.others,
            vec![other("EUR", "€", 7.5), other("GBP", "£", 3.0)]
        );
        assert!(summary.partly_converted);
    }

    #[test]
    fn a_half_cent_follows_the_rounding_version_of_each_note() {
        let half = |version| {
            let mut invoice = note("2026-11-02", 2.9);
            invoice.taxes = vec![InvoiceTax::new(None, "IVA", 5.0)];
            invoice.amounts_version = version;
            invoice
        };
        let summary = summary_of(
            &[half(AmountsVersion::V1), half(AmountsVersion::V2)],
            &[],
            "2026-11-21",
        );
        // 3.04 with version 1 and 3.05 with version 2.
        assert_eq!(summary.issued.total.converted, 6.09);
    }

    #[test]
    fn the_latest_notes_are_newest_first_with_ties_by_id_and_per_direction_too() {
        let issued = vec![
            with_id(note("2026-11-02", 1.0), 1),
            with_id(note("2026-11-05", 1.0), 2),
        ];
        let received_list = vec![
            with_id(received(note("2026-11-03", 1.0)), 3),
            with_id(received(note("2026-11-05", 1.0)), 4),
        ];
        let summary = summary_of(&issued, &received_list, "2026-11-21");
        assert_eq!(summary.recent_ids, vec![4, 2, 3, 1]);
        assert_eq!(summary.issued.recent_ids, vec![2, 1]);
        assert_eq!(summary.received.recent_ids, vec![4, 3]);
    }

    #[test]
    fn only_the_six_latest_notes_are_listed_and_voided_ones_are_not_skipped() {
        let issued: Vec<Invoice> = (1..=9)
            .map(|id| with_id(note(&format!("2026-11-{id:02}"), 1.0), id))
            .collect();
        let summary = summary_of(&issued, &[], "2026-11-21");
        assert_eq!(summary.recent_ids, vec![9, 8, 7, 6, 5, 4]);
        let voided = vec![
            with_id(
                with_status(note("2026-11-09", 1.0), InvoiceStatus::Voided),
                10,
            ),
            with_id(note("2026-11-01", 1.0), 1),
        ];
        assert_eq!(
            summary_of(&voided, &[], "2026-11-21").issued.recent_ids,
            vec![10, 1]
        );
    }

    /// The browser's rules for a `today` that is a leap day and for notes the
    /// date of which is after it: a note of a later month is in no month of
    /// the window (the window ends with the month of `today`) and not in the
    /// month's count, but it is in `total` (every counted note is), because
    /// the browser only tests the `YYYY-MM` prefix and never compares a date
    /// with `today`.
    #[test]
    fn a_leap_day_and_notes_dated_after_today() {
        let list = [
            note("2028-02-29", 10.0),
            note("2028-03-01", 20.0),
            note("2027-09-01", 40.0),
            with_status(note("2028-02-29", 80.0), InvoiceStatus::Voided),
        ];
        let summary = summary_of(&list, &[], "2028-02-29").issued;
        assert_eq!(summary.month_count, 1);
        assert_eq!(summary.month.converted, 10.0);
        assert_eq!(summary.total.converted, 70.0);
        assert_eq!(
            months(&summary),
            vec![
                (2027, 9),
                (2027, 10),
                (2027, 11),
                (2027, 12),
                (2028, 1),
                (2028, 2)
            ]
        );
        assert_eq!(series(&summary), vec![40.0, 0.0, 0.0, 0.0, 0.0, 10.0]);
        assert_eq!(summary.count, 4);
    }

    // The list header and the page

    fn entry(id: i64, date: &str, number: &str, client: &str, price: f64) -> InvoiceEntry {
        let mut invoice = note(date, price);
        invoice.id = id;
        invoice.invoice_number = number.into();
        InvoiceEntry {
            invoice,
            client_name: client.into(),
        }
    }

    fn request(sort: InvoiceSort, page: u32, page_size: u32) -> PageRequest {
        PageRequest {
            page,
            page_size,
            sort,
        }
    }

    fn entries() -> Vec<InvoiceEntry> {
        // The order the full list answers: date, then id, newest first.
        vec![
            entry(5, "2026-03-01", "10", "beta", 30.0),
            entry(4, "2026-02-01", "9", "Álvaro", 5.0),
            entry(3, "2026-02-01", "2", "alvaro", 5.0),
            entry(2, "2026-01-01", "NF-000001", "Zeta", 100.0),
            entry(1, "2026-01-01", "1", "acme", 5.0),
        ]
    }

    fn ids(sort: InvoiceSort) -> Vec<i64> {
        arrange(&entries(), &request(sort, 1, 100), "USD").ids
    }

    #[test]
    fn the_default_order_is_date_then_id_newest_first() {
        assert_eq!(InvoiceSort::default(), InvoiceSort::DateDesc);
        assert_eq!(ids(InvoiceSort::DateDesc), vec![5, 4, 3, 2, 1]);
    }

    #[test]
    fn a_tie_is_newest_first_in_both_directions_of_the_date_order() {
        // Notes 1 and 2 share a date, 3 and 4 too: the id is descending either way.
        assert_eq!(ids(InvoiceSort::DateAsc), vec![2, 1, 4, 3, 5]);
        assert_eq!(ids(InvoiceSort::DateDesc), vec![5, 4, 3, 2, 1]);
    }

    #[test]
    fn numbers_sort_naturally_and_a_tie_is_newest_first_in_both_directions() {
        assert_eq!(ids(InvoiceSort::NumberAsc), vec![1, 3, 4, 5, 2]);
        assert_eq!(ids(InvoiceSort::NumberDesc), vec![2, 5, 4, 3, 1]);
        let mut tied = entries();
        for entry in &mut tied {
            entry.invoice.invoice_number = "7".into();
        }
        // Every number ties: the order is the date descending, then id descending.
        for sort in [InvoiceSort::NumberAsc, InvoiceSort::NumberDesc] {
            assert_eq!(
                arrange(&tied, &request(sort, 1, 100), "USD").ids,
                vec![5, 4, 3, 2, 1]
            );
        }
    }

    #[test]
    fn clients_sort_ignoring_case_and_accents_and_a_tie_is_newest_first() {
        // Notes 4 and 3 are one client: 4 comes first whichever way.
        assert_eq!(ids(InvoiceSort::ClientAsc), vec![1, 4, 3, 5, 2]);
        assert_eq!(ids(InvoiceSort::ClientDesc), vec![2, 5, 4, 3, 1]);
    }

    #[test]
    fn totals_sort_by_the_total_of_the_note_and_a_tie_is_newest_first() {
        // Notes 1, 3 and 4 total 5: by date descending, then id descending.
        assert_eq!(ids(InvoiceSort::TotalAsc), vec![4, 3, 1, 5, 2]);
        assert_eq!(ids(InvoiceSort::TotalDesc), vec![2, 5, 4, 3, 1]);
    }

    #[test]
    fn a_tie_on_the_same_date_falls_to_the_id_descending() {
        let mut same = entries();
        for entry in &mut same {
            entry.invoice.date = day("2026-01-01");
            entry.client_name = "x".into();
            entry.invoice.items = vec![InvoiceItem::new("x", 1.0, 1.0)];
        }
        for sort in [
            InvoiceSort::ClientAsc,
            InvoiceSort::ClientDesc,
            InvoiceSort::TotalAsc,
            InvoiceSort::TotalDesc,
        ] {
            assert_eq!(
                arrange(&same, &request(sort, 1, 100), "USD").ids,
                vec![5, 4, 3, 2, 1],
                "{sort:?}"
            );
        }
    }

    #[test]
    fn a_total_before_withholdings_is_what_the_total_order_reads() {
        let mut withheld = entry(1, "2026-01-01", "1", "a", 100.0);
        withheld.invoice.withholdings = vec![InvoiceWithholding::new(
            None,
            "R",
            75.0,
            WithholdingBase::Subtotal,
        )];
        let plain = entry(2, "2026-01-01", "2", "b", 60.0);
        // 100 owes 25 after the withholding, yet it is the larger total.
        let slice = arrange(
            &[plain, withheld],
            &request(InvoiceSort::TotalDesc, 1, 10),
            "USD",
        );
        assert_eq!(slice.ids, vec![1, 2]);
    }

    #[test]
    fn natural_order_compares_digit_runs_by_value() {
        assert_eq!(natural_cmp("2", "10"), Ordering::Less);
        assert_eq!(natural_cmp("A-2", "a-10"), Ordering::Less);
        assert_eq!(natural_cmp("000010", "9"), Ordering::Greater);
        assert_eq!(natural_cmp("Álvaro", "alvaro"), Ordering::Equal);
        assert_eq!(natural_cmp("abc", "abd"), Ordering::Less);
        assert_eq!(natural_cmp("a", "a1"), Ordering::Less);
    }

    #[test]
    fn a_page_cuts_the_ordered_set_and_the_rest_describes_the_whole_set() {
        let all = entries();
        let first = arrange(&all, &request(InvoiceSort::DateDesc, 1, 2), "USD");
        assert_eq!(first.page_ids, vec![5, 4]);
        assert_eq!(first.count, 5);
        assert_eq!(first.ids, vec![5, 4, 3, 2, 1]);
        assert!(!first.ids_truncated);
        assert_eq!(first.totals.converted, 145.0);
        let second = arrange(&all, &request(InvoiceSort::DateDesc, 2, 2), "USD");
        assert_eq!(second.page_ids, vec![3, 2]);
        assert_eq!(second.totals, first.totals);
        let last = arrange(&all, &request(InvoiceSort::DateDesc, 3, 2), "USD");
        assert_eq!(last.page_ids, vec![1]);
        let beyond = arrange(&all, &request(InvoiceSort::DateDesc, 4, 2), "USD");
        assert!(beyond.page_ids.is_empty());
        assert_eq!(beyond.count, 5);
        assert_eq!(beyond.ids.len(), 5);
    }

    #[test]
    fn the_header_totals_include_voided_notes_and_group_the_others() {
        let mut all = entries();
        all[0].invoice.status = InvoiceStatus::Voided;
        all.push(InvoiceEntry {
            invoice: euros(with_id(note("2026-01-01", 8.0), 6)),
            client_name: "x".into(),
        });
        let slice = arrange(&all, &request(InvoiceSort::DateDesc, 1, 10), "USD");
        assert_eq!(slice.totals.converted, 145.0);
        assert_eq!(slice.totals.others, vec![other("EUR", "€", 8.0)]);
    }

    #[test]
    fn the_ids_are_cut_at_the_cap_and_say_so() {
        let many: Vec<InvoiceEntry> = (1..=(MAX_PAGE_IDS as i64 + 3))
            .map(|id| entry(id, "2026-01-01", &id.to_string(), "c", 1.0))
            .collect();
        let slice = arrange(&many, &request(InvoiceSort::DateAsc, 1, 25), "USD");
        assert_eq!(slice.count, MAX_PAGE_IDS + 3);
        assert_eq!(slice.ids.len(), MAX_PAGE_IDS);
        assert!(slice.ids_truncated);
        assert_eq!(
            slice.ids[0],
            MAX_PAGE_IDS as i64 + 3,
            "all one date: newest id first"
        );
        assert_eq!(slice.totals.converted, (MAX_PAGE_IDS + 3) as f64);
        let exact = arrange(
            &many[..MAX_PAGE_IDS],
            &request(InvoiceSort::DateAsc, 1, 25),
            "USD",
        );
        assert!(!exact.ids_truncated);
    }

    #[test]
    fn page_parameters_default_cap_and_refuse_zero() {
        let prepared = |page, page_size| {
            InvoicePageInput {
                page,
                page_size,
                ..Default::default()
            }
            .prepare()
        };
        let (_, request) = prepared(None, None).unwrap();
        assert_eq!((request.page, request.page_size), (1, DEFAULT_PAGE_SIZE));
        assert_eq!(request.sort, InvoiceSort::DateDesc);
        let (_, request) = prepared(Some(3), Some(MAX_PAGE_SIZE + 50)).unwrap();
        assert_eq!((request.page, request.page_size), (3, MAX_PAGE_SIZE));
        assert_eq!(
            prepared(Some(0), None).unwrap_err().code,
            ErrorCode::RequestInvalidQuery
        );
        assert_eq!(
            prepared(None, Some(0)).unwrap_err().code,
            ErrorCode::RequestInvalidQuery
        );
    }

    #[test]
    fn the_page_filter_is_the_one_of_the_full_list() {
        let input = InvoicePageInput {
            filter: InvoiceFilterInput {
                number: " 12 ".into(),
                client_document: "j-1".into(),
                date_from: "2026-02-01".into(),
                date_to: "bad".into(),
                ..Default::default()
            },
            ..Default::default()
        };
        assert_eq!(
            input.prepare().unwrap_err().code,
            ErrorCode::InvoiceFilterDateToInvalid
        );
        let ok = InvoicePageInput {
            filter: InvoiceFilterInput {
                date_to: String::new(),
                ..input.filter.clone()
            },
            ..input
        };
        assert_eq!(ok.prepare().unwrap().0, ok.filter.prepare().unwrap());
    }
}
