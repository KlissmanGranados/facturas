use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};

const EMAIL_SEPARATOR: char = '@';
const DOMAIN_DOT: char = '.';
const DOCUMENT_SEPARATORS: [char; 3] = ['-', ' ', '.'];

#[derive(Debug, Clone, PartialEq)]
pub struct Client {
    pub id: i64,
    pub name: String,
    pub document_type: String,
    pub document_number: String,
    pub email: String,
    pub billing_email: String,
    pub phone: String,
    pub address: String,
    pub city: String,
    pub invoice_count: i64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct ClientInput {
    pub name: String,
    pub document_type: String,
    pub document_number: String,
    pub email: String,
    pub billing_email: String,
    pub phone: String,
    pub address: String,
    pub city: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ClientDraft {
    pub name: String,
    pub document_type: String,
    pub document_number: String,
    pub email: String,
    pub billing_email: String,
    pub phone: String,
    pub address: String,
    pub city: String,
}

impl ClientInput {
    pub fn prepare(&self) -> DomainResult<ClientDraft> {
        let draft = ClientDraft {
            name: self.name.trim().to_string(),
            document_type: self.document_type.trim().to_string(),
            document_number: self.document_number.trim().to_uppercase(),
            email: self.email.trim().to_string(),
            billing_email: self.billing_email.trim().to_string(),
            phone: self.phone.trim().to_string(),
            address: self.address.trim().to_string(),
            city: self.city.trim().to_string(),
        };
        if draft.name.is_empty() {
            return Err(ErrorCode::ClientNameRequired.into());
        }
        if draft.document_number.is_empty() {
            return Err(ErrorCode::ClientDocumentRequired.into());
        }
        if !draft.email.is_empty() && !is_plausible_email(&draft.email) {
            return Err(
                Failure::new(ErrorCode::ClientEmailInvalid).with(ErrorParam::Email, &draft.email)
            );
        }
        if !draft.billing_email.is_empty() && !is_plausible_email(&draft.billing_email) {
            return Err(Failure::new(ErrorCode::ClientBillingEmailInvalid)
                .with(ErrorParam::Email, &draft.billing_email));
        }
        Ok(draft)
    }
}

impl ClientDraft {
    pub fn duplicated_failure(&self) -> Failure {
        Failure::new(ErrorCode::ClientDocumentDuplicated)
            .with(ErrorParam::DocumentType, &self.document_type)
            .with(ErrorParam::DocumentNumber, &self.document_number)
    }
}

pub fn is_plausible_email(email: &str) -> bool {
    match email.split_once(EMAIL_SEPARATOR) {
        Some((user, domain)) => {
            !user.is_empty()
                && domain.contains(DOMAIN_DOT)
                && !domain.starts_with(DOMAIN_DOT)
                && !domain.ends_with(DOMAIN_DOT)
                && !email.contains(char::is_whitespace)
        }
        None => false,
    }
}

pub fn normalize_document(document: &str) -> String {
    document
        .chars()
        .filter(|c| !DOCUMENT_SEPARATORS.contains(c))
        .flat_map(char::to_uppercase)
        .collect()
}

pub fn has_invoices_failure(count: i64) -> Failure {
    Failure::new(ErrorCode::ClientHasInvoices).with(ErrorParam::Count, count)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn input(name: &str, document: &str) -> ClientInput {
        ClientInput {
            name: name.into(),
            document_type: " RIF ".into(),
            document_number: document.into(),
            ..ClientInput::default()
        }
    }

    #[test]
    fn prepare_trims_and_uppercases_the_document() {
        let draft = input("  Acme  ", " j-123 ").prepare().unwrap();
        assert_eq!(draft.name, "Acme");
        assert_eq!(draft.document_type, "RIF");
        assert_eq!(draft.document_number, "J-123");
    }

    #[test]
    fn prepare_validates_required_fields_and_email() {
        assert_eq!(
            input(" ", "J-1").prepare().unwrap_err().code,
            ErrorCode::ClientNameRequired
        );
        assert_eq!(
            input("A", "  ").prepare().unwrap_err().code,
            ErrorCode::ClientDocumentRequired
        );
        let bad = ClientInput {
            email: " nope ".into(),
            ..input("A", "J-1")
        }
        .prepare()
        .unwrap_err();
        assert_eq!(bad.code, ErrorCode::ClientEmailInvalid);
        assert_eq!(bad.param(ErrorParam::Email), Some("nope"));
    }

    #[test]
    fn billing_email_is_optional_trimmed_and_validated() {
        let draft = input("A", "J-1").prepare().unwrap();
        assert_eq!(draft.billing_email, "");
        let draft = ClientInput {
            billing_email: " cobros@acme.co ".into(),
            ..input("A", "J-1")
        }
        .prepare()
        .unwrap();
        assert_eq!(draft.billing_email, "cobros@acme.co");
        let bad = ClientInput {
            billing_email: "nope".into(),
            ..input("A", "J-1")
        }
        .prepare()
        .unwrap_err();
        assert_eq!(bad.code, ErrorCode::ClientBillingEmailInvalid);
        assert_eq!(bad.param(ErrorParam::Email), Some("nope"));
    }

    #[test]
    fn email_plausibility_matches_the_original_rule() {
        assert!(is_plausible_email("a@b.co"));
        assert!(!is_plausible_email("a@b"));
        assert!(!is_plausible_email("@b.co"));
        assert!(!is_plausible_email("a@.b.co"));
        assert!(!is_plausible_email("a@b.co."));
        assert!(!is_plausible_email("a b@c.co"));
    }

    #[test]
    fn normalize_document_strips_separators_and_uppercases() {
        assert_eq!(normalize_document("j-12.345 678-9"), "J123456789");
        assert_eq!(normalize_document("  "), "");
    }
}
