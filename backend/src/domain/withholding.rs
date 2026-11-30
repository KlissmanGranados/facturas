use serde::{Deserialize, Serialize};

use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use super::invoice::is_valid_tax_rate;

/// What a withholding rate is applied to: the invoice subtotal, the total of
/// its taxes, or one specific tax line of the invoice.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum WithholdingBase {
    #[default]
    Subtotal,
    Taxes,
    Tax,
}

pub fn is_valid_subtrahend(value: f64) -> bool {
    value.is_finite() && value >= 0.0
}

pub fn normalize_subtrahend(value: Option<f64>) -> Option<f64> {
    value.filter(|amount| *amount != 0.0)
}

pub const NAME_PREFIX: &str = "Ret.";

pub fn prefixed_name(name: &str) -> String {
    let name = name.trim();
    let has_prefix = name
        .get(..NAME_PREFIX.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(NAME_PREFIX));
    if has_prefix {
        name.to_string()
    } else {
        format!("{NAME_PREFIX} {name}")
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SubtrahendParts {
    pub amount: Option<f64>,
    pub currency_code: Option<String>,
    pub currency_symbol: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubtrahendFault {
    Invalid,
    CurrencyRequired,
}

pub fn resolve_subtrahend(
    amount: Option<f64>,
    currency_code: Option<&str>,
    currency_symbol: Option<&str>,
) -> Result<SubtrahendParts, SubtrahendFault> {
    if amount.is_some_and(|value| !is_valid_subtrahend(value)) {
        return Err(SubtrahendFault::Invalid);
    }
    let Some(amount) = normalize_subtrahend(amount) else {
        return Ok(SubtrahendParts::default());
    };
    let code = currency_code.map(str::trim).unwrap_or_default();
    let symbol = currency_symbol.map(str::trim).unwrap_or_default();
    if code.is_empty() || symbol.is_empty() {
        return Err(SubtrahendFault::CurrencyRequired);
    }
    Ok(SubtrahendParts {
        amount: Some(amount),
        currency_code: Some(code.to_uppercase()),
        currency_symbol: Some(symbol.to_string()),
    })
}

impl WithholdingBase {
    pub const ALL: [Self; 3] = [Self::Subtotal, Self::Taxes, Self::Tax];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Subtotal => "subtotal",
            Self::Taxes => "taxes",
            Self::Tax => "tax",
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
    /// The catalog tax a `tax` base points to; `None` once that tax is deleted.
    pub base_tax_id: Option<i64>,
    pub subtrahend: Option<f64>,
    pub subtrahend_currency_code: Option<String>,
    pub subtrahend_currency_symbol: Option<String>,
    pub is_default: bool,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct WithholdingInput {
    pub name: String,
    pub rate: f64,
    pub base: WithholdingBase,
    /// The catalog tax a `tax` base points to; `None` once that tax is deleted.
    pub base_tax_id: Option<i64>,
    pub subtrahend: Option<f64>,
    pub subtrahend_currency_code: Option<String>,
    pub subtrahend_currency_symbol: Option<String>,
    pub is_default: bool,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WithholdingDraft {
    pub name: String,
    pub rate: f64,
    pub base: WithholdingBase,
    /// The catalog tax a `tax` base points to; `None` once that tax is deleted.
    pub base_tax_id: Option<i64>,
    pub subtrahend: Option<f64>,
    pub subtrahend_currency_code: Option<String>,
    pub subtrahend_currency_symbol: Option<String>,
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
        let base_tax_id = match self.base {
            WithholdingBase::Tax => Some(
                self.base_tax_id
                    .filter(|id| *id > 0)
                    .ok_or(ErrorCode::WithholdingBaseTaxRequired)?,
            ),
            WithholdingBase::Subtotal | WithholdingBase::Taxes => None,
        };
        let subtrahend = resolve_subtrahend(
            self.subtrahend,
            self.subtrahend_currency_code.as_deref(),
            self.subtrahend_currency_symbol.as_deref(),
        )
        .map_err(|fault| match fault {
            SubtrahendFault::Invalid => ErrorCode::WithholdingSubtrahendInvalid,
            SubtrahendFault::CurrencyRequired => ErrorCode::WithholdingSubtrahendCurrencyRequired,
        })?;
        Ok(WithholdingDraft {
            name,
            rate: self.rate,
            base: self.base,
            base_tax_id,
            subtrahend: subtrahend.amount,
            subtrahend_currency_code: subtrahend.currency_code,
            subtrahend_currency_symbol: subtrahend.currency_symbol,
            is_default: self.is_default && self.active,
            active: self.active,
        })
    }
}

impl Withholding {
    /// A `tax` base whose catalog tax was deleted points to nothing, so the
    /// withholding cannot be applied until it is edited.
    pub fn is_applicable(&self) -> bool {
        self.base != WithholdingBase::Tax || self.base_tax_id.is_some()
    }

    pub fn validate(&self) -> DomainResult<()> {
        if self.is_applicable() {
            Ok(())
        } else {
            Err(ErrorCode::WithholdingBaseTaxRequired.into())
        }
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
            base_tax_id: None,
            subtrahend: None,
            subtrahend_currency_code: None,
            subtrahend_currency_symbol: None,
            is_default: true,
            active: true,
        }
    }

    #[test]
    fn tax_base_needs_a_catalog_tax_and_other_bases_drop_it() {
        let on_tax = |base_tax_id: Option<i64>| WithholdingInput {
            base: WithholdingBase::Tax,
            base_tax_id,
            ..input("Ret. IVA", 75.0)
        };
        for missing in [None, Some(0), Some(-3)] {
            assert_eq!(
                on_tax(missing).prepare().unwrap_err().code,
                ErrorCode::WithholdingBaseTaxRequired
            );
        }
        assert_eq!(on_tax(Some(4)).prepare().unwrap().base_tax_id, Some(4));
        let stray = WithholdingInput {
            base_tax_id: Some(4),
            ..input("X", 3.0)
        };
        assert_eq!(stray.prepare().unwrap().base_tax_id, None);
        assert_eq!(WithholdingBase::parse("tax"), Some(WithholdingBase::Tax));
        assert_eq!(WithholdingBase::Tax.as_str(), "tax");
    }

    #[test]
    fn a_tax_base_whose_tax_was_deleted_is_not_applicable() {
        let withholding = |base: WithholdingBase, base_tax_id: Option<i64>| Withholding {
            id: 1,
            name: "Ret. IVA".into(),
            rate: 75.0,
            base,
            base_tax_id,
            subtrahend: None,
            subtrahend_currency_code: None,
            subtrahend_currency_symbol: None,
            is_default: false,
            active: true,
        };
        assert!(withholding(WithholdingBase::Tax, Some(2)).is_applicable());
        assert!(withholding(WithholdingBase::Taxes, None).is_applicable());
        let orphan = withholding(WithholdingBase::Tax, None);
        assert!(!orphan.is_applicable());
        assert_eq!(
            orphan.validate().unwrap_err().code,
            ErrorCode::WithholdingBaseTaxRequired
        );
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
            subtrahend_currency_code: Some("ves".into()),
            subtrahend_currency_symbol: Some("Bs".into()),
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
    fn subtrahend_requires_a_currency_and_stores_it_normalized() {
        let with = |code: Option<&str>, symbol: Option<&str>| WithholdingInput {
            subtrahend: Some(10.0),
            subtrahend_currency_code: code.map(Into::into),
            subtrahend_currency_symbol: symbol.map(Into::into),
            ..input("X", 3.0)
        };
        for (code, symbol) in [
            (None, None),
            (Some("USD"), None),
            (None, Some("$")),
            (Some("  "), Some("$")),
            (Some("USD"), Some(" ")),
        ] {
            assert_eq!(
                with(code, symbol).prepare().unwrap_err().code,
                ErrorCode::WithholdingSubtrahendCurrencyRequired
            );
        }
        let draft = with(Some(" usd "), Some(" $ ")).prepare().unwrap();
        assert_eq!(draft.subtrahend_currency_code.as_deref(), Some("USD"));
        assert_eq!(draft.subtrahend_currency_symbol.as_deref(), Some("$"));
        let plain = WithholdingInput {
            subtrahend: None,
            ..with(Some("USD"), Some("$"))
        }
        .prepare()
        .unwrap();
        assert_eq!(plain.subtrahend_currency_code, None);
        assert_eq!(plain.subtrahend_currency_symbol, None);
        let zero = WithholdingInput {
            subtrahend: Some(0.0),
            ..with(Some("USD"), Some("$"))
        }
        .prepare()
        .unwrap();
        assert_eq!(zero.subtrahend_currency_code, None);
    }

    #[test]
    fn prefixed_name_adds_ret_once_ignoring_case_and_spaces() {
        assert_eq!(prefixed_name("ISLR"), "Ret. ISLR");
        assert_eq!(prefixed_name("  IVA "), "Ret. IVA");
        assert_eq!(prefixed_name("Ret. ISLR"), "Ret. ISLR");
        assert_eq!(prefixed_name(" ret. iva"), "ret. iva");
        assert_eq!(prefixed_name("RET. X"), "RET. X");
        assert_eq!(prefixed_name("Retención"), "Ret. Retención");
        assert_eq!(prefixed_name("Éé"), "Ret. Éé");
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
