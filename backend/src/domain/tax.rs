use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use super::invoice::is_valid_tax_rate;

#[derive(Debug, Clone, PartialEq)]
pub struct Tax {
    pub id: i64,
    pub name: String,
    pub rate: f64,
    pub is_default: bool,
    pub active: bool,
    /// How many invoices use the tax (any status), as a client's count.
    pub invoice_count: i64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct TaxInput {
    pub name: String,
    pub rate: f64,
    pub is_default: bool,
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TaxDraft {
    pub name: String,
    pub rate: f64,
    pub is_default: bool,
    pub active: bool,
}

impl TaxInput {
    pub fn prepare(&self) -> DomainResult<TaxDraft> {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            return Err(ErrorCode::TaxNameRequired.into());
        }
        if !is_valid_tax_rate(self.rate) {
            return Err(ErrorCode::TaxRateInvalid.into());
        }
        Ok(TaxDraft {
            name,
            rate: self.rate,
            is_default: self.is_default && self.active,
            active: self.active,
        })
    }
}

impl TaxDraft {
    pub fn duplicated_failure(&self) -> Failure {
        Failure::new(ErrorCode::TaxNameDuplicated).with(ErrorParam::Name, &self.name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(name: &str, rate: f64) -> TaxInput {
        TaxInput {
            name: name.into(),
            rate,
            is_default: true,
            active: true,
        }
    }

    #[test]
    fn prepare_trims_and_validates() {
        assert_eq!(input("  IVA ", 16.0).prepare().unwrap().name, "IVA");
        assert_eq!(
            input("  ", 16.0).prepare().unwrap_err().code,
            ErrorCode::TaxNameRequired
        );
        for rate in [-0.1, 100.1, f64::NAN, f64::INFINITY] {
            assert_eq!(
                input("X", rate).prepare().unwrap_err().code,
                ErrorCode::TaxRateInvalid
            );
        }
        assert!(input("X", 0.0).prepare().is_ok());
        assert!(input("X", 100.0).prepare().is_ok());
    }

    #[test]
    fn inactive_taxes_are_never_default() {
        let draft = TaxInput {
            active: false,
            ..input("X", 1.0)
        }
        .prepare()
        .unwrap();
        assert!(!draft.is_default);
        assert!(!draft.active);
    }
}
