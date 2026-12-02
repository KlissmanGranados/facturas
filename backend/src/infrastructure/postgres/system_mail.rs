//! The server's outgoing mail settings (`system_mail_settings`, one row).

use async_trait::async_trait;
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::SystemMailSettingsRepository;
use crate::domain::error::{DomainResult, Failure};
use crate::domain::smtp::{AccountSmtp, SmtpAuthMethod, SmtpTls, StoredAccountSmtp};
use crate::domain::system_mail::StoredSystemMail;

use super::errors::failure;

macro_rules! columns {
    () => {
        "host, port, tls, username, password_sealed, from_email, from_name, enabled, \
         updated_by, updated_at"
    };
}

pub struct PgSystemMailRepository {
    pool: PgPool,
}

impl PgSystemMailRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_row(row: &PgRow) -> DomainResult<StoredSystemMail> {
    let tls: String = row.try_get("tls").map_err(failure)?;
    let port: i32 = row.try_get("port").map_err(failure)?;
    let sealed_password: Option<Vec<u8>> = row.try_get("password_sealed").map_err(failure)?;
    Ok(StoredSystemMail {
        stored: StoredAccountSmtp {
            smtp: AccountSmtp {
                host: row.try_get("host").map_err(failure)?,
                port: u16::try_from(port).map_err(Failure::internal)?,
                tls: SmtpTls::parse(&tls)
                    .ok_or_else(|| Failure::internal(format!("unknown smtp tls {tls}")))?,
                username: row.try_get("username").map_err(failure)?,
                from_email: row.try_get("from_email").map_err(failure)?,
                from_name: row.try_get("from_name").map_err(failure)?,
                enabled: row.try_get("enabled").map_err(failure)?,
                password_set: sealed_password.is_some(),
                auth_method: SmtpAuthMethod::Password,
                oauth_email: None,
                oauth_status: None,
            },
            sealed_password,
        },
        updated_by: row.try_get("updated_by").map_err(failure)?,
        updated_at: row.try_get("updated_at").map_err(failure)?,
    })
}

#[async_trait]
impl SystemMailSettingsRepository for PgSystemMailRepository {
    async fn get(&self) -> DomainResult<Option<StoredSystemMail>> {
        sqlx::query(concat!("SELECT ", columns!(), " FROM system_mail_settings"))
            .fetch_optional(&self.pool)
            .await
            .map_err(failure)?
            .as_ref()
            .map(map_row)
            .transpose()
    }

    async fn save(
        &self,
        stored: &StoredAccountSmtp,
        updated_by: Option<i64>,
    ) -> DomainResult<StoredSystemMail> {
        let smtp = &stored.smtp;
        let row = sqlx::query(concat!(
            "INSERT INTO system_mail_settings
                 (id, host, port, tls, username, password_sealed, from_email, from_name,
                  enabled, updated_by, updated_at)
             VALUES (TRUE, $1, $2, $3, $4, $5, $6, $7, $8, $9, now())
             ON CONFLICT (id) DO UPDATE SET
                 host = EXCLUDED.host, port = EXCLUDED.port, tls = EXCLUDED.tls,
                 username = EXCLUDED.username, password_sealed = EXCLUDED.password_sealed,
                 from_email = EXCLUDED.from_email, from_name = EXCLUDED.from_name,
                 enabled = EXCLUDED.enabled, updated_by = EXCLUDED.updated_by,
                 updated_at = now()
             RETURNING ",
            columns!()
        ))
        .bind(&smtp.host)
        .bind(i32::from(smtp.port))
        .bind(smtp.tls.as_str())
        .bind(&smtp.username)
        .bind(&stored.sealed_password)
        .bind(&smtp.from_email)
        .bind(&smtp.from_name)
        .bind(smtp.enabled)
        .bind(updated_by)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        map_row(&row)
    }

    async fn seed(&self, stored: &StoredAccountSmtp) -> DomainResult<bool> {
        let smtp = &stored.smtp;
        let result = sqlx::query(
            "INSERT INTO system_mail_settings
                 (id, host, port, tls, username, password_sealed, from_email, from_name, enabled)
             VALUES (TRUE, $1, $2, $3, $4, $5, $6, $7, $8)
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(&smtp.host)
        .bind(i32::from(smtp.port))
        .bind(smtp.tls.as_str())
        .bind(&smtp.username)
        .bind(&stored.sealed_password)
        .bind(&smtp.from_email)
        .bind(&smtp.from_name)
        .bind(smtp.enabled)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(result.rows_affected() == 1)
    }
}
