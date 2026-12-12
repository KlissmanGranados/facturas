//! The query indexes of migration 0049 exist after the migrations ran.

use super::support::app;

async fn definition(pool: &sqlx::PgPool, index: &str) -> Option<String> {
    sqlx::query_scalar(
        "SELECT indexdef FROM pg_indexes WHERE schemaname = 'public' AND indexname = $1",
    )
    .bind(index)
    .fetch_optional(pool)
    .await
    .unwrap()
}

#[tokio::test]
async fn the_migrations_create_the_movement_keyset_index() {
    let Some(app) = app().await else { return };
    let index = definition(&app.pool, "bank_movements_keyset_idx")
        .await
        .expect("bank_movements_keyset_idx exists");
    assert!(
        index.contains("(owner_id, booked_on DESC, import_id DESC, line_no DESC, id DESC)"),
        "{index}"
    );
    app.cleanup().await;
}

#[tokio::test]
async fn the_migrations_create_the_session_purge_indexes() {
    let Some(app) = app().await else { return };
    let expires = definition(&app.pool, "auth_sessions_expires_idx")
        .await
        .expect("auth_sessions_expires_idx exists");
    assert!(
        expires.contains("auth_sessions USING btree (expires_at)"),
        "{expires}"
    );
    let revoked = definition(&app.pool, "auth_sessions_revoked_idx")
        .await
        .expect("auth_sessions_revoked_idx exists");
    assert!(
        revoked.contains("(revoked_at) WHERE (revoked_at IS NOT NULL)"),
        "{revoked}"
    );
    app.cleanup().await;
}
