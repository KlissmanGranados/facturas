//! Bank-sync providers: which banks can be synced automatically, the fields
//! each one needs from the client and the credentials that get sealed.

use std::fmt;

use serde::{Deserialize, Serialize};

use super::binance::BINANCE_BANK_CODE;
use super::error::{DomainResult, ErrorCode, ErrorParam, Failure};

pub const PROVIDER_BANESCO: &str = "banesco";
pub const PROVIDER_BDV: &str = "bdv";
pub const PROVIDER_MERCANTIL: &str = "mercantil";
pub const PROVIDER_BINANCE: &str = "binance";
pub const MIN_ACCOUNT_SUFFIX_DIGITS: usize = 4;
const MAX_ACCOUNT_SUFFIX_DIGITS: usize = 20;
const MAX_USERNAME_CHARS: usize = 128;
const MAX_SECRET_CHARS: usize = 256;
const MAX_QUESTION_CHARS: usize = 300;
const MAX_SECURITY_ANSWERS: usize = 10;
const SECRET_MASK: &str = "[redacted]";

pub const FIELD_USERNAME: &str = "username";
pub const FIELD_PASSWORD: &str = "password";
pub const FIELD_SECURITY_ANSWERS: &str = "securityAnswers";
pub const FIELD_ACCOUNT_SUFFIX: &str = "accountSuffix";
pub const FIELD_API_KEY: &str = "apiKey";
pub const FIELD_API_SECRET: &str = "apiSecret";
/// What a Binance configuration stores in the (unused) account suffix.
pub const BINANCE_ACCOUNT_SUFFIX: &str = "USDT";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    Text,
    /// Write-only: stored sealed, never returned.
    Secret,
    /// A list of {question text, secret answer} entries.
    QuestionAnswerList,
    /// Digits only.
    Digits,
}

impl FieldKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Secret => "secret",
            Self::QuestionAnswerList => "question_answer_list",
            Self::Digits => "digits",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldDescriptor {
    pub key: &'static str,
    pub kind: FieldKind,
    pub required: bool,
    /// Minimum number of digits (`Digits`) or entries (`QuestionAnswerList`).
    pub min: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Provider {
    pub id: &'static str,
    /// Four-digit SUDEBAN code of the bank it syncs.
    pub bank_code: &'static str,
    pub name: &'static str,
    pub fields: &'static [FieldDescriptor],
}

const BANESCO: Provider = Provider {
    id: PROVIDER_BANESCO,
    bank_code: "0134",
    name: "Banesco",
    fields: &[
        FieldDescriptor {
            key: FIELD_USERNAME,
            kind: FieldKind::Text,
            required: true,
            min: None,
        },
        FieldDescriptor {
            key: FIELD_PASSWORD,
            kind: FieldKind::Secret,
            required: true,
            min: None,
        },
        FieldDescriptor {
            key: FIELD_SECURITY_ANSWERS,
            kind: FieldKind::QuestionAnswerList,
            required: true,
            min: Some(1),
        },
        FieldDescriptor {
            key: FIELD_ACCOUNT_SUFFIX,
            kind: FieldKind::Digits,
            required: true,
            min: Some(MIN_ACCOUNT_SUFFIX_DIGITS),
        },
    ],
};

/// BDVenlínea asks no security questions (none on two logins from a fresh
/// device), so the provider declares no answers.
const BDV: Provider = Provider {
    id: PROVIDER_BDV,
    bank_code: "0102",
    name: "Banco de Venezuela",
    fields: &[
        FieldDescriptor {
            key: FIELD_USERNAME,
            kind: FieldKind::Text,
            required: true,
            min: None,
        },
        FieldDescriptor {
            key: FIELD_PASSWORD,
            kind: FieldKind::Secret,
            required: true,
            min: None,
        },
        FieldDescriptor {
            key: FIELD_ACCOUNT_SUFFIX,
            kind: FieldKind::Digits,
            required: true,
            min: Some(MIN_ACCOUNT_SUFFIX_DIGITS),
        },
    ],
};

/// Mercantil may request security answers when the login comes from an
/// unrecognized device, so the configuration always collects them.
const MERCANTIL: Provider = Provider {
    id: PROVIDER_MERCANTIL,
    bank_code: "0105",
    name: "Mercantil",
    fields: &[
        FieldDescriptor {
            key: FIELD_USERNAME,
            kind: FieldKind::Text,
            required: true,
            min: None,
        },
        FieldDescriptor {
            key: FIELD_PASSWORD,
            kind: FieldKind::Secret,
            required: true,
            min: None,
        },
        FieldDescriptor {
            key: FIELD_SECURITY_ANSWERS,
            kind: FieldKind::QuestionAnswerList,
            required: true,
            min: Some(1),
        },
        FieldDescriptor {
            key: FIELD_ACCOUNT_SUFFIX,
            kind: FieldKind::Digits,
            required: true,
            min: Some(MIN_ACCOUNT_SUFFIX_DIGITS),
        },
    ],
};

/// Binance is read through its API, in-process (no worker): the key and the
/// secret are both write-only. The sealed credentials hold the key as
/// `username` and the secret as `password`.
const BINANCE: Provider = Provider {
    id: PROVIDER_BINANCE,
    bank_code: BINANCE_BANK_CODE,
    name: "Binance",
    fields: &[
        FieldDescriptor {
            key: FIELD_API_KEY,
            kind: FieldKind::Secret,
            required: true,
            min: None,
        },
        FieldDescriptor {
            key: FIELD_API_SECRET,
            kind: FieldKind::Secret,
            required: true,
            min: None,
        },
    ],
};

const CATALOG: &[Provider] = &[BANESCO, BDV, MERCANTIL, BINANCE];

pub fn providers() -> &'static [Provider] {
    CATALOG
}

pub fn provider_by_id(id: &str) -> Option<&'static Provider> {
    CATALOG.iter().find(|provider| provider.id == id)
}

pub fn provider_for_bank_code(bank_code: &str) -> Option<&'static Provider> {
    CATALOG
        .iter()
        .find(|provider| provider.bank_code == bank_code.trim())
}

/// The account suffix to prefill from a masked account number such as
/// `****4508` or `0134-****-4508`: the last four digits of its trailing digit
/// run, `None` when that run is shorter than four digits.
pub fn default_account_suffix(account_mask: &str) -> Option<String> {
    let trailing: Vec<char> = account_mask
        .trim()
        .chars()
        .rev()
        .take_while(char::is_ascii_digit)
        .collect();
    if trailing.len() < MIN_ACCOUNT_SUFFIX_DIGITS {
        return None;
    }
    Some(trailing[..MIN_ACCOUNT_SUFFIX_DIGITS].iter().rev().collect())
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityAnswer {
    pub question: String,
    pub answer: String,
}

impl fmt::Debug for SecurityAnswer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SecurityAnswer")
            .field("question", &self.question)
            .field("answer", &SECRET_MASK)
            .finish()
    }
}

/// A client's bank credentials, in the shape of the job's `credentials`
/// object (contract C3). Serialized to JSON before sealing; `Debug` never
/// prints a secret.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncCredentials {
    pub username: String,
    pub password: String,
    pub security_answers: Vec<SecurityAnswer>,
}

impl fmt::Debug for SyncCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SyncCredentials")
            .field("username", &self.username)
            .field("password", &SECRET_MASK)
            .field("security_answers", &self.security_answers)
            .finish()
    }
}

impl SyncCredentials {
    /// The JSON that gets sealed.
    pub fn to_json(&self) -> DomainResult<Vec<u8>> {
        serde_json::to_vec(self).map_err(Failure::internal)
    }

    pub fn from_json(bytes: &[u8]) -> DomainResult<Self> {
        serde_json::from_slice(bytes).map_err(Failure::internal)
    }
}

/// Credentials and account suffix after validation against a provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidatedSync {
    pub provider: &'static str,
    pub credentials: SyncCredentials,
    pub account_suffix: String,
}

fn required(field: impl fmt::Display) -> Failure {
    Failure::new(ErrorCode::BankSyncFieldRequired).with(ErrorParam::Field, field)
}

fn invalid(field: impl fmt::Display) -> Failure {
    Failure::new(ErrorCode::BankSyncFieldInvalid).with(ErrorParam::Field, field)
}

fn text_field(value: &str, field: &str, max_chars: usize, trim: bool) -> DomainResult<String> {
    let value = if trim { value.trim() } else { value };
    if value.trim().is_empty() {
        return Err(required(field));
    }
    if value.chars().count() > max_chars {
        return Err(invalid(field));
    }
    Ok(value.to_string())
}

impl Provider {
    /// Whether the provider is read through an API key instead of a bank
    /// login.
    pub fn is_binance(&self) -> bool {
        self.id == PROVIDER_BINANCE
    }

    /// Validates a Binance key pair (`username` holds the key, `password`
    /// the secret). The account suffix is not used.
    pub fn validate_api_key(&self, credentials: &SyncCredentials) -> DomainResult<ValidatedSync> {
        let api_key = text_field(&credentials.username, FIELD_API_KEY, MAX_SECRET_CHARS, true)?;
        let api_secret = text_field(
            &credentials.password,
            FIELD_API_SECRET,
            MAX_SECRET_CHARS,
            true,
        )?;
        Ok(ValidatedSync {
            provider: self.id,
            credentials: SyncCredentials {
                username: api_key,
                password: api_secret,
                security_answers: Vec::new(),
            },
            account_suffix: BINANCE_ACCOUNT_SUFFIX.to_string(),
        })
    }

    fn field(&self, key: &str) -> Option<&FieldDescriptor> {
        self.fields.iter().find(|field| field.key == key)
    }

    /// Checks what the client submitted against the provider's descriptors:
    /// every required field present, bounded, with as many security answers
    /// as the provider requires (any answer is refused when it declares
    /// none) and an account suffix of four or more digits.
    pub fn validate(
        &self,
        credentials: &SyncCredentials,
        account_suffix: &str,
    ) -> DomainResult<ValidatedSync> {
        let username = text_field(
            &credentials.username,
            FIELD_USERNAME,
            MAX_USERNAME_CHARS,
            true,
        )?;
        // Passwords are kept exactly as typed.
        let password = text_field(
            &credentials.password,
            FIELD_PASSWORD,
            MAX_SECRET_CHARS,
            false,
        )?;
        let answers = credentials.security_answers.len();
        match self.field(FIELD_SECURITY_ANSWERS) {
            None if answers > 0 => return Err(invalid(FIELD_SECURITY_ANSWERS)),
            None => {}
            Some(field) if field.required && answers < field.min.unwrap_or(1).max(1) => {
                return Err(required(FIELD_SECURITY_ANSWERS));
            }
            Some(_) if answers > MAX_SECURITY_ANSWERS => {
                return Err(invalid(FIELD_SECURITY_ANSWERS));
            }
            Some(_) => {}
        }
        let mut security_answers = Vec::with_capacity(credentials.security_answers.len());
        for (index, entry) in credentials.security_answers.iter().enumerate() {
            let question = text_field(
                &entry.question,
                &format!("{FIELD_SECURITY_ANSWERS}[{index}].question"),
                MAX_QUESTION_CHARS,
                true,
            )?;
            let answer = text_field(
                &entry.answer,
                &format!("{FIELD_SECURITY_ANSWERS}[{index}].answer"),
                MAX_SECRET_CHARS,
                true,
            )?;
            security_answers.push(SecurityAnswer { question, answer });
        }
        let suffix = account_suffix.trim();
        if suffix.is_empty() {
            return Err(required(FIELD_ACCOUNT_SUFFIX));
        }
        if !suffix.chars().all(|c| c.is_ascii_digit())
            || !(MIN_ACCOUNT_SUFFIX_DIGITS..=MAX_ACCOUNT_SUFFIX_DIGITS).contains(&suffix.len())
        {
            return Err(invalid(FIELD_ACCOUNT_SUFFIX));
        }
        Ok(ValidatedSync {
            provider: self.id,
            credentials: SyncCredentials {
                username,
                password,
                security_answers,
            },
            account_suffix: suffix.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn credentials() -> SyncCredentials {
        SyncCredentials {
            username: " user1 ".into(),
            password: " p@ss word ".into(),
            security_answers: vec![SecurityAnswer {
                question: " Color favorito? ".into(),
                answer: " azul ".into(),
            }],
        }
    }

    fn banesco() -> &'static Provider {
        provider_for_bank_code("0134").unwrap()
    }

    fn field_of(failure: &Failure) -> (ErrorCode, String) {
        (
            failure.code,
            failure.param(ErrorParam::Field).unwrap().to_string(),
        )
    }

    fn bdv() -> &'static Provider {
        provider_for_bank_code("0102").unwrap()
    }

    fn mercantil() -> &'static Provider {
        provider_for_bank_code("0105").unwrap()
    }

    fn without_answers() -> SyncCredentials {
        SyncCredentials {
            security_answers: Vec::new(),
            ..credentials()
        }
    }

    #[test]
    fn the_catalog_offers_banesco_bdv_mercantil_and_binance_by_bank_code_or_id() {
        let ids: Vec<&str> = providers().iter().map(|p| p.id).collect();
        assert_eq!(ids, vec!["banesco", "bdv", "mercantil", "binance"]);
        assert_eq!(provider_for_bank_code("9901").unwrap().id, PROVIDER_BINANCE);
        let provider = provider_for_bank_code("0134").unwrap();
        assert_eq!(provider.id, "banesco");
        assert_eq!(provider_by_id("banesco"), Some(provider));
        let provider = provider_for_bank_code(" 0102 ").unwrap();
        assert_eq!(provider.id, PROVIDER_BDV);
        assert_eq!(provider.name, "Banco de Venezuela");
        assert_eq!(provider_by_id("bdv"), Some(provider));
        let provider = provider_for_bank_code("0105").unwrap();
        assert_eq!(provider.id, PROVIDER_MERCANTIL);
        assert_eq!(provider.name, "Mercantil");
        assert_eq!(provider_by_id("mercantil"), Some(provider));
    }

    #[test]
    fn binance_declares_a_write_only_key_and_secret_and_validates_them() {
        let binance = provider_for_bank_code("9901").unwrap();
        assert!(binance.is_binance());
        let fields: Vec<(&str, FieldKind, bool)> = binance
            .fields
            .iter()
            .map(|f| (f.key, f.kind, f.required))
            .collect();
        assert_eq!(
            fields,
            vec![
                ("apiKey", FieldKind::Secret, true),
                ("apiSecret", FieldKind::Secret, true)
            ]
        );
        let pair = SyncCredentials {
            username: " KEY ".into(),
            password: " SECRET ".into(),
            security_answers: Vec::new(),
        };
        let validated = binance.validate_api_key(&pair).unwrap();
        assert_eq!(validated.credentials.username, "KEY");
        assert_eq!(validated.credentials.password, "SECRET");
        assert_eq!(validated.account_suffix, "USDT");
        let blank = SyncCredentials {
            password: "  ".into(),
            ..pair
        };
        assert_eq!(
            field_of(&binance.validate_api_key(&blank).unwrap_err()),
            (ErrorCode::BankSyncFieldRequired, "apiSecret".into())
        );
    }

    #[test]
    fn bdv_declares_no_security_answers() {
        let fields: Vec<(&str, FieldKind, bool, Option<usize>)> = bdv()
            .fields
            .iter()
            .map(|f| (f.key, f.kind, f.required, f.min))
            .collect();
        assert_eq!(
            fields,
            vec![
                ("username", FieldKind::Text, true, None),
                ("password", FieldKind::Secret, true, None),
                ("accountSuffix", FieldKind::Digits, true, Some(4)),
            ]
        );
    }

    #[test]
    fn bdv_validates_without_answers_and_refuses_any() {
        let validated = bdv().validate(&without_answers(), " 8348 ").unwrap();
        assert_eq!(validated.provider, "bdv");
        assert_eq!(validated.account_suffix, "8348");
        assert_eq!(validated.credentials.username, "user1");
        assert_eq!(validated.credentials.password, " p@ss word ");
        assert!(validated.credentials.security_answers.is_empty());
        assert_eq!(
            field_of(&bdv().validate(&credentials(), "8348").unwrap_err()),
            (ErrorCode::BankSyncFieldInvalid, "securityAnswers".into())
        );
        let mut c = without_answers();
        c.password = String::new();
        assert_eq!(
            field_of(&bdv().validate(&c, "8348").unwrap_err()),
            (ErrorCode::BankSyncFieldRequired, "password".into())
        );
        assert_eq!(
            field_of(&bdv().validate(&without_answers(), "834").unwrap_err()),
            (ErrorCode::BankSyncFieldInvalid, "accountSuffix".into())
        );
    }

    #[test]
    fn mercantil_declares_required_security_answers_and_validates_credentials() {
        let fields: Vec<(&str, FieldKind, bool, Option<usize>)> = mercantil()
            .fields
            .iter()
            .map(|field| (field.key, field.kind, field.required, field.min))
            .collect();
        assert_eq!(
            fields,
            vec![
                ("username", FieldKind::Text, true, None),
                ("password", FieldKind::Secret, true, None),
                (
                    "securityAnswers",
                    FieldKind::QuestionAnswerList,
                    true,
                    Some(1)
                ),
                ("accountSuffix", FieldKind::Digits, true, Some(4)),
            ]
        );

        let validated = mercantil().validate(&credentials(), " 4508 ").unwrap();
        assert_eq!(validated.provider, PROVIDER_MERCANTIL);
        assert_eq!(validated.account_suffix, "4508");
        assert_eq!(validated.credentials.username, "user1");
        assert_eq!(validated.credentials.password, " p@ss word ");
        assert_eq!(validated.credentials.security_answers[0].answer, "azul");
        assert_eq!(
            field_of(
                &mercantil()
                    .validate(&without_answers(), "4508")
                    .unwrap_err()
            ),
            (ErrorCode::BankSyncFieldRequired, "securityAnswers".into())
        );
    }

    #[test]
    fn banesco_still_requires_at_least_one_answer() {
        assert_eq!(
            field_of(&banesco().validate(&without_answers(), "4508").unwrap_err()),
            (ErrorCode::BankSyncFieldRequired, "securityAnswers".into())
        );
    }

    #[test]
    fn banesco_declares_its_four_fields() {
        let fields: Vec<(&str, FieldKind, bool, Option<usize>)> = banesco()
            .fields
            .iter()
            .map(|f| (f.key, f.kind, f.required, f.min))
            .collect();
        assert_eq!(
            fields,
            vec![
                ("username", FieldKind::Text, true, None),
                ("password", FieldKind::Secret, true, None),
                (
                    "securityAnswers",
                    FieldKind::QuestionAnswerList,
                    true,
                    Some(1)
                ),
                ("accountSuffix", FieldKind::Digits, true, Some(4)),
            ]
        );
    }

    #[test]
    fn valid_credentials_are_normalized_but_the_password_is_kept_as_typed() {
        let validated = banesco().validate(&credentials(), " 4508 ").unwrap();
        assert_eq!(validated.provider, "banesco");
        assert_eq!(validated.account_suffix, "4508");
        assert_eq!(validated.credentials.username, "user1");
        assert_eq!(validated.credentials.password, " p@ss word ");
        assert_eq!(
            validated.credentials.security_answers[0].question,
            "Color favorito?"
        );
        assert_eq!(validated.credentials.security_answers[0].answer, "azul");
    }

    #[test]
    fn missing_fields_are_reported_by_name() {
        let mut c = credentials();
        c.username = "  ".into();
        assert_eq!(
            field_of(&banesco().validate(&c, "4508").unwrap_err()),
            (ErrorCode::BankSyncFieldRequired, "username".into())
        );
        let mut c = credentials();
        c.password = String::new();
        assert_eq!(
            field_of(&banesco().validate(&c, "4508").unwrap_err()),
            (ErrorCode::BankSyncFieldRequired, "password".into())
        );
        let mut c = credentials();
        c.security_answers.clear();
        assert_eq!(
            field_of(&banesco().validate(&c, "4508").unwrap_err()),
            (ErrorCode::BankSyncFieldRequired, "securityAnswers".into())
        );
        let mut c = credentials();
        c.security_answers[0].answer = " ".into();
        assert_eq!(
            field_of(&banesco().validate(&c, "4508").unwrap_err()),
            (
                ErrorCode::BankSyncFieldRequired,
                "securityAnswers[0].answer".into()
            )
        );
        let mut c = credentials();
        c.security_answers[0].question = String::new();
        assert_eq!(
            field_of(&banesco().validate(&c, "4508").unwrap_err()),
            (
                ErrorCode::BankSyncFieldRequired,
                "securityAnswers[0].question".into()
            )
        );
        assert_eq!(
            field_of(&banesco().validate(&credentials(), "").unwrap_err()),
            (ErrorCode::BankSyncFieldRequired, "accountSuffix".into())
        );
    }

    #[test]
    fn the_account_suffix_needs_four_to_twenty_digits() {
        for bad in ["123", "12a45", "4508 1", &"1".repeat(21)] {
            assert_eq!(
                field_of(&banesco().validate(&credentials(), bad).unwrap_err()),
                (ErrorCode::BankSyncFieldInvalid, "accountSuffix".into()),
                "{bad}"
            );
        }
        for good in ["1234", &"1".repeat(20)] {
            assert!(banesco().validate(&credentials(), good).is_ok(), "{good}");
        }
    }

    #[test]
    fn oversized_values_are_invalid() {
        let mut c = credentials();
        c.username = "u".repeat(129);
        assert_eq!(
            field_of(&banesco().validate(&c, "4508").unwrap_err()),
            (ErrorCode::BankSyncFieldInvalid, "username".into())
        );
        let mut c = credentials();
        c.security_answers = (0..11)
            .map(|n| SecurityAnswer {
                question: format!("q{n}"),
                answer: "a".into(),
            })
            .collect();
        assert_eq!(
            field_of(&banesco().validate(&c, "4508").unwrap_err()),
            (ErrorCode::BankSyncFieldInvalid, "securityAnswers".into())
        );
    }

    #[test]
    fn the_default_suffix_comes_from_the_masks_trailing_digits() {
        assert_eq!(default_account_suffix("****4508").as_deref(), Some("4508"));
        assert_eq!(
            default_account_suffix("0134-****-**-*1234567").as_deref(),
            Some("4567")
        );
        assert_eq!(
            default_account_suffix("  ****-4508 ").as_deref(),
            Some("4508")
        );
        assert_eq!(default_account_suffix("**-45").as_deref(), None);
        assert_eq!(default_account_suffix("4508-****").as_deref(), None);
        assert_eq!(default_account_suffix("").as_deref(), None);
    }

    #[test]
    fn credentials_serialize_as_the_job_object_and_round_trip() {
        let json = credentials().to_json().unwrap();
        let value: serde_json::Value = serde_json::from_slice(&json).unwrap();
        assert_eq!(value["username"], " user1 ");
        assert_eq!(value["securityAnswers"][0]["question"], " Color favorito? ");
        assert_eq!(SyncCredentials::from_json(&json).unwrap(), credentials());
        assert!(SyncCredentials::from_json(b"not json").is_err());
    }

    #[test]
    fn debug_output_never_contains_a_secret() {
        let printed = format!("{:?}", credentials());
        assert!(!printed.contains("p@ss"));
        assert!(!printed.contains("azul"));
        assert!(printed.contains("user1"));
        let validated = banesco().validate(&credentials(), "4508").unwrap();
        let printed = format!("{validated:?}");
        assert!(!printed.contains("p@ss") && !printed.contains("azul"));
    }
}
