use crate::domain::client::{
    DOCUMENT_TYPE_ID_CARD, DOCUMENT_TYPE_NIT, DOCUMENT_TYPE_PASSPORT, DOCUMENT_TYPE_RIF,
};
use crate::domain::{ExportStatus, InvoiceStatus, Locale, Role};
use crate::i18n::{keys, t};

const CURRENCY_NAMES: [(&str, &str); 6] = [
    ("USD", keys::CURRENCY_USD),
    ("VES", keys::CURRENCY_VES),
    ("EUR", keys::CURRENCY_EUR),
    ("COP", keys::CURRENCY_COP),
    ("ARS", keys::CURRENCY_ARS),
    ("GBP", keys::CURRENCY_GBP),
];

const DOCUMENT_TYPE_NAMES: [(&str, &str); 4] = [
    (DOCUMENT_TYPE_RIF, keys::DOCUMENT_TYPE_RIF),
    (DOCUMENT_TYPE_ID_CARD, keys::DOCUMENT_TYPE_ID_CARD),
    (DOCUMENT_TYPE_NIT, keys::DOCUMENT_TYPE_NIT),
    (DOCUMENT_TYPE_PASSPORT, keys::DOCUMENT_TYPE_PASSPORT),
];

pub fn currency_name(code: &str) -> String {
    CURRENCY_NAMES
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(code))
        .map(|(_, key)| t(key))
        .unwrap_or_else(|| code.to_string())
}

pub fn document_type(value: &str) -> String {
    DOCUMENT_TYPE_NAMES
        .iter()
        .find(|(known, _)| *known == value)
        .map(|(_, key)| t(key))
        .unwrap_or_else(|| value.to_string())
}

pub fn role(role: Role) -> String {
    t(match role {
        Role::Admin => keys::ROLE_ADMIN,
        Role::User => keys::ROLE_USER,
    })
}

pub fn invoice_status(status: InvoiceStatus) -> String {
    t(match status {
        InvoiceStatus::Pending => keys::INVOICE_STATUS_PENDING,
        InvoiceStatus::Paid => keys::INVOICE_STATUS_PAID,
        InvoiceStatus::Void => keys::INVOICE_STATUS_VOID,
    })
}

pub fn export_status(status: ExportStatus) -> String {
    t(match status {
        ExportStatus::Processing => keys::EXPORT_STATUS_PROCESSING,
        ExportStatus::Finished => keys::EXPORT_STATUS_FINISHED,
        ExportStatus::Failed => keys::EXPORT_STATUS_FAILED,
        ExportStatus::Expired => keys::EXPORT_STATUS_EXPIRED,
    })
}

pub fn locale_name(locale: Locale) -> String {
    t(match locale {
        Locale::Es => keys::LOCALE_ES,
        Locale::En => keys::LOCALE_EN,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::PRESET_CURRENCIES;

    #[test]
    fn every_preset_currency_and_document_type_has_a_name() {
        crate::i18n::set_locale(Locale::En);
        for (code, _) in PRESET_CURRENCIES {
            assert_ne!(currency_name(code), code);
        }
        for value in crate::domain::client::DOCUMENT_TYPES {
            assert!(!document_type(value).is_empty());
        }
        assert_eq!(document_type(DOCUMENT_TYPE_PASSPORT), "Passport");
        assert_eq!(document_type("Other"), "Other");
        crate::i18n::set_locale(Locale::Es);
        assert_eq!(document_type(DOCUMENT_TYPE_ID_CARD), "Cédula");
    }

    #[test]
    fn invoice_statuses_have_their_labels_in_both_languages() {
        crate::i18n::set_locale(Locale::Es);
        let spanish: Vec<String> = InvoiceStatus::ALL.into_iter().map(invoice_status).collect();
        assert_eq!(spanish, ["Pendiente", "Pagada", "Anulada"]);
        crate::i18n::set_locale(Locale::En);
        let english: Vec<String> = InvoiceStatus::ALL.into_iter().map(invoice_status).collect();
        assert_eq!(english, ["Pending", "Paid", "Void"]);
        crate::i18n::set_locale(Locale::Es);
    }

    #[test]
    fn export_statuses_have_their_labels_in_both_languages() {
        crate::i18n::set_locale(Locale::Es);
        let spanish: Vec<String> = ExportStatus::ALL.into_iter().map(export_status).collect();
        assert_eq!(spanish, ["Procesando", "Finalizado", "Fallido", "Expirado"]);
        assert_eq!(
            crate::i18n::t(keys::EXPORTS_COL_AVAILABLE_UNTIL),
            "Disponible hasta"
        );
        assert_eq!(
            crate::i18n::t(keys::TOAST_EXPORT_REQUESTED),
            "Estamos procesando su reporte"
        );
        assert_eq!(
            crate::i18n::t(keys::EXPORTS_EMPTY_TITLE),
            "Aún no hay exportaciones."
        );
        crate::i18n::set_locale(Locale::En);
        let english: Vec<String> = ExportStatus::ALL.into_iter().map(export_status).collect();
        assert_eq!(english, ["Processing", "Finished", "Failed", "Expired"]);
        assert_eq!(
            crate::i18n::t(keys::EXPORTS_COL_AVAILABLE_UNTIL),
            "Available until"
        );
        assert_eq!(
            crate::i18n::t(keys::TOAST_EXPORT_REQUESTED),
            "We are processing your report"
        );
        assert_eq!(
            crate::i18n::t(keys::EXPORTS_EMPTY_TITLE),
            "There are no exports yet."
        );
        crate::i18n::set_locale(Locale::Es);
    }
}
