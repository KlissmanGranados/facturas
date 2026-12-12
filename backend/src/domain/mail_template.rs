//! Email templates: a subject and a body with `{{variable}}` placeholders
//! the account fills in for each invoice it emails.

use chrono::{Datelike, NaiveDate};

use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};
use super::format::Separators;
use super::invoice::Invoice;
use super::settings::Language;

const OPEN: &str = "{{";
const CLOSE: &str = "}}";
const DATE_PATTERN: &str = "%d/%m/%Y";

/// A variable a template may use, with its meaning and an example value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Variable {
    pub name: &'static str,
    description_es: &'static str,
    description_en: &'static str,
    example_es: &'static str,
    example_en: &'static str,
}

impl Variable {
    pub fn description(&self, language: Language) -> &'static str {
        match language {
            Language::Es => self.description_es,
            Language::En => self.description_en,
        }
    }

    pub fn example(&self, language: Language) -> &'static str {
        match language {
            Language::Es => self.example_es,
            Language::En => self.example_en,
        }
    }
}

/// The closed set of variables, in the order the UI lists them.
pub const VARIABLES: [Variable; 10] = [
    Variable {
        name: "client_name",
        description_es: "Nombre del cliente",
        description_en: "Client name",
        example_es: "Acme C.A.",
        example_en: "Acme C.A.",
    },
    Variable {
        name: "client_document",
        description_es: "Documento del cliente: tipo y número",
        description_en: "Client document: type and number",
        example_es: "RIF J-12345678-9",
        example_en: "RIF J-12345678-9",
    },
    Variable {
        name: "invoice_number",
        description_es: "Número de la factura",
        description_en: "Invoice number",
        example_es: "000123",
        example_en: "000123",
    },
    Variable {
        name: "invoice_date",
        description_es: "Fecha de la factura (dd/mm/aaaa)",
        description_en: "Invoice date (dd/mm/yyyy)",
        example_es: "26/11/2026",
        example_en: "26/11/2026",
    },
    Variable {
        name: "invoice_month",
        description_es: "Mes y año de la factura",
        description_en: "Month and year of the invoice",
        example_es: "noviembre 2026",
        example_en: "November 2026",
    },
    Variable {
        name: "invoice_year",
        description_es: "Año de la factura",
        description_en: "Year of the invoice",
        example_es: "2026",
        example_en: "2026",
    },
    Variable {
        name: "invoice_total",
        description_es: "Monto a pagar (neto de retenciones) con el símbolo de la moneda",
        description_en: "Amount due (net of withholdings) with the currency symbol",
        example_es: "Bs 1.234,56",
        example_en: "$1,234.56",
    },
    Variable {
        name: "invoice_currency",
        description_es: "Código de la moneda de la factura",
        description_en: "Invoice currency code",
        example_es: "VES",
        example_en: "USD",
    },
    Variable {
        name: "issuer_name",
        description_es: "Nombre del emisor de la cuenta",
        description_en: "Account issuer name",
        example_es: "Mi Empresa C.A.",
        example_en: "My Company LLC",
    },
    Variable {
        name: "sender_name",
        description_es: "Nombre del remitente de correo con que se envía",
        description_en: "Name of the mail sender it goes out through",
        example_es: "Facturación Mi Empresa",
        example_en: "My Company Billing",
    },
];

/// One piece of a parsed template.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Segment<'a> {
    Text(&'a str),
    Variable(&'a str),
}

/// Same token rule as the web client: ASCII letters, digits and underscore.
fn is_name(candidate: &str) -> bool {
    !candidate.is_empty()
        && candidate
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Splits `text` into literal text and `{{ name }}` placeholders. Anything
/// that is not a well-formed placeholder (single braces, an unclosed `{{`,
/// a name with spaces) stays literal.
fn parse(text: &str) -> Vec<Segment<'_>> {
    let mut segments = Vec::new();
    let rest = text;
    let mut literal_start = 0;
    let mut cursor = 0;
    while let Some(open) = rest[cursor..].find(OPEN).map(|at| at + cursor) {
        let inner_start = open + OPEN.len();
        let Some(close) = rest[inner_start..].find(CLOSE).map(|at| at + inner_start) else {
            break;
        };
        let name = rest[inner_start..close].trim();
        if is_name(name) {
            if open > literal_start {
                segments.push(Segment::Text(&rest[literal_start..open]));
            }
            segments.push(Segment::Variable(name));
            cursor = close + CLOSE.len();
            literal_start = cursor;
        } else {
            cursor = open + 1;
        }
    }
    if literal_start < rest.len() {
        segments.push(Segment::Text(&rest[literal_start..]));
    }
    segments
}

fn is_known(name: &str) -> bool {
    VARIABLES.iter().any(|variable| variable.name == name)
}

/// Fails with `mail_template.unknown_variable` (naming it) when the subject
/// or the body uses a variable outside the catalog.
pub fn validate(subject: &str, body: &str) -> DomainResult<()> {
    for text in [subject, body] {
        for segment in parse(text) {
            if let Segment::Variable(name) = segment
                && !is_known(name)
            {
                return Err(Failure::new(ErrorCode::MailTemplateUnknownVariable)
                    .with(ErrorParam::Name, name));
            }
        }
    }
    Ok(())
}

/// The values of the variables for one email.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MailValues(Vec<(&'static str, String)>);

impl MailValues {
    fn get(&self, name: &str) -> &str {
        self.0
            .iter()
            .find(|(key, _)| *key == name)
            .map_or("", |(_, value)| value.as_str())
    }

    /// The example values the UI shows (and previews without an invoice).
    pub fn examples(language: Language) -> Self {
        Self(
            VARIABLES
                .iter()
                .map(|variable| (variable.name, variable.example(language).to_string()))
                .collect(),
        )
    }

    /// The values of `facts`' invoice.
    pub fn of_invoice(facts: &InvoiceFacts<'_>) -> Self {
        let invoice = facts.invoice;
        let separators = Separators::of(facts.language);
        let symbol = invoice.currency_symbol.trim();
        let symbol = if symbol.is_empty() {
            invoice.currency_code.as_str()
        } else {
            symbol
        };
        let total = separators.money(invoice.totals().amount_due, symbol);
        let document = format!(
            "{} {}",
            facts.client_document_type.trim(),
            facts.client_document_number.trim()
        );
        let values = [
            ("client_name", facts.client_name.trim().to_string()),
            ("client_document", document.trim().to_string()),
            ("invoice_number", invoice.invoice_number.trim().to_string()),
            (
                "invoice_date",
                invoice.date.format(DATE_PATTERN).to_string(),
            ),
            (
                "invoice_month",
                format!(
                    "{} {}",
                    month_name(facts.language, invoice.date),
                    invoice.date.year()
                ),
            ),
            ("invoice_year", invoice.date.year().to_string()),
            ("invoice_total", total),
            ("invoice_currency", invoice.currency_code.trim().to_string()),
            ("issuer_name", facts.issuer_name.trim().to_string()),
            ("sender_name", facts.sender_name.trim().to_string()),
        ];
        Self(values.into_iter().collect())
    }
}

/// What the values of an invoice email are built from.
#[derive(Debug, Clone, Copy)]
pub struct InvoiceFacts<'a> {
    pub invoice: &'a Invoice,
    pub client_name: &'a str,
    pub client_document_type: &'a str,
    pub client_document_number: &'a str,
    pub issuer_name: &'a str,
    /// The sender's from name, else its name; empty for the server's SMTP.
    pub sender_name: &'a str,
    /// The account's language: month names and number formats.
    pub language: Language,
}

const MONTHS_ES: [&str; 12] = [
    "enero",
    "febrero",
    "marzo",
    "abril",
    "mayo",
    "junio",
    "julio",
    "agosto",
    "septiembre",
    "octubre",
    "noviembre",
    "diciembre",
];
const MONTHS_EN: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

fn month_name(language: Language, date: NaiveDate) -> &'static str {
    let months = match language {
        Language::Es => &MONTHS_ES,
        Language::En => &MONTHS_EN,
    };
    months[date.month0() as usize]
}

/// Fills the placeholders of `template`; a variable without a value renders
/// empty.
pub fn render(template: &str, values: &MailValues) -> String {
    parse(template)
        .into_iter()
        .map(|segment| match segment {
            Segment::Text(text) => text,
            Segment::Variable(name) => values.get(name),
        })
        .collect()
}

/// Joins the lines of `subject` into one: a subject never spans lines.
pub fn single_line(subject: &str) -> String {
    subject
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// The subject and body of an email, rendered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedMail {
    pub subject: String,
    pub body: String,
}

/// Renders a template's subject (on one line) and body.
pub fn render_mail(subject: &str, body: &str, values: &MailValues) -> RenderedMail {
    RenderedMail {
        subject: single_line(&render(subject, values)),
        body: render(body, values),
    }
}

/// A stored email template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailTemplate {
    pub id: i64,
    pub name: String,
    pub subject: String,
    pub body: String,
    pub is_default: bool,
}

/// A validated template ready to be stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailTemplateDraft {
    pub name: String,
    pub subject: String,
    pub body: String,
}

/// A template as the owner submits it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct MailTemplateInput {
    pub name: String,
    pub subject: String,
    pub body: String,
}

impl MailTemplateInput {
    /// The name and subject are required (trimmed); the body may be empty;
    /// subject and body may only use the catalog's variables.
    pub fn prepare(&self) -> DomainResult<MailTemplateDraft> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(ErrorCode::MailTemplateNameRequired.into());
        }
        let subject = self.subject.trim();
        if subject.is_empty() {
            return Err(ErrorCode::MailTemplateSubjectRequired.into());
        }
        validate(subject, &self.body)?;
        Ok(MailTemplateDraft {
            name: name.to_string(),
            subject: subject.to_string(),
            body: self.body.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::invoice::{
        InvoiceDirection, InvoiceItem, InvoiceStatus, InvoiceTax, InvoiceWithholding,
    };
    use crate::domain::withholding::WithholdingBase;

    fn invoice() -> Invoice {
        Invoice {
            id: 1,
            direction: InvoiceDirection::Issued,
            invoice_number: "000123".into(),
            supplier_reference: None,
            fiscal: true,
            date: NaiveDate::from_ymd_opt(2026, 11, 26).unwrap(),
            client_id: 1,
            notes: String::new(),
            currency_code: "VES".into(),
            currency_symbol: "Bs".into(),
            exchange_rate: 36.5,
            exchange_rate_source: None,
            rate_currency_code: "USD".into(),
            rate_currency_symbol: "$".into(),
            amounts_in: Default::default(),
            attach_pdf: true,
            amounts_version: crate::domain::money::AmountsVersion::V1,
            status: InvoiceStatus::Pending,
            items: vec![InvoiceItem::new("Servicio", 1.0, 1000.0)],
            taxes: vec![InvoiceTax::new(None, "IVA", 16.0)],
            withholdings: vec![],
        }
    }

    fn values(invoice: &Invoice, language: Language) -> MailValues {
        MailValues::of_invoice(&InvoiceFacts {
            invoice,
            client_name: "Acme C.A.",
            client_document_type: "RIF",
            client_document_number: "J-123",
            issuer_name: "Mi Empresa",
            sender_name: "Facturación",
            language,
        })
    }

    const SUBJECT: &str = "{{client_name}} Factura {{invoice_number}} : {{invoice_date}}";
    const BODY: &str = "Hola, aquí le estoy dejando la factura de {{invoice_month}}";

    #[test]
    fn the_requested_example_renders_in_spanish() {
        let mail = render_mail(SUBJECT, BODY, &values(&invoice(), Language::Es));
        assert_eq!(mail.subject, "Acme C.A. Factura 000123 : 26/11/2026");
        assert_eq!(
            mail.body,
            "Hola, aquí le estoy dejando la factura de noviembre 2026"
        );
    }

    #[test]
    fn the_month_follows_the_account_language() {
        let mail = render_mail(SUBJECT, BODY, &values(&invoice(), Language::En));
        assert_eq!(mail.subject, "Acme C.A. Factura 000123 : 26/11/2026");
        assert_eq!(
            mail.body,
            "Hola, aquí le estoy dejando la factura de November 2026"
        );
    }

    #[test]
    fn inner_spaces_and_repeated_variables_are_filled() {
        let mail = render_mail(
            "{{ client_name }}/{{client_name}}/{{  invoice_year\t}}",
            "",
            &values(&invoice(), Language::Es),
        );
        assert_eq!(mail.subject, "Acme C.A./Acme C.A./2026");
    }

    #[test]
    fn single_braces_and_malformed_placeholders_stay_literal() {
        let text = "{client_name} {{ not valid }} {{unclosed {{}} }}";
        assert_eq!(render(text, &values(&invoice(), Language::Es)), text);
        assert_eq!(
            render("{{{client_name}}}", &values(&invoice(), Language::Es)),
            "{Acme C.A.}"
        );
        assert!(validate(text, text).is_ok());
    }

    #[test]
    fn names_follow_the_web_token_rule() {
        let failure = validate("{{ 9lives }}", "").unwrap_err();
        assert_eq!(failure.param(ErrorParam::Name), Some("9lives"));
        assert!(validate("{{ naïve }} {{a-b}}", "").is_ok());
    }

    #[test]
    fn unknown_variables_are_rejected_naming_them() {
        for (subject, body) in [("{{nope}}", ""), ("ok", "x {{ other_one }} y")] {
            let failure = validate(subject, body).unwrap_err();
            assert_eq!(failure.code, ErrorCode::MailTemplateUnknownVariable);
            let name = failure.param(ErrorParam::Name).unwrap();
            assert!(name == "nope" || name == "other_one");
        }
        let input = MailTemplateInput {
            name: "n".into(),
            subject: "{{client_name}}".into(),
            body: "{{typo}}".into(),
        };
        assert_eq!(
            input.prepare().unwrap_err().param(ErrorParam::Name),
            Some("typo")
        );
    }

    #[test]
    fn every_catalog_variable_validates_and_has_both_languages() {
        for variable in VARIABLES {
            let text = format!("{{{{{}}}}}", variable.name);
            assert!(validate(&text, "").is_ok());
            for language in Language::ALL {
                assert!(!variable.description(language).is_empty());
                assert!(!variable.example(language).is_empty());
            }
        }
    }

    #[test]
    fn a_newline_in_the_subject_collapses_to_one_line() {
        let mail = render_mail(
            "Factura\r\n{{invoice_number}}\n\n  fin ",
            "uno\ndos",
            &values(&invoice(), Language::Es),
        );
        assert_eq!(mail.subject, "Factura 000123 fin");
        assert_eq!(mail.body, "uno\ndos");
        let mut multiline = values(&invoice(), Language::Es);
        multiline.0[0].1 = "Acme\nC.A.".into();
        assert_eq!(
            render_mail("{{client_name}}", "", &multiline).subject,
            "Acme C.A."
        );
    }

    #[test]
    fn the_total_is_the_amount_due_net_of_withholdings_formatted_like_the_pdf() {
        let plain = invoice();
        // 1000 + 16% IVA.
        let mail = render_mail("{{invoice_total}}", "", &values(&plain, Language::Es));
        assert_eq!(mail.subject, "Bs 1.160,00");
        let mut withheld = invoice();
        withheld.withholdings.push(InvoiceWithholding::new(
            None,
            "Ret. IVA",
            75.0,
            WithholdingBase::Taxes,
        ));
        let net = withheld.totals().amount_due;
        assert!(net < 1160.0);
        let es = render_mail("{{invoice_total}}", "", &values(&withheld, Language::Es));
        assert_eq!(es.subject, Separators::ES.money(net, "Bs"));
        let en = render_mail("{{invoice_total}}", "", &values(&withheld, Language::En));
        assert_eq!(en.subject, Separators::EN.money(net, "Bs"));
    }

    #[test]
    fn document_issuer_sender_and_currency_values() {
        let mut invoice = invoice();
        let mail = render_mail(
            "{{client_document}}|{{issuer_name}}|{{sender_name}}|{{invoice_currency}}",
            "",
            &values(&invoice, Language::Es),
        );
        assert_eq!(mail.subject, "RIF J-123|Mi Empresa|Facturación|VES");
        invoice.currency_symbol = String::new();
        let blank = render_mail("{{invoice_total}}", "", &values(&invoice, Language::Es));
        assert_eq!(blank.subject, "VES 1.160,00");
    }

    #[test]
    fn missing_values_render_empty_and_examples_cover_the_catalog() {
        assert_eq!(render("a{{client_name}}b", &MailValues::default()), "ab");
        let examples = MailValues::examples(Language::Es);
        let mail = render_mail(SUBJECT, BODY, &examples);
        assert_eq!(mail.subject, "Acme C.A. Factura 000123 : 26/11/2026");
        assert!(mail.body.ends_with("noviembre 2026"));
    }

    #[test]
    fn the_input_requires_a_name_and_a_subject() {
        let blank = MailTemplateInput {
            name: "  ".into(),
            subject: "s".into(),
            body: String::new(),
        };
        assert_eq!(
            blank.prepare().unwrap_err().code,
            ErrorCode::MailTemplateNameRequired
        );
        let no_subject = MailTemplateInput {
            name: "n".into(),
            subject: " \n".into(),
            body: String::new(),
        };
        assert_eq!(
            no_subject.prepare().unwrap_err().code,
            ErrorCode::MailTemplateSubjectRequired
        );
        let ok = MailTemplateInput {
            name: " n ".into(),
            subject: " s ".into(),
            body: String::new(),
        };
        let draft = ok.prepare().unwrap();
        assert_eq!((draft.name.as_str(), draft.subject.as_str()), ("n", "s"));
    }

    #[test]
    fn the_total_follows_the_rounding_version_of_the_invoice() {
        use crate::domain::money::AmountsVersion;

        // `2.90` at 5 %: a half cent in the tax.
        let mut half_cent = invoice();
        half_cent.items = vec![InvoiceItem::new("Servicio", 1.0, 2.90)];
        half_cent.taxes = vec![InvoiceTax::new(None, "IVA", 5.0)];
        half_cent.amounts_version = AmountsVersion::V1;
        let old = render_mail("{{invoice_total}}", "", &values(&half_cent, Language::Es));
        assert_eq!(old.subject, "Bs 3,04");
        half_cent.amounts_version = AmountsVersion::V2;
        let new = render_mail("{{invoice_total}}", "", &values(&half_cent, Language::Es));
        assert_eq!(new.subject, "Bs 3,05");
    }
}
