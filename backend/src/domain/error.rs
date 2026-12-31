use std::fmt;

use strum::EnumIter;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCategory {
    BadRequest,
    Unauthorized,
    Forbidden,
    NotFound,
    Conflict,
    /// The resource existed but is no longer available.
    Gone,
    Validation,
    PayloadTooLarge,
    TooManyRequests,
    ServiceUnavailable,
    Internal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, EnumIter)]
pub enum ErrorCode {
    RequestMalformedJson,
    RequestInvalidQuery,
    RequestInvalidPath,
    RequestInvalidMultipart,
    RequestBodyTooLarge,
    RequestTimeout,
    AttachmentFileMissing,
    AttachmentTooLarge,
    AuthInvalidCredentials,
    AuthTokenMissing,
    AuthTokenInvalid,
    AuthTokenExpired,
    AuthRefreshInvalid,
    AuthRateLimited,
    AuthAccountDisabled,
    AuthPasswordChangeRequired,
    AccessAdminRequired,
    AccessReadOnly,
    AccessDenied,
    AccessBusinessForbidden,
    SetupTokenInvalid,
    SetupAlreadyDone,
    RouteNotFound,
    UserNotFound,
    UserSelfActionForbidden,
    UserLastAdmin,
    UserAdminRoleFixed,
    UserCurrentPasswordInvalid,
    GrantNotFound,
    ClientNotFound,
    TaxNotFound,
    WithholdingNotFound,
    InvoiceNotFound,
    AttachmentNotFound,
    UserUsernameTaken,
    GrantDuplicated,
    ClientDocumentDuplicated,
    ClientHasInvoices,
    TaxNameDuplicated,
    WithholdingNameDuplicated,
    InvoiceNumberDuplicated,
    SupplierReferenceDuplicated,
    UserUsernameInvalid,
    UserDisplayNameRequired,
    UserPasswordTooShort,
    UserRoleInvalid,
    GrantSelf,
    GrantLevelInvalid,
    SettingsCurrencyRequired,
    SettingsThemeInvalid,
    SettingsLocaleInvalid,
    ClientNameRequired,
    ClientDocumentRequired,
    ClientEmailInvalid,
    ClientBillingEmailInvalid,
    TaxNameRequired,
    TaxRateInvalid,
    WithholdingNameRequired,
    WithholdingRateInvalid,
    WithholdingBaseTaxRequired,
    WithholdingSubtrahendInvalid,
    WithholdingFactorInvalid,
    WithholdingSubtrahendCurrencyRequired,
    InvoiceNumberRequired,
    SupplierReferenceRequired,
    InvoiceDateInvalid,
    InvoiceClientInvalid,
    InvoiceCurrencyRequired,
    InvoiceRateCurrencyRequired,
    InvoiceExchangeRateInvalid,
    InvoiceTaxInvalid,
    InvoiceWithholdingInvalid,
    InvoiceTaxKeyInvalid,
    InvoiceWithholdingBaseTaxInvalid,
    InvoiceSubtrahendCurrencyUnavailable,
    InvoiceItemsRequired,
    InvoiceQuantityInvalid,
    InvoiceUnitPriceInvalid,
    InvoiceBaseCurrencySame,
    InvoiceBasePriceRequired,
    InvoiceFilterDateFromInvalid,
    InvoiceFilterDateToInvalid,
    InvoiceFilterDateRangeInvalid,
    InvoiceStatusInvalid,
    InvoiceExportEmpty,
    InvoiceExportTooMany,
    ExportNotFound,
    ExportNotReady,
    ExportFailed,
    ExportExpired,
    ExportTimestampInvalid,
    ExportArchiveTooLarge,
    ExportInvoicesMissing,
    ExportAttemptsExhausted,
    BackupNotFound,
    BackupAlreadyRunning,
    BackupInProgress,
    BackupFrequencyInvalid,
    BackupWeekdayInvalid,
    BackupDayOfMonthInvalid,
    BackupTimeInvalid,
    BackupTimezoneInvalid,
    BackupRetentionInvalid,
    ExchangeRateCurrencyInvalid,
    ExchangeRateSameCurrency,
    TaxUnitNotFound,
    TaxUnitDateDuplicated,
    TaxUnitValueInvalid,
    TaxUnitGazetteTooLong,
    TaxUnitDateInvalid,
    TaxUnitUnavailable,
    BankAccountNotFound,
    StatementNotFound,
    BankMovementNotFound,
    BankAccountInUse,
    StatementAlreadyImported,
    ReconciliationInvoiceAnnulled,
    ReconciliationDirectionMismatch,
    ReconciliationMovementAlreadyLinked,
    ReconciliationAmountMismatch,
    ReconciliationCurrencyMismatch,
    ReconciliationInvoiceHasLinks,
    ReconciliationLinkNotFound,
    PocketNotFound,
    PocketMovementNotFound,
    PocketInUse,
    PocketCurrencyLocked,
    PocketInsufficientFunds,
    PocketBankAmountMismatch,
    PocketBankCurrencyMismatch,
    PocketNameInvalid,
    PocketDescriptionTooLong,
    PocketCurrencyInvalid,
    PocketMovementKindInvalid,
    PocketMovementDateInvalid,
    PocketMovementAmountInvalid,
    PocketMovementFeeInvalid,
    BankAccountCodeInvalid,
    BankAccountAliasRequired,
    BankAccountCurrencyInvalid,
    BankAccountMaskInvalid,
    BankMovementStatusInvalid,
    BankMovementDirectionInvalid,
    BankMovementAmountInvalid,
    BankMovementDateInvalid,
    StatementUnsupportedFormat,
    StatementUnreadable,
    StatementParseFailed,
    StatementValidationFailed,
    StatementTotalsMismatch,
    EmailTaken,
    MfaAlreadyEnabled,
    MfaNotEnabled,
    MfaSetupRequired,
    MfaEmailUnverified,
    MfaEmailLocked,
    MfaEmailUnavailable,
    MfaUnavailable,
    EmailSendFailed,
    EmailInvalid,
    RecipientInvalid,
    TooManyRecipients,
    SmtpHostRequired,
    SmtpPortInvalid,
    SmtpTlsInvalid,
    SmtpCredentialsRequireTls,
    SmtpFromInvalid,
    SmtpNotConfigured,
    SmtpSecretKeyMissing,
    SmtpTestFailed,
    SmtpHostNotAllowed,
    SmtpPasswordRequired,
    SmtpTestContentTooLong,
    SmtpMicrosoftUnavailable,
    SmtpMicrosoftFixed,
    SmtpMicrosoftReconnectRequired,
    SmtpMicrosoftFailed,
    SmtpMicrosoftSessionNotFound,
    MailSenderNameRequired,
    MailSenderNotFound,
    MailSenderInUse,
    MailTemplateNameRequired,
    MailTemplateSubjectRequired,
    MailTemplateUnknownVariable,
    MailTemplateNotFound,
    MailTemplateInUse,
    InvoiceBillingEmailMissing,
    InvoiceEmailNotIssued,
    InvoiceEmailVoided,
    InvoiceAlreadyEmailed,
    InvoiceEmailInProgress,
    InvoiceEmailUnconfirmed,
    InvoiceEmailAttachmentsTooLarge,
    InvoiceEmailNothingToSend,
    RecurringNotFound,
    RecurringNameRequired,
    RecurringFrequencyInvalid,
    RecurringWeekdayInvalid,
    RecurringDayOfMonthInvalid,
    RecurringTimeInvalid,
    RecurringTimezoneInvalid,
    RecurringStartDateInvalid,
    RecurringEndDateInvalid,
    RecurringBillingEmailMissing,
    RecurringRateUnavailable,
    RecurringBaseCurrencySame,
    RecurringAmountsInInvalid,
    EmailCodeInvalid,
    MfaCodeInvalid,
    MfaPasswordInvalid,
    MfaTokenInvalid,
    PasskeyPasswordInvalid,
    PasskeyNameInvalid,
    PasskeyChallengeInvalid,
    PasskeyRegistrationFailed,
    PasskeyAlreadyRegistered,
    PasskeyNotFound,
    PasskeyUnknownCredential,
    PasskeyAuthenticationFailed,
    BankSyncAlreadyRunning,
    BankSyncProviderUnsupported,
    BankSyncConfigNotFound,
    BankSyncRunNotFound,
    BankSyncCycleNotFound,
    BankSyncUnavailable,
    BankSyncFieldRequired,
    BankSyncFieldInvalid,
    BankSyncSecretKeyMissing,
    BankSyncSettingsInvalid,
    BankSyncRetryScheduled,
    BankSyncRetriesExhausted,
    BankSyncLoginRejected,
    BankSyncSecurityQuestionUnknown,
    BankSyncAccountNotFound,
    BankSyncBankUnavailable,
    BankSyncExportFailed,
    BankSyncTimeout,
    BankSyncSessionBusy,
    BankSyncCapacityExceeded,
    BankSyncParseFailed,
    BankSyncInvalidInput,
    BankSyncUnknownBank,
    BankSyncWorkerUnresponsive,
    BankSyncImportInvalid,
    BankSyncBinanceKeyNotReadOnly,
    BankSyncBinanceKeyInvalid,
    BankSyncBinanceRunKeyRejected,
    BankSyncBinanceUnavailable,
    InternalUnexpected,
}

impl ErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::RequestMalformedJson => "request.malformed_json",
            Self::RequestInvalidQuery => "request.invalid_query",
            Self::RequestInvalidPath => "request.invalid_path",
            Self::RequestInvalidMultipart => "request.invalid_multipart",
            Self::RequestBodyTooLarge => "request.body_too_large",
            Self::RequestTimeout => "request.timeout",
            Self::AttachmentFileMissing => "attachment.file_missing",
            Self::AttachmentTooLarge => "attachment.too_large",
            Self::AuthInvalidCredentials => "auth.invalid_credentials",
            Self::AuthTokenMissing => "auth.token_missing",
            Self::AuthTokenInvalid => "auth.token_invalid",
            Self::AuthTokenExpired => "auth.token_expired",
            Self::AuthRefreshInvalid => "auth.refresh_invalid",
            Self::AuthRateLimited => "auth.rate_limited",
            Self::AuthAccountDisabled => "auth.account_disabled",
            Self::AuthPasswordChangeRequired => "auth.password_change_required",
            Self::AccessAdminRequired => "access.admin_required",
            Self::AccessReadOnly => "access.read_only",
            Self::AccessDenied => "access.denied",
            Self::AccessBusinessForbidden => "access.business_forbidden",
            Self::SetupTokenInvalid => "setup.token_invalid",
            Self::SetupAlreadyDone => "setup.already_done",
            Self::RouteNotFound => "route.not_found",
            Self::UserNotFound => "user.not_found",
            Self::UserSelfActionForbidden => "users.self_action_forbidden",
            Self::UserLastAdmin => "users.last_admin",
            Self::UserAdminRoleFixed => "users.admin_role_fixed",
            Self::UserCurrentPasswordInvalid => "users.current_password_invalid",
            Self::GrantNotFound => "grant.not_found",
            Self::ClientNotFound => "client.not_found",
            Self::TaxNotFound => "tax.not_found",
            Self::WithholdingNotFound => "withholding.not_found",
            Self::InvoiceNotFound => "invoice.not_found",
            Self::AttachmentNotFound => "attachment.not_found",
            Self::UserUsernameTaken => "user.username_taken",
            Self::GrantDuplicated => "grant.duplicated",
            Self::ClientDocumentDuplicated => "client.document_duplicated",
            Self::ClientHasInvoices => "client.has_invoices",
            Self::TaxNameDuplicated => "tax.name_duplicated",
            Self::WithholdingNameDuplicated => "withholding.name_duplicated",
            Self::InvoiceNumberDuplicated => "invoice.number_duplicated",
            Self::SupplierReferenceDuplicated => "invoice.supplier_reference_duplicated",
            Self::UserUsernameInvalid => "user.username_invalid",
            Self::UserDisplayNameRequired => "user.display_name_required",
            Self::UserPasswordTooShort => "user.password_too_short",
            Self::UserRoleInvalid => "user.role_invalid",
            Self::GrantSelf => "grant.self",
            Self::GrantLevelInvalid => "grant.level_invalid",
            Self::SettingsCurrencyRequired => "settings.currency_required",
            Self::SettingsThemeInvalid => "settings.theme_invalid",
            Self::SettingsLocaleInvalid => "settings.locale_invalid",
            Self::ClientNameRequired => "client.name_required",
            Self::ClientDocumentRequired => "client.document_required",
            Self::ClientEmailInvalid => "client.email_invalid",
            Self::ClientBillingEmailInvalid => "client.billing_email_invalid",
            Self::TaxNameRequired => "tax.name_required",
            Self::TaxRateInvalid => "tax.rate_invalid",
            Self::WithholdingNameRequired => "withholding.name_required",
            Self::WithholdingRateInvalid => "withholding.rate_invalid",
            Self::WithholdingBaseTaxRequired => "withholding.base_tax_required",
            Self::WithholdingSubtrahendInvalid => "withholding.subtrahend_invalid",
            Self::WithholdingFactorInvalid => "withholding.factor_invalid",
            Self::WithholdingSubtrahendCurrencyRequired => {
                "withholding.subtrahend_currency_required"
            }
            Self::InvoiceNumberRequired => "invoice.number_required",
            Self::SupplierReferenceRequired => "invoice.supplier_reference_required",
            Self::InvoiceDateInvalid => "invoice.date_invalid",
            Self::InvoiceClientInvalid => "invoice.client_invalid",
            Self::InvoiceCurrencyRequired => "invoice.currency_required",
            Self::InvoiceRateCurrencyRequired => "invoice.rate_currency_required",
            Self::InvoiceExchangeRateInvalid => "invoice.exchange_rate_invalid",
            Self::InvoiceTaxInvalid => "invoice.tax_invalid",
            Self::InvoiceWithholdingInvalid => "invoice.withholding_invalid",
            Self::InvoiceTaxKeyInvalid => "invoice.tax_key_invalid",
            Self::InvoiceWithholdingBaseTaxInvalid => "invoice.withholding_base_tax_invalid",
            Self::InvoiceSubtrahendCurrencyUnavailable => "invoice.subtrahend_currency_unavailable",
            Self::InvoiceItemsRequired => "invoice.items_required",
            Self::InvoiceQuantityInvalid => "invoice.quantity_invalid",
            Self::InvoiceUnitPriceInvalid => "invoice.unit_price_invalid",
            Self::InvoiceBaseCurrencySame => "invoice.base_currency_same",
            Self::InvoiceBasePriceRequired => "invoice.base_price_required",
            Self::InvoiceFilterDateFromInvalid => "invoice.filter_date_from_invalid",
            Self::InvoiceFilterDateToInvalid => "invoice.filter_date_to_invalid",
            Self::InvoiceFilterDateRangeInvalid => "invoice.filter_date_range_invalid",
            Self::InvoiceStatusInvalid => "invoice.status_invalid",
            Self::InvoiceExportEmpty => "invoice.export_empty",
            Self::InvoiceExportTooMany => "invoice.export_too_many",
            Self::ExportNotFound => "export.not_found",
            Self::ExportNotReady => "export.not_ready",
            Self::ExportFailed => "export.failed",
            Self::ExportExpired => "export.expired",
            Self::ExportTimestampInvalid => "export.timestamp_invalid",
            Self::ExportArchiveTooLarge => "export.archive_too_large",
            Self::ExportInvoicesMissing => "export.invoices_missing",
            Self::ExportAttemptsExhausted => "export.attempts_exhausted",
            Self::BackupNotFound => "backup.not_found",
            Self::BackupAlreadyRunning => "backup.already_running",
            Self::BackupInProgress => "backup.in_progress",
            Self::BackupFrequencyInvalid => "backup.frequency_invalid",
            Self::BackupWeekdayInvalid => "backup.weekday_invalid",
            Self::BackupDayOfMonthInvalid => "backup.day_of_month_invalid",
            Self::BackupTimeInvalid => "backup.time_invalid",
            Self::BackupTimezoneInvalid => "backup.timezone_invalid",
            Self::BackupRetentionInvalid => "backup.retention_invalid",
            Self::BankSyncAlreadyRunning => "bank_sync.already_running",
            Self::BankSyncProviderUnsupported => "bank_sync.provider_unsupported",
            Self::BankSyncConfigNotFound => "bank_sync.config_not_found",
            Self::BankSyncRunNotFound => "bank_sync.run_not_found",
            Self::BankSyncCycleNotFound => "bank_sync.cycle_not_found",
            Self::BankSyncUnavailable => "bank_sync.unavailable",
            Self::BankSyncFieldRequired => "bank_sync.field_required",
            Self::BankSyncFieldInvalid => "bank_sync.field_invalid",
            Self::BankSyncSecretKeyMissing => "bank_sync.secret_key_missing",
            Self::BankSyncSettingsInvalid => "bank_sync.settings_invalid",
            Self::BankSyncRetryScheduled => "bank_sync.retry_scheduled",
            Self::BankSyncRetriesExhausted => "bank_sync.retries_exhausted",
            Self::BankSyncLoginRejected => "bank_sync.run.login_rejected",
            Self::BankSyncSecurityQuestionUnknown => "bank_sync.run.security_question_unknown",
            Self::BankSyncAccountNotFound => "bank_sync.run.account_not_found",
            Self::BankSyncBankUnavailable => "bank_sync.run.bank_unavailable",
            Self::BankSyncExportFailed => "bank_sync.run.export_failed",
            Self::BankSyncTimeout => "bank_sync.run.timeout",
            Self::BankSyncSessionBusy => "bank_sync.run.session_busy",
            Self::BankSyncCapacityExceeded => "bank_sync.run.capacity_exceeded",
            Self::BankSyncParseFailed => "bank_sync.run.parse_failed",
            Self::BankSyncInvalidInput => "bank_sync.run.invalid_input",
            Self::BankSyncUnknownBank => "bank_sync.run.unknown_bank",
            Self::BankSyncWorkerUnresponsive => "bank_sync.run.worker_unresponsive",
            Self::BankSyncImportInvalid => "bank_sync.run.import_invalid",
            Self::BankSyncBinanceKeyNotReadOnly => "bank_sync.binance_key_not_read_only",
            Self::BankSyncBinanceKeyInvalid => "bank_sync.binance_key_invalid",
            Self::BankSyncBinanceRunKeyRejected => "bank_sync.run.binance_key_rejected",
            Self::BankSyncBinanceUnavailable => "bank_sync.binance_unavailable",
            Self::ExchangeRateCurrencyInvalid => "exchange_rate.currency_invalid",
            Self::ExchangeRateSameCurrency => "exchange_rate.same_currency",
            Self::TaxUnitNotFound => "tax_unit.not_found",
            Self::TaxUnitDateDuplicated => "tax_unit.date_duplicated",
            Self::TaxUnitValueInvalid => "tax_unit.value_invalid",
            Self::TaxUnitGazetteTooLong => "tax_unit.gazette_too_long",
            Self::TaxUnitDateInvalid => "tax_unit.date_invalid",
            Self::TaxUnitUnavailable => "tax_unit.unavailable",
            Self::BankAccountNotFound => "bank_account.not_found",
            Self::StatementNotFound => "statement.not_found",
            Self::BankMovementNotFound => "bank_movement.not_found",
            Self::BankAccountInUse => "bank_account.in_use",
            Self::StatementAlreadyImported => "statement.already_imported",
            Self::ReconciliationInvoiceAnnulled => "reconciliation.invoice_annulled",
            Self::ReconciliationDirectionMismatch => "reconciliation.direction_mismatch",
            Self::ReconciliationMovementAlreadyLinked => "reconciliation.movement_already_linked",
            Self::ReconciliationAmountMismatch => "reconciliation.amount_mismatch",
            Self::ReconciliationCurrencyMismatch => "reconciliation.currency_mismatch",
            Self::ReconciliationInvoiceHasLinks => "reconciliation.invoice_has_links",
            Self::ReconciliationLinkNotFound => "reconciliation.link_not_found",
            Self::PocketNotFound => "pocket.not_found",
            Self::PocketMovementNotFound => "pocket.movement_not_found",
            Self::PocketInUse => "pocket.in_use",
            Self::PocketCurrencyLocked => "pocket.currency_locked",
            Self::PocketInsufficientFunds => "pocket.insufficient_funds",
            Self::PocketBankAmountMismatch => "pocket.bank_amount_mismatch",
            Self::PocketBankCurrencyMismatch => "pocket.bank_currency_mismatch",
            Self::PocketNameInvalid => "pocket.name_invalid",
            Self::PocketDescriptionTooLong => "pocket.description_too_long",
            Self::PocketCurrencyInvalid => "pocket.currency_invalid",
            Self::PocketMovementKindInvalid => "pocket.movement_kind_invalid",
            Self::PocketMovementDateInvalid => "pocket.movement_date_invalid",
            Self::PocketMovementAmountInvalid => "pocket.movement_amount_invalid",
            Self::PocketMovementFeeInvalid => "pocket.movement_fee_invalid",
            Self::BankAccountCodeInvalid => "bank_account.code_invalid",
            Self::BankAccountAliasRequired => "bank_account.alias_required",
            Self::BankAccountCurrencyInvalid => "bank_account.currency_invalid",
            Self::BankAccountMaskInvalid => "bank_account.mask_invalid",
            Self::BankMovementStatusInvalid => "bank_movement.status_invalid",
            Self::BankMovementDirectionInvalid => "bank_movement.direction_invalid",
            Self::BankMovementAmountInvalid => "bank_movement.amount_invalid",
            Self::BankMovementDateInvalid => "bank_movement.date_invalid",
            Self::StatementUnsupportedFormat => "statement.unsupported_format",
            Self::StatementUnreadable => "statement.unreadable",
            Self::StatementParseFailed => "statement.parse_failed",
            Self::StatementValidationFailed => "statement.validation_failed",
            Self::StatementTotalsMismatch => "statement.totals_mismatch",
            Self::EmailTaken => "email.taken",
            Self::MfaAlreadyEnabled => "mfa.already_enabled",
            Self::MfaNotEnabled => "mfa.not_enabled",
            Self::MfaSetupRequired => "mfa.setup_required",
            Self::MfaEmailUnverified => "mfa.email_unverified",
            Self::MfaEmailLocked => "mfa.email_locked",
            Self::MfaEmailUnavailable => "mfa.email_unavailable",
            Self::MfaUnavailable => "mfa.unavailable",
            Self::EmailSendFailed => "email.send_failed",
            Self::EmailInvalid => "email.invalid",
            Self::RecipientInvalid => "email.recipient_invalid",
            Self::TooManyRecipients => "email.too_many_recipients",
            Self::SmtpHostRequired => "smtp.host_required",
            Self::SmtpPortInvalid => "smtp.port_invalid",
            Self::SmtpTlsInvalid => "smtp.tls_invalid",
            Self::SmtpCredentialsRequireTls => "smtp.credentials_require_tls",
            Self::SmtpFromInvalid => "smtp.from_invalid",
            Self::SmtpNotConfigured => "smtp.not_configured",
            Self::SmtpSecretKeyMissing => "smtp.secret_key_missing",
            Self::SmtpTestFailed => "smtp.test_failed",
            Self::SmtpHostNotAllowed => "smtp.host_not_allowed",
            Self::SmtpPasswordRequired => "smtp.password_required",
            Self::SmtpTestContentTooLong => "smtp.test_content_too_long",
            Self::SmtpMicrosoftUnavailable => "smtp.microsoft_unavailable",
            Self::SmtpMicrosoftFixed => "smtp.microsoft_fixed",
            Self::SmtpMicrosoftReconnectRequired => "smtp.microsoft_reconnect_required",
            Self::SmtpMicrosoftFailed => "smtp.microsoft_failed",
            Self::SmtpMicrosoftSessionNotFound => "smtp.microsoft_session_not_found",
            Self::MailSenderNameRequired => "mail_sender.name_required",
            Self::MailSenderNotFound => "mail_sender.not_found",
            Self::MailSenderInUse => "mail_sender.in_use",
            Self::MailTemplateNameRequired => "mail_template.name_required",
            Self::MailTemplateSubjectRequired => "mail_template.subject_required",
            Self::MailTemplateUnknownVariable => "mail_template.unknown_variable",
            Self::MailTemplateNotFound => "mail_template.not_found",
            Self::MailTemplateInUse => "mail_template.in_use",
            Self::InvoiceBillingEmailMissing => "invoice.billing_email_missing",
            Self::InvoiceEmailNotIssued => "invoice.email_not_issued",
            Self::InvoiceEmailVoided => "invoice.email_voided",
            Self::InvoiceAlreadyEmailed => "invoice.already_emailed",
            Self::InvoiceEmailInProgress => "invoice.email_in_progress",
            Self::InvoiceEmailUnconfirmed => "invoice.email_unconfirmed",
            Self::InvoiceEmailAttachmentsTooLarge => "invoice.email_attachments_too_large",
            Self::InvoiceEmailNothingToSend => "invoice.email_nothing_to_send",
            Self::RecurringNotFound => "recurring.not_found",
            Self::RecurringNameRequired => "recurring.name_required",
            Self::RecurringFrequencyInvalid => "recurring.frequency_invalid",
            Self::RecurringWeekdayInvalid => "recurring.weekday_invalid",
            Self::RecurringDayOfMonthInvalid => "recurring.day_of_month_invalid",
            Self::RecurringTimeInvalid => "recurring.time_invalid",
            Self::RecurringTimezoneInvalid => "recurring.timezone_invalid",
            Self::RecurringStartDateInvalid => "recurring.start_date_invalid",
            Self::RecurringEndDateInvalid => "recurring.end_date_invalid",
            Self::RecurringBillingEmailMissing => "recurring.billing_email_missing",
            Self::RecurringRateUnavailable => "recurring.rate_unavailable",
            Self::RecurringBaseCurrencySame => "recurring.base_currency_same",
            Self::RecurringAmountsInInvalid => "recurring.amounts_in_invalid",
            Self::EmailCodeInvalid => "email.code_invalid",
            Self::MfaCodeInvalid => "mfa.code_invalid",
            Self::MfaPasswordInvalid => "mfa.password_invalid",
            Self::MfaTokenInvalid => "mfa.token_invalid",
            Self::PasskeyPasswordInvalid => "passkey.password_invalid",
            Self::PasskeyNameInvalid => "passkey.name_invalid",
            Self::PasskeyChallengeInvalid => "passkey.challenge_invalid",
            Self::PasskeyRegistrationFailed => "passkey.registration_failed",
            Self::PasskeyAlreadyRegistered => "passkey.already_registered",
            Self::PasskeyNotFound => "passkey.not_found",
            Self::PasskeyUnknownCredential => "passkey.unknown_credential",
            Self::PasskeyAuthenticationFailed => "passkey.authentication_failed",
            Self::InternalUnexpected => "internal.unexpected",
        }
    }

    pub fn category(self) -> ErrorCategory {
        match self {
            Self::RequestMalformedJson
            | Self::RequestInvalidQuery
            | Self::RequestInvalidPath
            | Self::RequestInvalidMultipart
            | Self::AttachmentFileMissing => ErrorCategory::BadRequest,
            Self::RequestBodyTooLarge | Self::AttachmentTooLarge => ErrorCategory::PayloadTooLarge,
            Self::AuthInvalidCredentials
            | Self::AuthTokenMissing
            | Self::AuthTokenInvalid
            | Self::AuthTokenExpired
            | Self::AuthRefreshInvalid
            | Self::MfaTokenInvalid
            | Self::PasskeyUnknownCredential
            | Self::PasskeyAuthenticationFailed => ErrorCategory::Unauthorized,
            Self::AuthRateLimited => ErrorCategory::TooManyRequests,
            Self::AccessAdminRequired
            | Self::AccessReadOnly
            | Self::AccessDenied
            | Self::AccessBusinessForbidden
            | Self::AuthAccountDisabled
            | Self::AuthPasswordChangeRequired
            | Self::UserSelfActionForbidden
            | Self::SetupTokenInvalid => ErrorCategory::Forbidden,
            Self::RouteNotFound
            | Self::UserNotFound
            | Self::GrantNotFound
            | Self::ClientNotFound
            | Self::TaxNotFound
            | Self::WithholdingNotFound
            | Self::InvoiceNotFound
            | Self::AttachmentNotFound
            | Self::ExportNotFound
            | Self::BackupNotFound
            | Self::TaxUnitNotFound
            | Self::BankSyncConfigNotFound
            | Self::BankSyncRunNotFound
            | Self::BankSyncCycleNotFound
            | Self::RecurringNotFound
            | Self::BankAccountNotFound
            | Self::StatementNotFound
            | Self::BankMovementNotFound
            | Self::PocketMovementNotFound
            | Self::PocketNotFound
            | Self::ReconciliationLinkNotFound
            | Self::SmtpMicrosoftSessionNotFound
            | Self::MailSenderNotFound
            | Self::PasskeyNotFound
            | Self::MailTemplateNotFound => ErrorCategory::NotFound,
            Self::UserUsernameTaken
            | Self::GrantDuplicated
            | Self::ClientDocumentDuplicated
            | Self::ClientHasInvoices
            | Self::TaxNameDuplicated
            | Self::WithholdingNameDuplicated
            | Self::InvoiceNumberDuplicated
            | Self::SupplierReferenceDuplicated
            | Self::InvoiceAlreadyEmailed
            | Self::InvoiceEmailInProgress
            | Self::InvoiceEmailUnconfirmed
            | Self::ExportNotReady
            | Self::ExportFailed
            | Self::BackupAlreadyRunning
            | Self::BackupInProgress
            | Self::TaxUnitDateDuplicated
            | Self::BankSyncAlreadyRunning
            | Self::EmailTaken
            | Self::MfaAlreadyEnabled
            | Self::MfaNotEnabled
            | Self::MfaSetupRequired
            | Self::PasskeyAlreadyRegistered
            | Self::SetupAlreadyDone
            | Self::UserLastAdmin
            | Self::BankAccountInUse
            | Self::PocketCurrencyLocked
            | Self::PocketInUse
            | Self::StatementAlreadyImported
            | Self::ReconciliationInvoiceAnnulled
            | Self::ReconciliationMovementAlreadyLinked
            | Self::ReconciliationInvoiceHasLinks
            | Self::MailSenderInUse
            | Self::MailTemplateInUse => ErrorCategory::Conflict,
            Self::RequestTimeout
            | Self::MfaEmailUnavailable
            | Self::MfaUnavailable
            | Self::EmailSendFailed
            | Self::SmtpNotConfigured
            | Self::SmtpSecretKeyMissing
            | Self::BankSyncSecretKeyMissing
            | Self::BankSyncUnavailable
            | Self::BankSyncBinanceUnavailable
            | Self::BankSyncBankUnavailable
            | Self::BankSyncExportFailed
            | Self::BankSyncTimeout
            | Self::BankSyncSessionBusy
            | Self::BankSyncCapacityExceeded
            | Self::BankSyncWorkerUnresponsive
            | Self::SmtpTestFailed
            | Self::SmtpMicrosoftUnavailable
            | Self::SmtpMicrosoftFailed => ErrorCategory::ServiceUnavailable,
            Self::ExportExpired => ErrorCategory::Gone,
            Self::InternalUnexpected
            | Self::ExportArchiveTooLarge
            | Self::ExportInvoicesMissing
            | Self::BankSyncRetryScheduled
            | Self::BankSyncRetriesExhausted
            | Self::BankSyncInvalidInput
            | Self::BankSyncUnknownBank
            | Self::ExportAttemptsExhausted => ErrorCategory::Internal,
            Self::UserUsernameInvalid
            | Self::UserDisplayNameRequired
            | Self::UserPasswordTooShort
            | Self::UserRoleInvalid
            | Self::UserAdminRoleFixed
            | Self::UserCurrentPasswordInvalid
            | Self::GrantSelf
            | Self::GrantLevelInvalid
            | Self::SettingsCurrencyRequired
            | Self::SettingsThemeInvalid
            | Self::SettingsLocaleInvalid
            | Self::ClientNameRequired
            | Self::ClientDocumentRequired
            | Self::ClientEmailInvalid
            | Self::ClientBillingEmailInvalid
            | Self::TaxNameRequired
            | Self::TaxRateInvalid
            | Self::WithholdingNameRequired
            | Self::WithholdingRateInvalid
            | Self::WithholdingBaseTaxRequired
            | Self::WithholdingSubtrahendInvalid
            | Self::WithholdingFactorInvalid
            | Self::WithholdingSubtrahendCurrencyRequired
            | Self::InvoiceNumberRequired
            | Self::SupplierReferenceRequired
            | Self::InvoiceDateInvalid
            | Self::InvoiceClientInvalid
            | Self::InvoiceCurrencyRequired
            | Self::InvoiceRateCurrencyRequired
            | Self::InvoiceExchangeRateInvalid
            | Self::InvoiceTaxInvalid
            | Self::InvoiceWithholdingInvalid
            | Self::InvoiceTaxKeyInvalid
            | Self::InvoiceWithholdingBaseTaxInvalid
            | Self::InvoiceSubtrahendCurrencyUnavailable
            | Self::InvoiceItemsRequired
            | Self::InvoiceQuantityInvalid
            | Self::InvoiceUnitPriceInvalid
            | Self::InvoiceBaseCurrencySame
            | Self::InvoiceBasePriceRequired
            | Self::InvoiceFilterDateFromInvalid
            | Self::InvoiceFilterDateToInvalid
            | Self::InvoiceFilterDateRangeInvalid
            | Self::InvoiceStatusInvalid
            | Self::InvoiceExportEmpty
            | Self::InvoiceExportTooMany
            | Self::ExportTimestampInvalid
            | Self::BackupFrequencyInvalid
            | Self::BackupWeekdayInvalid
            | Self::BackupDayOfMonthInvalid
            | Self::BackupTimeInvalid
            | Self::BackupTimezoneInvalid
            | Self::BackupRetentionInvalid
            | Self::BankSyncProviderUnsupported
            | Self::BankSyncFieldRequired
            | Self::BankSyncFieldInvalid
            | Self::BankSyncSettingsInvalid
            | Self::BankSyncLoginRejected
            | Self::BankSyncSecurityQuestionUnknown
            | Self::BankSyncAccountNotFound
            | Self::BankSyncParseFailed
            | Self::BankSyncImportInvalid
            | Self::BankSyncBinanceKeyNotReadOnly
            | Self::BankSyncBinanceKeyInvalid
            | Self::BankSyncBinanceRunKeyRejected
            | Self::ExchangeRateCurrencyInvalid
            | Self::ExchangeRateSameCurrency
            | Self::TaxUnitValueInvalid
            | Self::TaxUnitGazetteTooLong
            | Self::TaxUnitDateInvalid
            | Self::TaxUnitUnavailable
            | Self::ReconciliationDirectionMismatch
            | Self::ReconciliationAmountMismatch
            | Self::PocketBankCurrencyMismatch
            | Self::PocketBankAmountMismatch
            | Self::PocketInsufficientFunds
            | Self::ReconciliationCurrencyMismatch
            | Self::MfaEmailUnverified
            | Self::MfaEmailLocked
            | Self::EmailInvalid
            | Self::RecipientInvalid
            | Self::TooManyRecipients
            | Self::MailSenderNameRequired
            | Self::MailTemplateNameRequired
            | Self::MailTemplateSubjectRequired
            | Self::MailTemplateUnknownVariable
            | Self::SmtpHostRequired
            | Self::SmtpPortInvalid
            | Self::SmtpTlsInvalid
            | Self::SmtpCredentialsRequireTls
            | Self::SmtpFromInvalid
            | Self::SmtpHostNotAllowed
            | Self::SmtpPasswordRequired
            | Self::SmtpTestContentTooLong
            | Self::SmtpMicrosoftFixed
            | Self::SmtpMicrosoftReconnectRequired
            | Self::InvoiceBillingEmailMissing
            | Self::InvoiceEmailAttachmentsTooLarge
            | Self::InvoiceEmailNothingToSend
            | Self::RecurringNameRequired
            | Self::RecurringFrequencyInvalid
            | Self::RecurringWeekdayInvalid
            | Self::RecurringDayOfMonthInvalid
            | Self::RecurringTimeInvalid
            | Self::RecurringTimezoneInvalid
            | Self::RecurringStartDateInvalid
            | Self::RecurringEndDateInvalid
            | Self::RecurringBillingEmailMissing
            | Self::RecurringRateUnavailable
            | Self::RecurringBaseCurrencySame
            | Self::RecurringAmountsInInvalid
            | Self::InvoiceEmailNotIssued
            | Self::InvoiceEmailVoided
            | Self::EmailCodeInvalid
            | Self::MfaCodeInvalid
            | Self::MfaPasswordInvalid
            | Self::PasskeyPasswordInvalid
            | Self::PasskeyNameInvalid
            | Self::PasskeyChallengeInvalid
            | Self::PasskeyRegistrationFailed
            | Self::BankAccountCodeInvalid
            | Self::BankAccountAliasRequired
            | Self::PocketMovementAmountInvalid
            | Self::PocketMovementFeeInvalid
            | Self::PocketMovementDateInvalid
            | Self::PocketMovementKindInvalid
            | Self::PocketCurrencyInvalid
            | Self::PocketDescriptionTooLong
            | Self::PocketNameInvalid
            | Self::BankAccountCurrencyInvalid
            | Self::BankAccountMaskInvalid
            | Self::BankMovementStatusInvalid
            | Self::BankMovementDirectionInvalid
            | Self::BankMovementAmountInvalid
            | Self::BankMovementDateInvalid
            | Self::StatementUnsupportedFormat
            | Self::StatementUnreadable
            | Self::StatementParseFailed
            | Self::StatementValidationFailed
            | Self::StatementTotalsMismatch => ErrorCategory::Validation,
        }
    }
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, EnumIter)]
pub enum ErrorParam {
    Number,
    Count,
    Email,
    Name,
    Currency,
    Description,
    DocumentType,
    DocumentNumber,
    FileName,
    Max,
    Seconds,
    Line,
    Check,
    Expected,
    Actual,
    Amount,
    From,
    To,
    Reason,
    Date,
    Names,
    Field,
    Detail,
    Attempt,
    Attempts,
    RetryAt,
}

impl ErrorParam {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Number => "number",
            Self::Count => "count",
            Self::Email => "email",
            Self::Name => "name",
            Self::Currency => "currency",
            Self::Description => "description",
            Self::DocumentType => "document_type",
            Self::DocumentNumber => "document_number",
            Self::FileName => "file_name",
            Self::Max => "max",
            Self::Seconds => "seconds",
            Self::Line => "line",
            Self::Check => "check",
            Self::Expected => "expected",
            Self::Actual => "actual",
            Self::Amount => "amount",
            Self::From => "from",
            Self::To => "to",
            Self::Reason => "reason",
            Self::Date => "date",
            Self::Names => "names",
            Self::Field => "field",
            Self::Detail => "detail",
            Self::Attempt => "attempt",
            Self::Attempts => "attempts",
            Self::RetryAt => "retry_at",
        }
    }
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
#[error("{code}")]
pub struct Failure {
    pub code: ErrorCode,
    pub params: Vec<(ErrorParam, String)>,
    pub detail: Option<String>,
    /// Set by a mail transport when the message may have been accepted
    /// although the call failed (a connection lost after the body was sent,
    /// a reply that could not be read). Internal: it never reaches a client,
    /// and only the invoice send reads it. Unset means the send is known not
    /// to have happened, or the failure is not a mail failure at all.
    pub outcome_unknown: bool,
}

impl Failure {
    pub fn new(code: ErrorCode) -> Self {
        Self {
            code,
            params: Vec::new(),
            detail: None,
            outcome_unknown: false,
        }
    }

    /// Marks the failure as one whose outcome is unknown (see
    /// [`Failure::outcome_unknown`]).
    pub fn with_unknown_outcome(mut self) -> Self {
        self.outcome_unknown = true;
        self
    }

    pub fn internal(detail: impl fmt::Display) -> Self {
        Self {
            code: ErrorCode::InternalUnexpected,
            params: Vec::new(),
            detail: Some(detail.to_string()),
            outcome_unknown: false,
        }
    }

    pub fn with(mut self, param: ErrorParam, value: impl fmt::Display) -> Self {
        self.params.push((param, value.to_string()));
        self
    }

    pub fn param(&self, param: ErrorParam) -> Option<&str> {
        self.params
            .iter()
            .find(|(key, _)| *key == param)
            .map(|(_, value)| value.as_str())
    }

    pub fn category(&self) -> ErrorCategory {
        self.code.category()
    }
}

impl From<ErrorCode> for Failure {
    fn from(code: ErrorCode) -> Self {
        Self::new(code)
    }
}

pub type DomainResult<T> = Result<T, Failure>;

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use strum::IntoEnumIterator;

    use super::*;

    #[test]
    fn every_code_has_a_unique_dotted_identifier() {
        let codes: Vec<&str> = ErrorCode::iter().map(ErrorCode::as_str).collect();
        let unique: HashSet<&str> = codes.iter().copied().collect();
        assert_eq!(codes.len(), unique.len());
        assert!(codes.iter().all(|code| code.contains('.')));
    }

    #[test]
    fn failure_keeps_its_parameters() {
        let failure =
            Failure::new(ErrorCode::InvoiceNumberDuplicated).with(ErrorParam::Number, "000001");
        assert_eq!(failure.param(ErrorParam::Number), Some("000001"));
        assert_eq!(failure.category(), ErrorCategory::Conflict);
        assert_eq!(failure.to_string(), "invoice.number_duplicated");
    }
}
