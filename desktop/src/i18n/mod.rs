pub mod keys;

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::LazyLock;

use crate::domain::Locale;

const ES_SOURCE: &str = include_str!("../../locales/es.json");
const EN_SOURCE: &str = include_str!("../../locales/en.json");
const PLACEHOLDER_OPEN: char = '{';
const PLACEHOLDER_CLOSE: char = '}';

type Catalog = HashMap<String, String>;

static ES: LazyLock<Catalog> = LazyLock::new(|| parse_catalog(ES_SOURCE));
static EN: LazyLock<Catalog> = LazyLock::new(|| parse_catalog(EN_SOURCE));

thread_local! {
    static ACTIVE: Cell<Locale> = const { Cell::new(Locale::Es) };
}

fn parse_catalog(source: &str) -> Catalog {
    serde_json::from_str(source).unwrap_or_default()
}

fn catalog(locale: Locale) -> &'static Catalog {
    match locale {
        Locale::Es => &ES,
        Locale::En => &EN,
    }
}

pub fn set_locale(locale: Locale) {
    ACTIVE.with(|active| active.set(locale));
}

pub fn locale() -> Locale {
    ACTIVE.with(Cell::get)
}

pub fn text(locale: Locale, key: &str) -> String {
    catalog(locale)
        .get(key)
        .cloned()
        .unwrap_or_else(|| key.to_string())
}

pub fn t(key: &str) -> String {
    text(locale(), key)
}

pub fn t_with(key: &str, params: &[(&str, &str)]) -> String {
    fill(&t(key), params)
}

pub fn fill(template: &str, params: &[(&str, &str)]) -> String {
    params
        .iter()
        .fold(template.to_string(), |acc, (name, value)| {
            acc.replace(
                &format!("{PLACEHOLDER_OPEN}{name}{PLACEHOLDER_CLOSE}"),
                value,
            )
        })
}

#[cfg(test)]
pub fn catalog_keys(locale: Locale) -> Vec<String> {
    let mut keys: Vec<String> = catalog(locale).keys().cloned().collect();
    keys.sort();
    keys
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    #[test]
    fn both_locales_have_the_same_keys_and_every_constant() {
        let es: BTreeSet<String> = catalog_keys(Locale::Es).into_iter().collect();
        let en: BTreeSet<String> = catalog_keys(Locale::En).into_iter().collect();
        assert!(!es.is_empty());
        let only_es: Vec<_> = es.difference(&en).collect();
        let only_en: Vec<_> = en.difference(&es).collect();
        assert!(only_es.is_empty(), "missing in en.json: {only_es:?}");
        assert!(only_en.is_empty(), "missing in es.json: {only_en:?}");
        let constants: BTreeSet<String> = keys::ALL.iter().map(|k| k.to_string()).collect();
        let undefined: Vec<_> = constants.difference(&es).collect();
        let unused: Vec<_> = es.difference(&constants).collect();
        assert!(
            undefined.is_empty(),
            "constants without text: {undefined:?}"
        );
        assert!(unused.is_empty(), "texts without constant: {unused:?}");
        assert_eq!(constants.len(), keys::ALL.len(), "duplicated key constants");
    }

    #[test]
    fn no_text_is_empty() {
        for locale in Locale::ALL {
            for key in keys::ALL {
                assert!(!text(locale, key).trim().is_empty(), "{key} is empty");
            }
        }
    }

    #[test]
    fn active_locale_switches_texts_and_fills_placeholders() {
        set_locale(Locale::Es);
        assert_eq!(locale(), Locale::Es);
        let spanish = t(keys::NAV_INVOICES);
        set_locale(Locale::En);
        assert_eq!(t(keys::NAV_INVOICES), "Invoices");
        assert_ne!(spanish, t(keys::NAV_INVOICES));
        assert_eq!(
            fill("Hi {name}, {name}!", &[("name", "Ana")]),
            "Hi Ana, Ana!"
        );
        assert!(
            t_with(keys::TOAST_INVOICE_CREATED, &[(keys::P_NUMBER, "000007")]).contains("000007")
        );
        set_locale(Locale::Es);
    }

    #[test]
    fn unknown_key_falls_back_to_the_key() {
        assert_eq!(text(Locale::En, "missing.key"), "missing.key");
    }
}
