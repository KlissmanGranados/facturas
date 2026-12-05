//! Statement parsers: one strategy per bank format behind a registry that
//! detects the format. Parsers work on text (a PDF is turned into text by
//! the `PdfTextExtractor` port first), so they are pure and synchronous.
//!
//! To support a new format (camt.053, MT940, OFX, another bank) add a
//! `StatementFormat` variant, implement `StatementParser` and register it in
//! `ParserRegistry::standard`; nothing else changes.

pub mod banesco;
pub mod bdv;

use std::sync::Arc;

use crate::domain::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use crate::domain::statement::{ParsedStatement, StatementFormat};

/// A parser must be at least this sure to be picked automatically.
pub const DETECTION_THRESHOLD: Confidence = Confidence(50);

/// How sure a parser is that a file is in its format, 0 to 100.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Confidence(pub u8);

impl Confidence {
    pub const NONE: Self = Self(0);
}

/// An uploaded statement as the parsers see it.
#[derive(Debug, Clone, PartialEq)]
pub struct StatementInput {
    pub file_name: String,
    /// Decoded text; for a PDF, the text layer as extracted.
    pub text: String,
    pub is_pdf: bool,
}

pub trait StatementParser: Send + Sync {
    fn format(&self) -> StatementFormat;
    fn sniff(&self, input: &StatementInput) -> Confidence;
    /// Reads every row. It does not check balances: `ParsedStatement::validate` does.
    fn parse(&self, input: &StatementInput) -> DomainResult<ParsedStatement>;
}

#[derive(Clone, Default)]
pub struct ParserRegistry {
    parsers: Vec<Arc<dyn StatementParser>>,
}

impl ParserRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every format the application ships with.
    pub fn standard() -> Self {
        Self::new()
            .with(Arc::new(banesco::BanescoTxtParser))
            .with(Arc::new(bdv::BdvPdfParser))
    }

    pub fn with(mut self, parser: Arc<dyn StatementParser>) -> Self {
        self.parsers.push(parser);
        self
    }

    /// The most confident parser at or above the threshold; the first
    /// registered wins a tie.
    pub fn detect(&self, input: &StatementInput) -> Option<Arc<dyn StatementParser>> {
        self.parsers
            .iter()
            .map(|parser| (parser.sniff(input), parser))
            .filter(|(confidence, _)| *confidence >= DETECTION_THRESHOLD)
            .fold(
                None,
                |best: Option<(Confidence, &Arc<dyn StatementParser>)>, candidate| match best {
                    Some(current) if current.0 >= candidate.0 => Some(current),
                    _ => Some(candidate),
                },
            )
            .map(|(_, parser)| parser.clone())
    }

    pub fn for_format(&self, format: StatementFormat) -> Option<Arc<dyn StatementParser>> {
        self.parsers
            .iter()
            .find(|parser| parser.format() == format)
            .cloned()
    }

    /// The parser the caller asked for, or the detected one.
    pub fn select(
        &self,
        input: &StatementInput,
        requested: Option<StatementFormat>,
    ) -> DomainResult<Arc<dyn StatementParser>> {
        match requested {
            Some(format) => self.for_format(format),
            None => self.detect(input),
        }
        .ok_or(Failure::new(ErrorCode::StatementUnsupportedFormat))
    }
}

pub(crate) fn parse_failure(line: usize) -> Failure {
    Failure::new(ErrorCode::StatementParseFailed).with(ErrorParam::Line, line)
}

/// UTF-8 (a BOM is dropped); bytes that are not valid UTF-8 are read as
/// Latin-1, which maps every byte to a character.
pub fn decode_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => bytes.iter().map(|byte| char::from(*byte)).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bank_sync_only_formats_have_no_parser() {
        let registry = ParserRegistry::standard();
        assert!(registry.for_format(StatementFormat::BanescoTxt).is_some());
        assert!(registry.for_format(StatementFormat::BdvPdf).is_some());
        assert!(registry.for_format(StatementFormat::BdvOnline).is_none());
        assert!(
            registry
                .for_format(StatementFormat::MercantilOnline)
                .is_none()
        );
        let input = StatementInput {
            file_name: "mov.tsv".into(),
            text: "Fecha\tReferencia\n".into(),
            is_pdf: false,
        };
        assert_eq!(
            registry
                .select(&input, Some(StatementFormat::BdvOnline))
                .err()
                .map(|failure| failure.code),
            Some(ErrorCode::StatementUnsupportedFormat)
        );
        assert_eq!(
            registry
                .select(&input, Some(StatementFormat::MercantilOnline))
                .err()
                .map(|failure| failure.code),
            Some(ErrorCode::StatementUnsupportedFormat)
        );
    }

    #[test]
    fn decoding_drops_the_bom_and_falls_back_to_latin_1() {
        assert_eq!(decode_text(b"\xEF\xBB\xBFabc"), "abc");
        assert_eq!(decode_text("Descripción".as_bytes()), "Descripción");
        assert_eq!(decode_text(b"Descripci\xF3n"), "Descripción");
    }
}
