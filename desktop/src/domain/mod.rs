pub mod account;
pub mod attachment;
pub mod client;
pub mod currency;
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
pub use client::Client;
pub use currency::PRESET_CURRENCIES;
pub use export::{Export, ExportStatus};
pub use filter::InvoiceFilter;
pub use invoice::{
    DirectionSummary, DisplayTotals, Invoice, InvoiceDirection, InvoiceStatus, monthly_totals,
    net_balance, recent,
};
pub use invoice_item::InvoiceItem;
pub use locale::Locale;
pub use settings::{AppSettings, ThemeMode};
pub use tax::{InvoiceTax, Tax};
pub use withholding::{
    InvoiceWithholding, RateContext, SUBTRAHEND_CURRENCY, SUBTRAHEND_SYMBOL, Withholding,
    WithholdingBase,
};

const CENTS: f64 = 100.0;

pub fn round_money(value: f64) -> f64 {
    (value * CENTS).round() / CENTS
}
