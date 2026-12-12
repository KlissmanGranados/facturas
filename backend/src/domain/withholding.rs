use serde::{Deserialize, Serialize};

use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use super::invoice::is_valid_tax_rate;
use super::money::AmountsVersion;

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

/// How a withholding's subtrahend is obtained. Structured on purpose: there is
/// no free-form expression, just these three shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtrahendKind {
    /// No subtrahend.
    #[default]
    None,
    /// A fixed amount in a currency.
    Fixed,
    /// `U.T. x rate / 100 x factor`, in bolivares, with the U.T. in force on
    /// the document's issue date.
    TaxUnitFactor,
}

impl SubtrahendKind {
    pub const ALL: [Self; 3] = [Self::None, Self::Fixed, Self::TaxUnitFactor];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Fixed => "fixed",
            Self::TaxUnitFactor => "tax_unit_factor",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }

    /// Clients that predate the kind send only an amount: that is a fixed
    /// subtrahend, and no amount is none.
    pub fn infer(kind: Option<Self>, amount: Option<f64>) -> Self {
        kind.unwrap_or(if normalize_subtrahend(amount).is_some() {
            Self::Fixed
        } else {
            Self::None
        })
    }
}

/// The factor the U.T. subtrahend of the ISLR uses by default.
pub const DEFAULT_SUBTRAHEND_FACTOR: f64 = 83.3334;
/// A tax unit subtrahend is always expressed in bolivares.
pub const TAX_UNIT_CURRENCY_CODE: &str = "VES";
pub const TAX_UNIT_CURRENCY_SYMBOL: &str = "Bs";

pub fn is_valid_factor(value: f64) -> bool {
    value.is_finite() && value > 0.0
}

/// `U.T. x (rate / 100) x factor`, rounded to cents.
pub fn tax_unit_subtrahend(tax_unit: f64, rate: f64, factor: f64, version: AmountsVersion) -> f64 {
    version.round(tax_unit * (rate / 100.0) * factor)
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
    pub subtrahend_kind: SubtrahendKind,
    /// Present exactly when `subtrahend_kind` is `tax_unit_factor`.
    pub subtrahend_factor: Option<f64>,
    pub is_default: bool,
    pub active: bool,
    /// How many invoices use the withholding (any status), as a client's count.
    pub invoice_count: i64,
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
    /// `None` infers it from `subtrahend`, for clients that predate the kind.
    pub subtrahend_kind: Option<SubtrahendKind>,
    /// Required (finite, greater than 0) for `tax_unit_factor`; clients
    /// default it to 83.3334.
    pub subtrahend_factor: Option<f64>,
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
    pub subtrahend_kind: SubtrahendKind,
    /// Present exactly when `subtrahend_kind` is `tax_unit_factor`.
    pub subtrahend_factor: Option<f64>,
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
        let kind = SubtrahendKind::infer(self.subtrahend_kind, self.subtrahend);
        let (subtrahend, subtrahend_kind, subtrahend_factor) = match kind {
            SubtrahendKind::None => (SubtrahendParts::default(), SubtrahendKind::None, None),
            SubtrahendKind::Fixed => {
                let parts = resolve_subtrahend(
                    self.subtrahend,
                    self.subtrahend_currency_code.as_deref(),
                    self.subtrahend_currency_symbol.as_deref(),
                )
                .map_err(|fault| match fault {
                    SubtrahendFault::Invalid => ErrorCode::WithholdingSubtrahendInvalid,
                    SubtrahendFault::CurrencyRequired => {
                        ErrorCode::WithholdingSubtrahendCurrencyRequired
                    }
                })?;
                let kind = if parts.amount.is_some() {
                    SubtrahendKind::Fixed
                } else {
                    SubtrahendKind::None
                };
                (parts, kind, None)
            }
            SubtrahendKind::TaxUnitFactor => {
                let factor = self
                    .subtrahend_factor
                    .filter(|factor| is_valid_factor(*factor))
                    .ok_or(ErrorCode::WithholdingFactorInvalid)?;
                (
                    SubtrahendParts::default(),
                    SubtrahendKind::TaxUnitFactor,
                    Some(factor),
                )
            }
        };
        Ok(WithholdingDraft {
            name,
            rate: self.rate,
            base: self.base,
            base_tax_id,
            subtrahend: subtrahend.amount,
            subtrahend_currency_code: subtrahend.currency_code,
            subtrahend_currency_symbol: subtrahend.currency_symbol,
            subtrahend_kind,
            subtrahend_factor,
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
            subtrahend_kind: None,
            subtrahend_factor: None,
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
            subtrahend_kind: SubtrahendKind::None,
            subtrahend_factor: None,
            is_default: false,
            active: true,
            invoice_count: 0,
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
    fn the_subtrahend_kind_round_trips_and_is_inferred_for_old_clients() {
        for kind in SubtrahendKind::ALL {
            assert_eq!(SubtrahendKind::parse(kind.as_str()), Some(kind));
        }
        assert_eq!(
            serde_json::to_string(&SubtrahendKind::TaxUnitFactor).unwrap(),
            "\"tax_unit_factor\""
        );
        assert_eq!(SubtrahendKind::parse("other"), None);
        assert_eq!(
            SubtrahendKind::infer(None, Some(5.0)),
            SubtrahendKind::Fixed
        );
        assert_eq!(SubtrahendKind::infer(None, Some(0.0)), SubtrahendKind::None);
        assert_eq!(SubtrahendKind::infer(None, None), SubtrahendKind::None);
        assert_eq!(
            SubtrahendKind::infer(Some(SubtrahendKind::None), Some(5.0)),
            SubtrahendKind::None
        );
    }

    #[test]
    fn a_fixed_and_a_none_withholding_prepare_exactly_as_before() {
        let fixed = WithholdingInput {
            subtrahend: Some(400.0),
            subtrahend_currency_code: Some("ves".into()),
            subtrahend_currency_symbol: Some("Bs".into()),
            ..input("X", 3.0)
        };
        let draft = fixed.clone().prepare().unwrap();
        assert_eq!(draft.subtrahend_kind, SubtrahendKind::Fixed);
        assert_eq!(draft.subtrahend, Some(400.0));
        assert_eq!(draft.subtrahend_currency_code.as_deref(), Some("VES"));
        assert_eq!(draft.subtrahend_factor, None);
        let explicit = WithholdingInput {
            subtrahend_kind: Some(SubtrahendKind::Fixed),
            subtrahend_factor: Some(9.0),
            ..fixed.clone()
        };
        assert_eq!(explicit.prepare().unwrap(), draft);
        let none = WithholdingInput {
            subtrahend_kind: Some(SubtrahendKind::None),
            ..fixed
        }
        .prepare()
        .unwrap();
        assert_eq!(none.subtrahend_kind, SubtrahendKind::None);
        assert_eq!(none.subtrahend, None);
        assert_eq!(none.subtrahend_currency_code, None);
        assert_eq!(
            input("X", 3.0).prepare().unwrap().subtrahend_kind,
            SubtrahendKind::None
        );
    }

    #[test]
    fn a_tax_unit_factor_needs_a_finite_factor_above_zero_and_ignores_the_fixed_amount() {
        let with = |factor: Option<f64>| WithholdingInput {
            subtrahend_kind: Some(SubtrahendKind::TaxUnitFactor),
            subtrahend_factor: factor,
            subtrahend: Some(400.0),
            subtrahend_currency_code: Some("USD".into()),
            subtrahend_currency_symbol: Some("$".into()),
            ..input("X", 3.0)
        };
        for bad in [
            None,
            Some(0.0),
            Some(-1.0),
            Some(f64::NAN),
            Some(f64::INFINITY),
        ] {
            assert_eq!(
                with(bad).prepare().unwrap_err().code,
                ErrorCode::WithholdingFactorInvalid,
                "{bad:?}"
            );
        }
        let draft = with(Some(DEFAULT_SUBTRAHEND_FACTOR)).prepare().unwrap();
        assert_eq!(draft.subtrahend_kind, SubtrahendKind::TaxUnitFactor);
        assert_eq!(draft.subtrahend_factor, Some(83.3334));
        assert_eq!(draft.subtrahend, None);
        assert_eq!(draft.subtrahend_currency_code, None);
        assert_eq!(draft.subtrahend_currency_symbol, None);
    }

    #[test]
    fn the_tax_unit_subtrahend_is_rounded_to_cents() {
        assert_eq!(
            tax_unit_subtrahend(43.0, 3.0, 83.3334, AmountsVersion::V1),
            107.5
        );
        assert_eq!(
            tax_unit_subtrahend(9.0, 3.0, 83.3334, AmountsVersion::V1),
            22.5
        );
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

    #[test]
    fn the_tax_unit_subtrahend_follows_the_version_it_is_computed_with() {
        // 1 x 5 % x 2.9 is 0.145: a half cent.
        let half = |version| tax_unit_subtrahend(1.0, 5.0, 2.9, version);
        assert_eq!(half(AmountsVersion::V1), 0.14);
        assert_eq!(half(AmountsVersion::V2), 0.15);
    }
}
