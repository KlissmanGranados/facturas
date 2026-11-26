use std::collections::HashMap;

use crate::domain::error::{ErrorCode, ErrorParam};
use crate::domain::settings::Language;

const CATALOG_ES: &str = include_str!("../../locales/es.json");
const CATALOG_EN: &str = include_str!("../../locales/en.json");
const PLACEHOLDER_OPEN: char = '{';
const PLACEHOLDER_CLOSE: char = '}';
const LANGUAGE_RANGE_SEPARATOR: char = ',';
const PARAMETER_SEPARATOR: char = ';';
const SUBTAG_SEPARATOR: char = '-';
const QUALITY_PREFIX: &str = "q=";
const DEFAULT_QUALITY: f32 = 1.0;

#[derive(Debug, thiserror::Error)]
#[error("message catalog {language} is not valid JSON: {source}")]
pub struct CatalogError {
    language: &'static str,
    source: serde_json::Error,
}

#[derive(Debug, Clone)]
pub struct Catalog {
    messages: HashMap<Language, HashMap<String, String>>,
    fallback: Language,
}

fn source_of(language: Language) -> &'static str {
    match language {
        Language::Es => CATALOG_ES,
        Language::En => CATALOG_EN,
    }
}

impl Catalog {
    pub fn load(fallback: Language) -> Result<Self, CatalogError> {
        let mut messages = HashMap::new();
        for language in Language::ALL {
            let parsed: HashMap<String, String> = serde_json::from_str(source_of(language))
                .map_err(|source| CatalogError {
                    language: language.as_str(),
                    source,
                })?;
            messages.insert(language, parsed);
        }
        Ok(Self { messages, fallback })
    }

    pub fn fallback(&self) -> Language {
        self.fallback
    }

    pub fn has(&self, language: Language, code: ErrorCode) -> bool {
        self.messages
            .get(&language)
            .is_some_and(|catalog| catalog.contains_key(code.as_str()))
    }

    pub fn message(
        &self,
        language: Language,
        code: ErrorCode,
        params: &[(ErrorParam, String)],
    ) -> String {
        let template = [language, self.fallback]
            .iter()
            .find_map(|candidate| self.messages.get(candidate)?.get(code.as_str()))
            .cloned()
            .unwrap_or_else(|| code.as_str().to_string());
        params.iter().fold(template, |text, (param, value)| {
            text.replace(
                &format!("{PLACEHOLDER_OPEN}{}{PLACEHOLDER_CLOSE}", param.as_str()),
                value,
            )
        })
    }

    pub fn resolve(&self, accept_language: Option<&str>) -> Language {
        resolve_language(accept_language, self.fallback)
    }
}

pub fn resolve_language(accept_language: Option<&str>, fallback: Language) -> Language {
    let Some(header) = accept_language else {
        return fallback;
    };
    let mut candidates: Vec<(f32, usize, Language)> = header
        .split(LANGUAGE_RANGE_SEPARATOR)
        .enumerate()
        .filter_map(|(position, range)| {
            let mut parts = range.split(PARAMETER_SEPARATOR);
            let tag = parts.next()?.trim().to_lowercase();
            let primary = tag.split(SUBTAG_SEPARATOR).next()?;
            let language = Language::parse(primary)?;
            let quality = parts
                .filter_map(|part| {
                    part.trim()
                        .strip_prefix(QUALITY_PREFIX)?
                        .parse::<f32>()
                        .ok()
                })
                .next()
                .unwrap_or(DEFAULT_QUALITY);
            (quality > 0.0).then_some((quality, position, language))
        })
        .collect();
    candidates.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    candidates
        .first()
        .map(|(_, _, language)| *language)
        .unwrap_or(fallback)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use strum::IntoEnumIterator;

    use super::*;

    #[test]
    fn every_error_code_has_a_message_in_every_language() {
        let catalog = Catalog::load(Language::Es).unwrap();
        for language in Language::ALL {
            for code in ErrorCode::iter() {
                assert!(
                    catalog.has(language, code),
                    "{} missing {}",
                    language.as_str(),
                    code.as_str()
                );
            }
        }
    }

    #[test]
    fn catalogs_have_no_unknown_keys_and_only_known_placeholders() {
        let codes: HashSet<&str> = ErrorCode::iter().map(ErrorCode::as_str).collect();
        let params: HashSet<String> = ErrorParam::iter()
            .map(|param| format!("{PLACEHOLDER_OPEN}{}{PLACEHOLDER_CLOSE}", param.as_str()))
            .collect();
        for language in Language::ALL {
            let parsed: HashMap<String, String> =
                serde_json::from_str(source_of(language)).unwrap();
            for (key, text) in parsed {
                assert!(codes.contains(key.as_str()), "unknown key {key}");
                let mut rest = text.as_str();
                while let Some(start) = rest.find(PLACEHOLDER_OPEN) {
                    let end = rest[start..].find(PLACEHOLDER_CLOSE).unwrap() + start;
                    assert!(
                        params.contains(&rest[start..=end]),
                        "unknown placeholder in {key}"
                    );
                    rest = &rest[end + 1..];
                }
            }
        }
    }

    #[test]
    fn messages_interpolate_parameters() {
        let catalog = Catalog::load(Language::Es).unwrap();
        let params = vec![(ErrorParam::Number, "000001".to_string())];
        assert_eq!(
            catalog.message(Language::Es, ErrorCode::InvoiceNumberDuplicated, &params),
            "Ya existe una factura con el número \"000001\""
        );
        assert_eq!(
            catalog.message(Language::En, ErrorCode::InvoiceNumberDuplicated, &params),
            "An invoice with number \"000001\" already exists"
        );
    }

    #[test]
    fn chain_break_message_states_the_missing_amount() {
        let catalog = Catalog::load(Language::Es).unwrap();
        let params = vec![
            (ErrorParam::Line, "127".to_string()),
            (ErrorParam::Amount, "10.992,00".to_string()),
            (ErrorParam::From, "29/05/2026".to_string()),
            (ErrorParam::To, "02/06/2026".to_string()),
        ];
        assert_eq!(
            catalog.message(Language::Es, ErrorCode::StatementValidationFailed, &params),
            "El saldo del estado de cuenta no cuadra en la línea 127: falta un movimiento de 10.992,00 Bs entre el 29/05/2026 y el 02/06/2026"
        );
        assert_eq!(
            catalog.message(Language::En, ErrorCode::StatementValidationFailed, &params),
            "The statement balance does not add up at line 127: a transaction of 10.992,00 Bs is missing between 29/05/2026 and 02/06/2026"
        );
    }

    #[test]
    fn accept_language_resolution() {
        assert_eq!(resolve_language(None, Language::Es), Language::Es);
        assert_eq!(resolve_language(Some("en"), Language::Es), Language::En);
        assert_eq!(
            resolve_language(Some("en-US,en;q=0.9"), Language::Es),
            Language::En
        );
        assert_eq!(
            resolve_language(Some("fr, es;q=0.5, en;q=0.8"), Language::Es),
            Language::En
        );
        assert_eq!(resolve_language(Some("fr"), Language::En), Language::En);
        assert_eq!(resolve_language(Some("en;q=0"), Language::Es), Language::Es);
        assert_eq!(resolve_language(Some("ES-ve"), Language::En), Language::Es);
    }
}
