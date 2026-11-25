use std::sync::Arc;

use sqlx::PgPool;

use crate::application::ports::{ExportArchiver, ExportQueue, FileStorage};
use crate::application::{Ports, Services};

use super::postgres::PostgresRepositories;
use super::security::argon::Argon2Hasher;
use super::security::jwt::JwtTokenService;

pub fn postgres_services(
    pool: PgPool,
    storage: Arc<dyn FileStorage>,
    archiver: Arc<dyn ExportArchiver>,
    queue: Arc<dyn ExportQueue>,
    jwt_secret: &str,
    jwt_ttl_minutes: i64,
) -> Result<Services, jsonwebtoken::errors::Error> {
    let tokens = Arc::new(JwtTokenService::new(jwt_secret, jwt_ttl_minutes)?);
    let repositories = PostgresRepositories::new(pool);
    Ok(Services::new(Ports {
        users: repositories.users,
        grants: repositories.grants,
        clients: repositories.clients,
        taxes: repositories.taxes,
        withholdings: repositories.withholdings,
        invoices: repositories.invoices,
        attachments: repositories.attachments,
        settings: repositories.settings,
        storage,
        exports: repositories.exports,
        archiver,
        queue,
        hasher: Arc::new(Argon2Hasher::new()),
        tokens,
    }))
}
