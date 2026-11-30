use crate::domain::backup::{BackupKind, BackupStatus, Frequency, SettingsIssue, Weekday};
use crate::domain::client::{
    DOCUMENT_TYPE_ID_CARD, DOCUMENT_TYPE_NIT, DOCUMENT_TYPE_PASSPORT, DOCUMENT_TYPE_RIF,
};
use crate::domain::{
    ExportStatus, Invoice, InvoiceDirection, InvoiceStatus, InvoiceTax, InvoiceWithholding, Locale,
    RATE_SOURCE_BCV, RATE_SOURCE_BINANCE_P2P, RATE_SOURCE_FRANKFURTER, RateAge, RateContext, Role,
    SubtrahendKind, Tax, Withholding, WithholdingBase, format, prefixed_name,
};
use crate::i18n::{keys, t, t_with};

const CURRENCY_NAMES: [(&str, &str); 7] = [
    ("USD", keys::CURRENCY_USD),
    ("VES", keys::CURRENCY_VES),
    ("EUR", keys::CURRENCY_EUR),
    ("COP", keys::CURRENCY_COP),
    ("ARS", keys::CURRENCY_ARS),
    ("GBP", keys::CURRENCY_GBP),
    ("USDT", keys::CURRENCY_USDT),
];

const DOCUMENT_TYPE_NAMES: [(&str, &str); 4] = [
    (DOCUMENT_TYPE_RIF, keys::DOCUMENT_TYPE_RIF),
    (DOCUMENT_TYPE_ID_CARD, keys::DOCUMENT_TYPE_ID_CARD),
    (DOCUMENT_TYPE_NIT, keys::DOCUMENT_TYPE_NIT),
    (DOCUMENT_TYPE_PASSPORT, keys::DOCUMENT_TYPE_PASSPORT),
];

pub fn withholding_base_name(base: WithholdingBase) -> String {
    t(match base {
        WithholdingBase::Subtotal => keys::WITHHOLDINGS_BASE_SUBTOTAL,
        WithholdingBase::Taxes => keys::WITHHOLDINGS_BASE_TAXES,
        WithholdingBase::Tax => keys::WITHHOLDINGS_BASE_TAX,
    })
}

/// Catalog base column: `On IVA` for a tax base, the plain base name
/// otherwise. A deleted catalog tax reads as `Tax deleted`.
pub fn catalog_base_label(w: &Withholding, taxes: &[Tax]) -> String {
    if w.base != WithholdingBase::Tax {
        return withholding_base_name(w.base);
    }
    match catalog_tax_name(w, taxes) {
        tax if tax.is_empty() => t(keys::WITHHOLDINGS_BASE_TAX_REMOVED),
        tax => t_with(keys::WITHHOLDINGS_BASE_TAX_OF, &[(keys::P_TAX, &tax)]),
    }
}

/// Name of the catalog tax a `Tax` base points to.
pub fn catalog_tax_name(w: &Withholding, taxes: &[Tax]) -> String {
    w.base_tax_id
        .and_then(|id| taxes.iter().find(|t| t.id == Some(id)))
        .map(|t| t.name.clone())
        .unwrap_or_default()
}

/// Blocking message for a withholding whose tax line left the document.
pub fn tax_unresolved_message(w: &InvoiceWithholding) -> String {
    t_with(
        keys::EDITOR_WITHHOLDING_TAX_UNRESOLVED,
        &[(keys::P_NAME, &prefixed_name(&w.name))],
    )
}

fn base_tax_name(w: &InvoiceWithholding, taxes: &[InvoiceTax]) -> String {
    w.base_tax(taxes)
        .map(|tax| tax.name.clone())
        .or_else(|| w.base_tax_key.clone())
        .unwrap_or_default()
}

/// `{name} ({percent})`, or `{name} ({percent} of taxes)` for a taxes base.
/// With a subtrahend: `{name} ({percent} - subtrahend Bs 400,00)`, plus
/// ` ≈ {converted}` (in `symbol`) when the subtrahend is not in the invoice
/// currency. The name always carries the `Ret.` prefix, once.
pub fn withholding_label(
    w: &InvoiceWithholding,
    taxes: &[InvoiceTax],
    ctx: &RateContext,
    symbol: &str,
) -> String {
    let name = prefixed_name(&w.name);
    let percent = format::percent(w.rate);
    let Some(subtrahend) = w.effective_subtrahend() else {
        return match w.base {
            WithholdingBase::Subtotal => format!("{name} ({percent})"),
            WithholdingBase::Taxes => t_with(
                keys::TOTALS_WITHHOLDING_TAXES,
                &[(keys::P_NAME, &name), (keys::P_PERCENT, &percent)],
            ),
            WithholdingBase::Tax => t_with(
                keys::TOTALS_WITHHOLDING_TAX,
                &[
                    (keys::P_NAME, &name),
                    (keys::P_PERCENT, &percent),
                    (keys::P_TAX, &base_tax_name(w, taxes)),
                ],
            ),
        };
    };
    let rate = match w.base {
        WithholdingBase::Subtotal => percent,
        WithholdingBase::Taxes => t_with(
            keys::TOTALS_WITHHOLDING_TAXES_RATE,
            &[(keys::P_PERCENT, &percent)],
        ),
        WithholdingBase::Tax => t_with(
            keys::TOTALS_WITHHOLDING_TAX_RATE,
            &[
                (keys::P_PERCENT, &percent),
                (keys::P_TAX, &base_tax_name(w, taxes)),
            ],
        ),
    };
    let converted = match w.converted_subtrahend(ctx) {
        Some(value)
            if !w
                .subtrahend_currency()
                .eq_ignore_ascii_case(ctx.currency.trim()) =>
        {
            format!(" \u{2248} {}", format::money(value, symbol))
        }
        _ => String::new(),
    };
    t_with(
        keys::TOTALS_WITHHOLDING_SUBTRAHEND,
        &[
            (keys::P_NAME, &name),
            (keys::P_RATE, &rate),
            (
                keys::P_SUBTRAHEND,
                &format::money(subtrahend, w.subtrahend_symbol()),
            ),
            (keys::P_CONVERTED, &converted),
        ],
    )
}

pub fn subtrahend_kind_name(kind: SubtrahendKind) -> String {
    t(match kind {
        SubtrahendKind::None => keys::WITHHOLDINGS_KIND_NONE,
        SubtrahendKind::Fixed => keys::WITHHOLDINGS_KIND_FIXED,
        SubtrahendKind::TaxUnitFactor => keys::WITHHOLDINGS_KIND_TAX_UNIT,
    })
}

/// Catalog subtrahend column of a tax unit withholding: `U.T. × 83,3334`.
pub fn tax_unit_factor_summary(w: &Withholding) -> String {
    let factor = w.subtrahend_factor.map(format::rate).unwrap_or_default();
    format!(
        "{} \u{d7} {factor}",
        t(keys::WITHHOLDINGS_KIND_TAX_UNIT_SHORT)
    )
}

/// `Subtrahend: T.U. 43,00 x 3 % x 83,3334 = 107,50` for a tax unit
/// subtrahend whose U.T. and factor are known.
pub fn subtrahend_formula(w: &InvoiceWithholding) -> Option<String> {
    if w.subtrahend_kind != SubtrahendKind::TaxUnitFactor {
        return None;
    }
    let amount = w.tax_unit_subtrahend()?;
    Some(t_with(
        keys::TOTALS_SUBTRAHEND_FORMULA,
        &[
            (keys::P_UT, &format::amount(w.tax_unit_value?)),
            (keys::P_PERCENT, &format::percent(w.rate)),
            (keys::P_FACTOR, &format::rate(w.subtrahend_factor?)),
            (keys::P_AMOUNT, &format::amount(amount)),
        ],
    ))
}

/// Blocking message for a subtrahend whose currency the invoice cannot convert.
pub fn subtrahend_unavailable_message(w: &InvoiceWithholding) -> String {
    t_with(
        keys::EDITOR_WITHHOLDING_SUBTRAHEND_UNAVAILABLE,
        &[(keys::P_CURRENCY, w.subtrahend_currency())],
    )
}

pub fn currency_name(code: &str) -> String {
    CURRENCY_NAMES
        .iter()
        .find(|(known, _)| known.eq_ignore_ascii_case(code))
        .map(|(_, key)| t(key))
        .unwrap_or_else(|| code.to_string())
}

/// Display name of a rate source wire code; an unknown code is shown as is.
pub fn rate_source_name(code: &str) -> String {
    match code {
        RATE_SOURCE_BCV => t(keys::RATE_SOURCE_BCV),
        RATE_SOURCE_FRANKFURTER => t(keys::RATE_SOURCE_FRANKFURTER),
        RATE_SOURCE_BINANCE_P2P => t(keys::RATE_SOURCE_BINANCE_P2P),
        other => other.to_string(),
    }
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

/// Status label inside a direction: a pending received invoice is "Por pagar"
/// (to pay); every other label is shared.
pub fn invoice_status_in(direction: InvoiceDirection, status: InvoiceStatus) -> String {
    match (direction, status) {
        (InvoiceDirection::Received, InvoiceStatus::Pending) => t(keys::STATUS_TO_PAY),
        _ => invoice_status(status),
    }
}

/// Small line under a note's number in the list: the supplier reference of
/// a payment note, or the non-fiscal mark of a collection note.
pub fn list_number_note(invoice: &Invoice) -> Option<String> {
    if invoice.direction.has_supplier_reference() {
        let reference = invoice.supplier_reference.trim();
        (!reference.is_empty()).then(|| supplier_reference_line(reference))
    } else {
        (!invoice.fiscal).then(|| fiscal_kind(false))
    }
}

/// "REF. PROVEEDOR {ref}" under the number of a payment note.
pub fn supplier_reference_line(reference: &str) -> String {
    t_with(keys::SHEET_SUPPLIER_REF, &[(keys::P_REFERENCE, reference)])
}

pub fn fiscal_kind(fiscal: bool) -> String {
    t(if fiscal {
        keys::FISCAL_FISCAL
    } else {
        keys::FISCAL_NON_FISCAL
    })
}

/// Title of an invoice being edited or viewed: "Nota de cobro 000001" or
/// "Nota de pago A-7".
pub fn invoice_edit_title(direction: InvoiceDirection, number: &str) -> String {
    t_with(
        match direction {
            InvoiceDirection::Issued => keys::EDITOR_TITLE_EDIT,
            InvoiceDirection::Received => keys::EDITOR_TITLE_EDIT_RECEIVED,
        },
        &[(keys::P_NUMBER, number)],
    )
}

pub fn direction(direction: InvoiceDirection) -> String {
    t(match direction {
        InvoiceDirection::Issued => keys::DIRECTION_ISSUED,
        InvoiceDirection::Received => keys::DIRECTION_RECEIVED,
    })
}

/// Name of the invoice counterparty: client when issuing, supplier when
/// receiving.
pub fn counterparty(direction: InvoiceDirection) -> String {
    t(match direction {
        InvoiceDirection::Issued => keys::COL_CLIENT,
        InvoiceDirection::Received => keys::COUNTERPARTY_SUPPLIER,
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

pub fn backup_status(status: BackupStatus) -> String {
    t(match status {
        BackupStatus::Pending => keys::BACKUPS_STATUS_PENDING,
        BackupStatus::Running => keys::BACKUPS_STATUS_RUNNING,
        BackupStatus::Succeeded => keys::BACKUPS_STATUS_SUCCEEDED,
        BackupStatus::Failed => keys::BACKUPS_STATUS_FAILED,
    })
}

pub fn backup_kind(kind: BackupKind) -> String {
    t(match kind {
        BackupKind::Manual => keys::BACKUPS_KIND_MANUAL,
        BackupKind::Scheduled => keys::BACKUPS_KIND_SCHEDULED,
    })
}

pub fn backup_frequency(frequency: Frequency) -> String {
    t(match frequency {
        Frequency::Daily => keys::BACKUPS_FREQUENCY_DAILY,
        Frequency::Weekly => keys::BACKUPS_FREQUENCY_WEEKLY,
        Frequency::Monthly => keys::BACKUPS_FREQUENCY_MONTHLY,
    })
}

pub fn backup_weekday(day: Weekday) -> String {
    t(match day {
        Weekday::Monday => keys::BACKUPS_WEEKDAY_MONDAY,
        Weekday::Tuesday => keys::BACKUPS_WEEKDAY_TUESDAY,
        Weekday::Wednesday => keys::BACKUPS_WEEKDAY_WEDNESDAY,
        Weekday::Thursday => keys::BACKUPS_WEEKDAY_THURSDAY,
        Weekday::Friday => keys::BACKUPS_WEEKDAY_FRIDAY,
        Weekday::Saturday => keys::BACKUPS_WEEKDAY_SATURDAY,
        Weekday::Sunday => keys::BACKUPS_WEEKDAY_SUNDAY,
    })
}

pub fn backup_settings_issue(issue: SettingsIssue) -> String {
    t(match issue {
        SettingsIssue::Weekday => keys::BACKUPS_ISSUE_WEEKDAY,
        SettingsIssue::DayOfMonth => keys::BACKUPS_ISSUE_DAY_OF_MONTH,
        SettingsIssue::Time => keys::BACKUPS_ISSUE_TIME,
        SettingsIssue::Timezone => keys::BACKUPS_ISSUE_TIMEZONE,
        SettingsIssue::Retention => keys::BACKUPS_ISSUE_RETENTION,
    })
}

pub fn locale_name(locale: Locale) -> String {
    t(match locale {
        Locale::Es => keys::LOCALE_ES,
        Locale::En => keys::LOCALE_EN,
    })
}

/// "Updated 4 min ago" for a rate of the given age in seconds.
pub fn rate_age_label(age_seconds: u64) -> String {
    match RateAge::from_seconds(age_seconds) {
        RateAge::JustNow => t(keys::EDITOR_RATE_AGE_NOW),
        RateAge::Minutes(n) => rate_age_count(keys::EDITOR_RATE_AGE_MINUTES, n),
        RateAge::Hours(n) => rate_age_count(keys::EDITOR_RATE_AGE_HOURS, n),
        RateAge::Days(n) => rate_age_count(keys::EDITOR_RATE_AGE_DAYS, n),
    }
}

fn rate_age_count(key: &str, count: u64) -> String {
    t_with(key, &[(keys::P_COUNT, &count.to_string())])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{PRESET_CURRENCIES, RateContext};

    #[test]
    fn list_shows_the_supplier_reference_of_payment_notes_and_the_mark_of_non_fiscal_ones() {
        crate::i18n::set_locale(Locale::Es);
        let payment = Invoice {
            direction: InvoiceDirection::Received,
            supplier_reference: "F-7781".into(),
            ..Invoice::new()
        };
        assert_eq!(
            list_number_note(&payment).as_deref(),
            Some("REF. PROVEEDOR F-7781")
        );
        let non_fiscal = Invoice {
            fiscal: false,
            ..Invoice::new()
        };
        assert_eq!(list_number_note(&non_fiscal), Some(fiscal_kind(false)));
        assert_eq!(list_number_note(&Invoice::new()), None);
    }

    #[test]
    fn edit_title_follows_the_direction() {
        crate::i18n::set_locale(Locale::Es);
        assert_eq!(
            invoice_edit_title(InvoiceDirection::Issued, "000001"),
            "Nota de cobro 000001"
        );
        assert_eq!(
            invoice_edit_title(InvoiceDirection::Received, "A-7"),
            "Nota de pago A-7"
        );
        crate::i18n::set_locale(Locale::En);
        assert_eq!(
            invoice_edit_title(InvoiceDirection::Received, "A-7"),
            "Payment note A-7"
        );
        crate::i18n::set_locale(Locale::Es);
    }

    #[test]
    fn rate_age_label_reads_in_both_languages() {
        let cases = [
            (0, "Actualizado hace un momento", "Updated just now"),
            (59, "Actualizado hace un momento", "Updated just now"),
            (240, "Actualizado hace 4 min", "Updated 4 min ago"),
            (3_599, "Actualizado hace 59 min", "Updated 59 min ago"),
            (7_200, "Actualizado hace 2 h", "Updated 2 h ago"),
            (259_200, "Actualizado hace 3 d", "Updated 3 d ago"),
        ];
        for (seconds, es, en) in cases {
            crate::i18n::set_locale(Locale::Es);
            assert_eq!(rate_age_label(seconds), es);
            crate::i18n::set_locale(Locale::En);
            assert_eq!(rate_age_label(seconds), en);
        }
        crate::i18n::set_locale(Locale::Es);
    }

    fn islr(subtrahend: Option<f64>, base: WithholdingBase) -> InvoiceWithholding {
        InvoiceWithholding {
            id: None,
            withholding_id: None,
            name: "Ret. ISLR".into(),
            rate: 3.0,
            base,
            base_tax_key: None,
            subtrahend,
            subtrahend_currency_code: "VES".into(),
            subtrahend_currency_symbol: "Bs".into(),
            subtrahend_kind: SubtrahendKind::infer_legacy(subtrahend),
            subtrahend_factor: None,
            tax_unit_value: None,
        }
    }

    #[test]
    fn tax_unit_formula_spells_out_the_figures_in_both_languages() {
        let w = InvoiceWithholding {
            subtrahend_kind: SubtrahendKind::TaxUnitFactor,
            subtrahend_factor: Some(83.3334),
            tax_unit_value: Some(43.0),
            ..islr(None, WithholdingBase::Subtotal)
        };
        crate::i18n::set_locale(Locale::Es);
        assert_eq!(
            subtrahend_formula(&w).as_deref(),
            Some("Sustraendo: U.T. 43,00 \u{d7} 3 % \u{d7} 83,3334 = 107,50")
        );
        let ves = RateContext {
            currency: "VES",
            rate_currency: "USD",
            exchange_rate: 40.0,
        };
        assert_eq!(
            withholding_label(&w, &[], &ves, "Bs"),
            "Ret. ISLR (3 % \u{2212} sustraendo Bs 107,50)"
        );
        crate::i18n::set_locale(Locale::En);
        assert_eq!(
            subtrahend_formula(&w).as_deref(),
            Some("Subtrahend: T.U. 43,00 \u{d7} 3 % \u{d7} 83,3334 = 107,50")
        );
        crate::i18n::set_locale(Locale::Es);
        let unknown = InvoiceWithholding {
            tax_unit_value: None,
            ..w.clone()
        };
        assert_eq!(subtrahend_formula(&unknown), None);
        assert_eq!(
            subtrahend_formula(&islr(Some(400.0), WithholdingBase::Subtotal)),
            None
        );
    }

    #[test]
    fn withholding_label_shows_the_subtrahend_in_both_languages() {
        let ves = RateContext {
            currency: "VES",
            rate_currency: "USD",
            exchange_rate: 40.0,
        };
        let usd = RateContext {
            currency: "USD",
            rate_currency: "VES",
            exchange_rate: 0.025,
        };
        let plain = islr(None, WithholdingBase::Subtotal);
        let with = islr(Some(400.0), WithholdingBase::Subtotal);
        crate::i18n::set_locale(Locale::Es);
        assert_eq!(withholding_label(&plain, &[], &usd, "$"), "Ret. ISLR (3 %)");
        assert_eq!(
            withholding_label(&with, &[], &ves, "Bs"),
            "Ret. ISLR (3 % \u{2212} sustraendo Bs 400,00)"
        );
        assert_eq!(
            withholding_label(&with, &[], &usd, "$"),
            "Ret. ISLR (3 % \u{2212} sustraendo Bs 400,00 \u{2248} $10,00)"
        );
        let taxes = islr(Some(400.0), WithholdingBase::Taxes);
        assert_eq!(
            withholding_label(&taxes, &[], &ves, "Bs"),
            "Ret. ISLR (3 % de impuestos \u{2212} sustraendo Bs 400,00)"
        );
        crate::i18n::set_locale(Locale::En);
        assert_eq!(
            withholding_label(&with, &[], &usd, "$"),
            "Ret. ISLR (3 % \u{2212} subtrahend Bs 400,00 \u{2248} $10,00)"
        );
        crate::i18n::set_locale(Locale::Es);
    }

    #[test]
    fn same_currency_subtrahend_has_no_conversion_and_rate_currency_converts_up() {
        crate::i18n::set_locale(Locale::Es);
        let mut usd_sub = islr(Some(10.0), WithholdingBase::Subtotal);
        usd_sub.subtrahend_currency_code = "USD".into();
        usd_sub.subtrahend_currency_symbol = "$".into();
        let usd_invoice = RateContext {
            currency: "USD",
            rate_currency: "VES",
            exchange_rate: 0.025,
        };
        assert_eq!(
            withholding_label(&usd_sub, &[], &usd_invoice, "$"),
            "Ret. ISLR (3 % \u{2212} sustraendo $10,00)"
        );
        let ves_invoice = RateContext {
            currency: "VES",
            rate_currency: "USD",
            exchange_rate: 40.0,
        };
        assert_eq!(
            withholding_label(&usd_sub, &[], &ves_invoice, "Bs"),
            "Ret. ISLR (3 % \u{2212} sustraendo $10,00 \u{2248} Bs 400,00)"
        );
    }

    #[test]
    fn unavailable_message_names_the_subtrahend_currency() {
        let mut w = islr(Some(5.0), WithholdingBase::Subtotal);
        w.subtrahend_currency_code = "EUR".into();
        crate::i18n::set_locale(Locale::Es);
        assert_eq!(
            subtrahend_unavailable_message(&w),
            "El sustraendo est\u{e1} en EUR: la factura necesita EUR como moneda o como moneda de la tasa."
        );
        crate::i18n::set_locale(Locale::En);
        assert_eq!(
            subtrahend_unavailable_message(&w),
            "The subtrahend is in EUR: the invoice needs EUR as its currency or as its rate currency."
        );
        crate::i18n::set_locale(Locale::Es);
    }

    #[test]
    fn withholding_label_prefixes_ret_once() {
        crate::i18n::set_locale(Locale::Es);
        let c = RateContext {
            currency: "USD",
            rate_currency: "VES",
            exchange_rate: 0.025,
        };
        let mut w = islr(None, WithholdingBase::Subtotal);
        w.name = "ISLR".into();
        assert_eq!(withholding_label(&w, &[], &c, "$"), "Ret. ISLR (3 %)");
        w.name = " ret. iva ".into();
        assert_eq!(withholding_label(&w, &[], &c, "$"), "ret. iva (3 %)");
        w.name = "IVA".into();
        w.base = WithholdingBase::Taxes;
        assert_eq!(
            withholding_label(&w, &[], &c, "$"),
            "Ret. IVA (3 % de impuestos)"
        );
        crate::i18n::set_locale(Locale::En);
        w.subtrahend = Some(400.0);
        assert_eq!(
            withholding_label(&w, &[], &c, "$"),
            "Ret. IVA (3 % of taxes \u{2212} subtrahend Bs 400,00 \u{2248} $10,00)"
        );
        crate::i18n::set_locale(Locale::Es);
    }

    #[test]
    fn rate_sources_have_display_names_and_unknown_codes_pass_through() {
        crate::i18n::set_locale(Locale::En);
        assert_eq!(rate_source_name("binance_p2p"), "Binance P2P");
        assert_eq!(rate_source_name("bcv"), "BCV");
        assert_eq!(rate_source_name("frankfurter"), "Frankfurter (ECB)");
        assert_eq!(rate_source_name("other"), "other");
        crate::i18n::set_locale(Locale::Es);
    }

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
    fn pending_is_to_pay_only_for_received_invoices() {
        crate::i18n::set_locale(Locale::Es);
        let issued = InvoiceDirection::Issued;
        let received = InvoiceDirection::Received;
        assert_eq!(
            invoice_status_in(issued, InvoiceStatus::Pending),
            "Pendiente"
        );
        assert_eq!(
            invoice_status_in(received, InvoiceStatus::Pending),
            "Por pagar"
        );
        assert_eq!(invoice_status_in(received, InvoiceStatus::Paid), "Pagada");
        assert_eq!(counterparty(issued), "Cliente");
        assert_eq!(counterparty(received), "Proveedor");
        crate::i18n::set_locale(Locale::En);
        assert_eq!(
            invoice_status_in(received, InvoiceStatus::Pending),
            "To pay"
        );
        assert_eq!(invoice_status_in(issued, InvoiceStatus::Pending), "Pending");
        assert_eq!(direction(received), "Payable");
        assert_eq!(direction(issued), "Receivable");
        crate::i18n::set_locale(Locale::Es);
    }

    #[test]
    fn backup_labels_exist_in_both_languages() {
        crate::i18n::set_locale(Locale::Es);
        let status: Vec<String> = [
            BackupStatus::Pending,
            BackupStatus::Running,
            BackupStatus::Succeeded,
            BackupStatus::Failed,
        ]
        .into_iter()
        .map(backup_status)
        .collect();
        assert_eq!(status, ["Pendiente", "En curso", "Exitoso", "Fallido"]);
        assert_eq!(backup_weekday(Weekday::Wednesday), "Miércoles");
        assert_eq!(backup_frequency(Frequency::Monthly), "Mensual");
        assert_eq!(backup_kind(BackupKind::Scheduled), "Programado");
        crate::i18n::set_locale(Locale::En);
        assert_eq!(backup_weekday(Weekday::Wednesday), "Wednesday");
        assert_eq!(backup_frequency(Frequency::Weekly), "Weekly");
        assert_eq!(backup_kind(BackupKind::Manual), "Manual");
        assert!(backup_settings_issue(SettingsIssue::Time).contains("HH:MM"));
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

    #[test]
    fn tax_base_label_names_the_tax_in_both_languages() {
        let ctx = RateContext {
            currency: "VES",
            rate_currency: "USD",
            exchange_rate: 40.0,
        };
        let taxes = [InvoiceTax {
            id: None,
            tax_id: Some(7),
            key: "t1".into(),
            name: "IVA".into(),
            rate: 16.0,
        }];
        let mut w = islr(None, WithholdingBase::Tax);
        w.name = "IVA".into();
        w.rate = 75.0;
        w.base_tax_key = Some("t1".into());
        crate::i18n::set_locale(Locale::Es);
        assert_eq!(
            withholding_label(&w, &taxes, &ctx, "Bs"),
            "Ret. IVA (75 % de IVA)"
        );
        crate::i18n::set_locale(Locale::En);
        assert_eq!(
            withholding_label(&w, &taxes, &ctx, "Bs"),
            "Ret. IVA (75 % of IVA)"
        );
        crate::i18n::set_locale(Locale::Es);
        let catalog = Withholding {
            base: WithholdingBase::Tax,
            base_tax_id: Some(7),
            ..Withholding::new()
        };
        let tax = Tax {
            id: Some(7),
            name: "IVA".into(),
            ..Tax::new()
        };
        assert_eq!(catalog_base_label(&catalog, &[tax]), "Sobre IVA");
        assert_eq!(catalog_base_label(&catalog, &[]), "Impuesto eliminado");
    }
}
