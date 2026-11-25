use async_trait::async_trait;
use chrono::{DateTime, Utc};
use sqlx::postgres::PgRow;
use sqlx::{PgPool, Row};

use crate::application::ports::BackupRepository;
use crate::domain::backup::{
    Backup, BackupFrequency, BackupKind, BackupSchedule, BackupSettings, BackupStatus, format_time,
    parse_time, weekday_name,
};
use crate::domain::error::{DomainResult, Failure};

use super::errors::failure;

const LEASE_EXPIRED: &str = "The backup did not finish before its lease expired";

macro_rules! columns {
    () => {
        "id, kind, status, file_name, size_bytes, sha256, error, created_by, created_at, \
         started_at, finished_at"
    };
}

macro_rules! settings_columns {
    () => {
        "enabled, frequency, weekday, day_of_month, run_time, timezone, retention, next_run_at"
    };
}

pub struct PgBackupRepository {
    pool: PgPool,
}

impl PgBackupRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
}

fn map_backup(row: &PgRow) -> DomainResult<Backup> {
    let kind: String = row.try_get("kind").map_err(failure)?;
    let status: String = row.try_get("status").map_err(failure)?;
    Ok(Backup {
        id: row.try_get("id").map_err(failure)?,
        kind: BackupKind::parse(&kind)
            .ok_or_else(|| Failure::internal(format!("unknown backup kind {kind}")))?,
        status: BackupStatus::parse(&status)
            .ok_or_else(|| Failure::internal(format!("unknown backup status {status}")))?,
        file_name: row.try_get("file_name").map_err(failure)?,
        size_bytes: row.try_get("size_bytes").map_err(failure)?,
        sha256: row.try_get("sha256").map_err(failure)?,
        error: row.try_get("error").map_err(failure)?,
        created_by: row.try_get("created_by").map_err(failure)?,
        created_at: row.try_get("created_at").map_err(failure)?,
        started_at: row.try_get("started_at").map_err(failure)?,
        finished_at: row.try_get("finished_at").map_err(failure)?,
    })
}

fn map_settings(row: &PgRow) -> DomainResult<BackupSettings> {
    let frequency: String = row.try_get("frequency").map_err(failure)?;
    let weekday: Option<String> = row.try_get("weekday").map_err(failure)?;
    let day_of_month: Option<i32> = row.try_get("day_of_month").map_err(failure)?;
    let run_time: String = row.try_get("run_time").map_err(failure)?;
    let timezone: String = row.try_get("timezone").map_err(failure)?;
    Ok(BackupSettings {
        schedule: BackupSchedule {
            enabled: row.try_get("enabled").map_err(failure)?,
            frequency: BackupFrequency::parse(&frequency, weekday.as_deref(), day_of_month)
                .map_err(|_| Failure::internal("stored backup frequency is invalid"))?,
            time: parse_time(&run_time)
                .map_err(|_| Failure::internal("stored backup time is invalid"))?,
            timezone: timezone
                .parse()
                .map_err(|_| Failure::internal("stored backup timezone is invalid"))?,
            retention: row.try_get("retention").map_err(failure)?,
        },
        next_run_at: row.try_get("next_run_at").map_err(failure)?,
    })
}

async fn write_settings(
    tx: &mut sqlx::PgConnection,
    schedule: &BackupSchedule,
    next_run_at: Option<DateTime<Utc>>,
) -> DomainResult<BackupSettings> {
    let row = sqlx::query(concat!(
        "UPDATE backup_settings SET enabled = $1, frequency = $2, weekday = $3, \
         day_of_month = $4, run_time = $5, timezone = $6, retention = $7, \
         next_run_at = $8, updated_at = now() RETURNING ",
        settings_columns!()
    ))
    .bind(schedule.enabled)
    .bind(schedule.frequency.name())
    .bind(schedule.frequency.weekday().map(weekday_name))
    .bind(
        schedule
            .frequency
            .day_of_month()
            .and_then(|day| i32::try_from(day).ok()),
    )
    .bind(format_time(schedule.time))
    .bind(schedule.timezone.name())
    .bind(schedule.retention)
    .bind(next_run_at)
    .fetch_one(tx)
    .await
    .map_err(failure)?;
    map_settings(&row)
}

#[async_trait]
impl BackupRepository for PgBackupRepository {
    async fn settings(&self) -> DomainResult<BackupSettings> {
        let row = sqlx::query(concat!(
            "SELECT ",
            settings_columns!(),
            " FROM backup_settings"
        ))
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        map_settings(&row)
    }

    async fn save_settings(
        &self,
        schedule: &BackupSchedule,
        next_run_at: Option<DateTime<Utc>>,
    ) -> DomainResult<BackupSettings> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        let settings = write_settings(&mut tx, schedule, next_run_at).await?;
        tx.commit().await.map_err(failure)?;
        Ok(settings)
    }

    async fn update_schedule(
        &self,
        schedule: &BackupSchedule,
        now: DateTime<Utc>,
    ) -> DomainResult<BackupSettings> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        let row = sqlx::query(concat!(
            "SELECT ",
            settings_columns!(),
            " FROM backup_settings FOR UPDATE"
        ))
        .fetch_one(&mut *tx)
        .await
        .map_err(failure)?;
        let current = map_settings(&row)?;
        let next_run_at = schedule.next_run_when_saved(&current, now);
        let settings = write_settings(&mut tx, schedule, next_run_at).await?;
        tx.commit().await.map_err(failure)?;
        Ok(settings)
    }

    async fn claim_scheduled(
        &self,
        now: DateTime<Utc>,
        lease_until: DateTime<Utc>,
    ) -> DomainResult<Option<Backup>> {
        let mut tx = self.pool.begin().await.map_err(failure)?;
        let row = sqlx::query(concat!(
            "SELECT ",
            settings_columns!(),
            " FROM backup_settings FOR UPDATE"
        ))
        .fetch_one(&mut *tx)
        .await
        .map_err(failure)?;
        let settings = map_settings(&row)?;
        if !settings.schedule.enabled || settings.next_run_at.is_none_or(|at| at > now) {
            return Ok(None);
        }
        // The partial unique index turns "another backup is active" into no
        // row; the whole claim is then rolled back and the run stays due.
        let inserted = sqlx::query(concat!(
            "INSERT INTO backups (kind, status, created_at, started_at, lease_until) \
             VALUES ('scheduled', 'running', $1, $1, $2) ON CONFLICT DO NOTHING RETURNING ",
            columns!()
        ))
        .bind(now)
        .bind(lease_until)
        .fetch_optional(&mut *tx)
        .await
        .map_err(failure)?;
        let Some(inserted) = inserted else {
            return Ok(None);
        };
        sqlx::query("UPDATE backup_settings SET next_run_at = $1")
            .bind(settings.schedule.next_run_after(now))
            .execute(&mut *tx)
            .await
            .map_err(failure)?;
        tx.commit().await.map_err(failure)?;
        map_backup(&inserted).map(Some)
    }

    async fn enqueue_manual(&self, created_by: i64) -> DomainResult<Backup> {
        let row = sqlx::query(concat!(
            "INSERT INTO backups (kind, status, created_by) VALUES ('manual', 'pending', $1) \
             RETURNING ",
            columns!()
        ))
        .bind(created_by)
        .fetch_one(&self.pool)
        .await
        .map_err(failure)?;
        map_backup(&row)
    }

    async fn claim_manual(
        &self,
        now: DateTime<Utc>,
        lease_until: DateTime<Utc>,
    ) -> DomainResult<Option<Backup>> {
        let row = sqlx::query(concat!(
            "UPDATE backups SET status = 'running', started_at = $1, lease_until = $2 \
             WHERE id = (SELECT id FROM backups WHERE status = 'pending' \
             ORDER BY id FOR UPDATE SKIP LOCKED LIMIT 1) RETURNING ",
            columns!()
        ))
        .bind(now)
        .bind(lease_until)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_backup).transpose()
    }

    async fn mark_succeeded(
        &self,
        id: i64,
        file_name: &str,
        size_bytes: i64,
        sha256: &str,
        now: DateTime<Utc>,
    ) -> DomainResult<bool> {
        let updated = sqlx::query(
            "UPDATE backups SET status = 'succeeded', file_name = $2, size_bytes = $3, \
             sha256 = $4, error = NULL, finished_at = $5, lease_until = NULL \
             WHERE id = $1 AND status = 'running'",
        )
        .bind(id)
        .bind(file_name)
        .bind(size_bytes)
        .bind(sha256)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn mark_failed(&self, id: i64, error: &str, now: DateTime<Utc>) -> DomainResult<bool> {
        let updated = sqlx::query(
            "UPDATE backups SET status = 'failed', error = $2, finished_at = $3, \
             lease_until = NULL WHERE id = $1 AND status = 'running'",
        )
        .bind(id)
        .bind(error)
        .bind(now)
        .execute(&self.pool)
        .await
        .map_err(failure)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn renew_lease(&self, id: i64, lease_until: DateTime<Utc>) -> DomainResult<bool> {
        let updated =
            sqlx::query("UPDATE backups SET lease_until = $2 WHERE id = $1 AND status = 'running'")
                .bind(id)
                .bind(lease_until)
                .execute(&self.pool)
                .await
                .map_err(failure)?;
        Ok(updated.rows_affected() > 0)
    }

    async fn expire_stale(&self, now: DateTime<Utc>) -> DomainResult<Vec<i64>> {
        sqlx::query_scalar::<_, i64>(
            "UPDATE backups SET status = 'failed', error = $2, finished_at = $1, \
             lease_until = NULL WHERE status = 'running' AND lease_until < $1 RETURNING id",
        )
        .bind(now)
        .bind(LEASE_EXPIRED)
        .fetch_all(&self.pool)
        .await
        .map_err(failure)
    }

    async fn list(&self) -> DomainResult<Vec<Backup>> {
        let rows = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM backups ORDER BY created_at DESC, id DESC"
        ))
        .fetch_all(&self.pool)
        .await
        .map_err(failure)?;
        rows.iter().map(map_backup).collect()
    }

    async fn find(&self, id: i64) -> DomainResult<Option<Backup>> {
        let row = sqlx::query(concat!(
            "SELECT ",
            columns!(),
            " FROM backups WHERE id = $1"
        ))
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(failure)?;
        row.as_ref().map(map_backup).transpose()
    }

    async fn delete(&self, id: i64) -> DomainResult<bool> {
        let deleted =
            sqlx::query("DELETE FROM backups WHERE id = $1 AND status IN ('succeeded', 'failed')")
                .bind(id)
                .execute(&self.pool)
                .await
                .map_err(failure)?;
        Ok(deleted.rows_affected() > 0)
    }
}
