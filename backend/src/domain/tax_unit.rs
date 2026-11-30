use chrono::{DateTime, NaiveDate, Utc};

use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};

pub const MAX_GAZETTE_REF_CHARS: usize = 200;
/// The `source` of every value entered through the API.
pub const MANUAL_SOURCE: &str = "manual";

/// The value of the Venezuelan Unidad Tributaria (U.T.), in bolivares, from
/// `valid_from` until the next entry takes over. Global, not per owner.
#[derive(Debug, Clone, PartialEq)]
pub struct TaxUnit {
    pub id: i64,
    pub valid_from: NaiveDate,
    /// Bolivares per 1 U.T.
    pub value: f64,
    pub gazette_ref: Option<String>,
    pub source: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// What a client sends to register a value.
#[derive(Debug, Clone, PartialEq)]
pub struct TaxUnitInput {
    pub valid_from: NaiveDate,
    pub value: f64,
    pub gazette_ref: Option<String>,
}

/// A validated entry, ready to be stored.
#[derive(Debug, Clone, PartialEq)]
pub struct TaxUnitDraft {
    pub valid_from: NaiveDate,
    pub value: f64,
    pub gazette_ref: Option<String>,
    pub source: String,
}

impl TaxUnitInput {
    /// The value must be finite and greater than zero; a blank gazette
    /// reference is stored as none and a longer one than 200 characters is
    /// rejected.
    pub fn prepare(&self) -> DomainResult<TaxUnitDraft> {
        if !self.value.is_finite() || self.value <= 0.0 {
            return Err(Failure::new(ErrorCode::TaxUnitValueInvalid));
        }
        let gazette_ref = self
            .gazette_ref
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty());
        if gazette_ref.is_some_and(|text| text.chars().count() > MAX_GAZETTE_REF_CHARS) {
            return Err(Failure::new(ErrorCode::TaxUnitGazetteTooLong)
                .with(ErrorParam::Max, MAX_GAZETTE_REF_CHARS));
        }
        Ok(TaxUnitDraft {
            valid_from: self.valid_from,
            value: self.value,
            gazette_ref: gazette_ref.map(str::to_string),
            source: MANUAL_SOURCE.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(value: f64, gazette_ref: Option<&str>) -> TaxUnitInput {
        TaxUnitInput {
            valid_from: NaiveDate::from_ymd_opt(2026, 1, 1).unwrap(),
            value,
            gazette_ref: gazette_ref.map(str::to_string),
        }
    }

    #[test]
    fn invalid_values_are_rejected() {
        for value in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert_eq!(
                input(value, None).prepare().unwrap_err().code,
                ErrorCode::TaxUnitValueInvalid,
                "{value}"
            );
        }
    }

    #[test]
    fn the_gazette_reference_is_trimmed_and_capped() {
        let draft = input(43.0, Some("  Gaceta 1  ")).prepare().unwrap();
        assert_eq!(draft.gazette_ref.as_deref(), Some("Gaceta 1"));
        assert_eq!(draft.source, MANUAL_SOURCE);
        assert_eq!(input(43.0, Some("  ")).prepare().unwrap().gazette_ref, None);
        let long = "x".repeat(MAX_GAZETTE_REF_CHARS);
        assert!(input(43.0, Some(&long)).prepare().is_ok());
        let failure = input(43.0, Some(&format!("{long}x")))
            .prepare()
            .unwrap_err();
        assert_eq!(failure.code, ErrorCode::TaxUnitGazetteTooLong);
        assert_eq!(failure.param(ErrorParam::Max), Some("200"));
    }
}
