pub mod account;
pub mod attachment;
pub mod backup;
pub mod bank;
pub mod client;
pub mod currency;
pub mod exchange_rate;
pub mod export;
pub mod filter;
pub mod format;
pub mod invoice;
pub mod invoice_item;
pub mod locale;
pub mod settings;
pub mod tax;
pub mod withholding;

pub use account::{AccountAccess, Grant, NewUser, Permission, Role, User, UserSummary};
pub use attachment::Attachment;
pub use backup::{Backup, BackupSettings};
pub use client::Client;
pub use currency::PRESET_CURRENCIES;
pub use exchange_rate::{
    RATE_SOURCE_BCV, RATE_SOURCE_BINANCE_P2P, RATE_SOURCE_FRANKFURTER, RateAge, RateFill,
    RateSuggestion, rate_source_code,
};
pub use export::{Export, ExportStatus};
pub use filter::InvoiceFilter;
pub use invoice::{
    AmountsIn, DirectionSummary, DisplayTotals, Invoice, InvoiceDirection, InvoicePayment,
    InvoiceStatus, monthly_totals, net_balance, recent,
};
pub use invoice_item::InvoiceItem;
pub use locale::Locale;
pub use settings::{AppSettings, ThemeMode};
pub use tax::{InvoiceTax, Tax, push_tax};
pub use withholding::{
    DEFAULT_TAX_UNIT_FACTOR, InvoiceWithholding, RateContext, SubtrahendKind, TaxUnit, TaxUnitFill,
    Withholding, WithholdingBase, prefixed_name,
};

const CENTS: f64 = 100.0;

pub fn round_money(value: f64) -> f64 {
    (value * CENTS).round() / CENTS
}
