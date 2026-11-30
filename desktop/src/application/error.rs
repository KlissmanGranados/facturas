use crate::i18n::keys;

#[derive(Debug, Clone, PartialEq)]
pub enum AppError {
    Server {
        status: u16,
        code: String,
        message: String,
    },
    Unauthorized {
        message: String,
    },
    Transport {
        detail: String,
    },
    ReadOnly,
    NoSession,
    /// An export was requested with no invoice selected; nothing is sent.
    NothingSelected,
    /// A received invoice was saved without the supplier's number; nothing
    /// is sent.
    NumberRequired,
    /// A note fixing its amounts in a base currency has the same currency
    /// as the base; nothing is sent.
    BaseCurrencySame,
    UnexpectedResponse {
        status: u16,
    },
    LocalFile {
        detail: String,
    },
}

impl AppError {
    pub fn is_unauthorized(&self) -> bool {
        matches!(self, AppError::Unauthorized { .. })
    }

    /// True when the server answered with this error code.
    pub fn has_code(&self, code: &str) -> bool {
        matches!(self, AppError::Server { code: actual, .. } if actual == code)
    }

    pub fn server_message(&self) -> Option<&str> {
        match self {
            AppError::Server { message, .. } | AppError::Unauthorized { message } => {
                Some(message.as_str())
            }
            _ => None,
        }
    }

    pub fn message_key(&self) -> (&'static str, Option<(&'static str, String)>) {
        match self {
            AppError::Server { .. } => (keys::ERR_SERVER, None),
            AppError::Unauthorized { .. } => (keys::ERR_SESSION_EXPIRED, None),
            AppError::Transport { detail } => {
                (keys::ERR_CONNECTION, Some((keys::P_DETAIL, detail.clone())))
            }
            AppError::ReadOnly => (keys::ERR_READ_ONLY, None),
            AppError::NoSession => (keys::ERR_NO_SESSION, None),
            AppError::NothingSelected => (keys::INVOICES_EXPORT_NONE_SELECTED, None),
            AppError::NumberRequired => (keys::EDITOR_NUMBER_REQUIRED, None),
            AppError::BaseCurrencySame => (keys::EDITOR_BASE_CURRENCY_SAME, None),
            AppError::UnexpectedResponse { status } => (
                keys::ERR_UNEXPECTED_RESPONSE,
                Some((keys::P_STATUS, status.to_string())),
            ),
            AppError::LocalFile { detail } => {
                (keys::ERR_LOCAL_FILE, Some((keys::P_DETAIL, detail.clone())))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_messages_are_kept_as_is() {
        let error = AppError::Server {
            status: 409,
            code: "client.delete_blocked".into(),
            message: "Tiene 2 facturas".into(),
        };
        assert_eq!(error.server_message(), Some("Tiene 2 facturas"));
        assert!(!error.is_unauthorized());
        let expired = AppError::Unauthorized {
            message: "Sesión vencida".into(),
        };
        assert!(expired.is_unauthorized());
        assert_eq!(expired.server_message(), Some("Sesión vencida"));
        assert_eq!(AppError::ReadOnly.server_message(), None);
        assert_eq!(AppError::ReadOnly.message_key().0, keys::ERR_READ_ONLY);
        assert_eq!(AppError::NothingSelected.server_message(), None);
        assert_eq!(
            AppError::NothingSelected.message_key(),
            (keys::INVOICES_EXPORT_NONE_SELECTED, None)
        );
    }

    #[test]
    fn server_error_codes_are_matched_exactly() {
        let gone = AppError::Server {
            status: 410,
            code: "export.expired".into(),
            message: "Expirada".into(),
        };
        assert!(gone.has_code("export.expired"));
        assert!(!gone.has_code("export.not_ready"));
        assert!(
            !AppError::Transport {
                detail: "down".into()
            }
            .has_code("export.expired")
        );
        assert!(
            !AppError::Unauthorized {
                message: "x".into()
            }
            .has_code("export.expired")
        );
    }
}
