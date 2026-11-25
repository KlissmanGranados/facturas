use serde::{Deserialize, Serialize};

use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use super::invoice::is_valid_tax_rate;

/// What a withholding rate is applied to: the invoice subtotal or the total
/// of its taxes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WithholdingBase {
    #[default]
    Subtotal,
    Taxes,
}

pub const SUBTRAHEND_CURRENCY: &str = "VES";

pub fn is_valid_subtrahend(value: f64) -> bool {
    value.is_finite() && value >= 0.0
}

pub fn normalize_subtrahend(value: Option<f64>) -> Option<f64> {
    value.filter(|amount| *amount != 0.0)
}

impl WithholdingBase {
    pub const ALL: [Self; 2] = [Self::Subtotal, Self::Taxes];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Subtotal => "subtotal",
            Self::Taxes => "taxes",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|base| base.as_str() == value)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Withholding {
    pub id: i64,
    pub name: String,
    pub rate: f64,
    pub base: WithholdingBase,
    pub subtrahend: Option<f64>,
    pub is_default: bool,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct WithholdingInput {
    pub name: String,
    pub rate: f64,
    pub base: WithholdingBase,
    pub subtrahend: Option<f64>,
    pub is_default: bool,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WithholdingDraft {
    pub name: String,
    pub rate: f64,
    pub base: WithholdingBase,
    pub subtrahend: Option<f64>,
    pub is_default: bool,
    pub active: bool,
}

impl WithholdingInput {
    pub fn prepare(&self) -> DomainResult<WithholdingDraft> {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            return Err(ErrorCode::WithholdingNameRequired.into());
        }
        if !is_valid_tax_rate(self.rate) {
            return Err(ErrorCode::WithholdingRateInvalid.into());
        }
        if self
            .subtrahend
            .is_some_and(|amount| !is_valid_subtrahend(amount))
        {
            return Err(ErrorCode::WithholdingSubtrahendInvalid.into());
        }
        Ok(WithholdingDraft {
            name,
            rate: self.rate,
            base: self.base,
            subtrahend: normalize_subtrahend(self.subtrahend),
            is_default: self.is_default && self.active,
            active: self.active,
        })
    }
}

impl WithholdingDraft {
    pub fn duplicated_failure(&self) -> Failure {
        Failure::new(ErrorCode::WithholdingNameDuplicated).with(ErrorParam::Name, &self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(name: &str, rate: f64) -> WithholdingInput {
        WithholdingInput {
            name: name.into(),
            rate,
            base: WithholdingBase::Taxes,
            subtrahend: None,
            is_default: true,
            active: true,
        }
    }

    #[test]
    fn prepare_trims_and_validates() {
        let draft = input("  Ret. IVA ", 75.0).prepare().unwrap();
        assert_eq!(draft.name, "Ret. IVA");
        assert_eq!(draft.base, WithholdingBase::Taxes);
        assert_eq!(
            input("  ", 75.0).prepare().unwrap_err().code,
            ErrorCode::WithholdingNameRequired
        );
        for rate in [-0.1, 100.1, f64::NAN, f64::INFINITY] {
            assert_eq!(
                input("X", rate).prepare().unwrap_err().code,
                ErrorCode::WithholdingRateInvalid
            );
        }
        assert!(input("X", 0.0).prepare().is_ok());
        assert!(input("X", 100.0).prepare().is_ok());
    }

    #[test]
    fn subtrahend_must_be_finite_and_not_negative_and_zero_means_none() {
        let with = |subtrahend: Option<f64>| WithholdingInput {
            subtrahend,
            ..input("X", 3.0)
        };
        for bad in [-0.01, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                with(Some(bad)).prepare().unwrap_err().code,
                ErrorCode::WithholdingSubtrahendInvalid
            );
        }
        assert_eq!(with(Some(400.0)).prepare().unwrap().subtrahend, Some(400.0));
        assert_eq!(with(Some(0.0)).prepare().unwrap().subtrahend, None);
        assert_eq!(with(None).prepare().unwrap().subtrahend, None);
    }

    #[test]
    fn inactive_withholdings_are_never_default() {
        let draft = WithholdingInput {
            active: false,
            ..input("X", 1.0)
        }
        .prepare()
        .unwrap();
        assert!(!draft.is_default);
        assert!(!draft.active);
    }

    #[test]
    fn base_round_trips_its_stored_value_and_defaults_to_subtotal() {
        for base in WithholdingBase::ALL {
            assert_eq!(WithholdingBase::parse(base.as_str()), Some(base));
        }
        assert_eq!(WithholdingBase::parse("other"), None);
        assert_eq!(WithholdingBase::default(), WithholdingBase::Subtotal);
        assert_eq!(
            serde_json::to_string(&WithholdingBase::Taxes).unwrap(),
            "\"taxes\""
        );
    }
}
