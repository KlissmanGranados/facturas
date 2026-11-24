use async_trait::async_trait;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::SettingsRepository;
use crate::domain::error::{DomainResult, Failure};
use crate::domain::settings::{Language, Settings, Theme};

use super::errors::failure;

pub struct PgSettingsRepository {
    pool: PgPool,
}

impl PgSettingsRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_settings(row: &PgRow) -> DomainResult<Settings> {
    let theme: String = row.try_get("theme").map_err(failure)?;
    let locale: String = row.try_get("locale").map_err(failure)?;
    Ok(Settings {
        currency_code: row.try_get("currency_code").map_err(failure)?,
        currency_symbol: row.try_get("currency_symbol").map_err(failure)?,
        theme: Theme::parse(&theme)
            .ok_or_else(|| Failure::internal(format!("unknown theme {theme}")))?,
        locale: Language::parse(&locale)
            .ok_or_else(|| Failure::internal(format!("unknown locale {locale}")))?,
        issuer_name: row.try_get("issuer_name").map_err(failure)?,
        issuer_document: row.try_get("issuer_document").map_err(failure)?,
        issuer_address: row.try_get("issuer_address").map_err(failure)?,
        issuer_phone: row.try_get("issuer_phone").map_err(failure)?,
        issuer_email: row.try_get("issuer_email").map_err(failure)?,
    })
}

#[async_trait]
impl SettingsRepository for PgSettingsRepository {
    async fn find(&self, owner_id: i64) -> DomainResult<Option<Settings>> {
        let row = sqlx::query(
            "SELECT currency_code, currency_symbol, theme, locale, issuer_name, issuer_document, \
             issuer_address, issuer_phone, issuer_email FROM settings WHERE owner_id = $1",
        )
        .bind(owner_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_settings).transpose()
    }

    async fn save(&self, owner_id: i64, settings: &Settings) -> DomainResult<Settings> {
        let row = sqlx::query(
            "INSERT INTO settings (owner_id, currency_code, currency_symbol, theme, locale, issuer_name, \
             issuer_document, issuer_address, issuer_phone, issuer_email) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) \
             ON CONFLICT (owner_id) DO UPDATE SET currency_code = EXCLUDED.currency_code, \
             currency_symbol = EXCLUDED.currency_symbol, theme = EXCLUDED.theme, locale = EXCLUDED.locale, \
             issuer_name = EXCLUDED.issuer_name, issuer_document = EXCLUDED.issuer_document, \
             issuer_address = EXCLUDED.issuer_address, issuer_phone = EXCLUDED.issuer_phone, \
             issuer_email = EXCLUDED.issuer_email \
             RETURNING currency_code, currency_symbol, theme, locale, issuer_name, issuer_document, \
             issuer_address, issuer_phone, issuer_email",
        )
        .bind(owner_id)
        .bind(&settings.currency_code)
        .bind(&settings.currency_symbol)
        .bind(settings.theme.as_str())
        .bind(settings.locale.as_str())
        .bind(&settings.issuer_name)
        .bind(&settings.issuer_document)
        .bind(&settings.issuer_address)
        .bind(&settings.issuer_phone)
        .bind(&settings.issuer_email)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        map_settings(&row)
    }
}
