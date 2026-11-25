//! Server backups: admin management and the worker that creates scheduled
//! and manual backups and rotates the scheduled ones.

use std::sync::Arc;

use chrono::{DateTime, Duration, Utc};

use crate::domain::backup::{
    Backup, BackupKind, BackupScheduleInput, BackupSettings, BackupStatus, backup_file_name,
    backups_to_prune,
};
use crate::domain::error::{DomainResult, ErrorCode, Failure};
use crate::domain::user::User;

use super::ports::{ArchiveSummary, BackupArchiver, BackupFiles, BackupQueue, BackupRepository};

/// How long a claimed backup may run before another worker fails it.
pub const BACKUP_LEASE_SECONDS: i64 = 3600;

/// How often a running backup extends its lease, a third of it, so two
/// missed beats still leave it valid.
const DEFAULT_HEARTBEAT: std::time::Duration =
    std::time::Duration::from_secs(BACKUP_LEASE_SECONDS.unsigned_abs() / 3);

pub struct BackupService {
    backups: Arc<dyn BackupRepository>,
    files: Arc<dyn BackupFiles>,
    queue: Arc<dyn BackupQueue>,
}

impl BackupService {
    pub fn new(
        backups: Arc<dyn BackupRepository>,
        files: Arc<dyn BackupFiles>,
        queue: Arc<dyn BackupQueue>,
    ) -> Self {
        Self {
            backups,
            files,
            queue,
        }
    }

    pub async fn get_settings(&self, actor: &User) -> DomainResult<BackupSettings> {
        require_admin(actor)?;
        self.backups.settings().await
    }

    /// Validates and stores the schedule. Disabled clears the next run;
    /// enabling, or changing when it runs, computes it from `now`; saving
    /// the same schedule again keeps the pending run.
    pub async fn update_settings(
        &self,
        actor: &User,
        input: &BackupScheduleInput,
        now: DateTime<Utc>,
    ) -> DomainResult<BackupSettings> {
        require_admin(actor)?;
        let schedule = input.prepare()?;
        self.backups.update_schedule(&schedule, now).await
    }

    /// Queues a manual backup and wakes the worker. Allowed while scheduling
    /// is disabled; `backup.already_running` when one is pending or running.
    pub async fn trigger_manual(&self, actor: &User) -> DomainResult<Backup> {
        require_admin(actor)?;
        let backup = self.backups.enqueue_manual(actor.id).await?;
        self.queue.wake();
        Ok(backup)
    }

    /// Newest first.
    pub async fn list(&self, actor: &User) -> DomainResult<Vec<Backup>> {
        require_admin(actor)?;
        self.backups.list().await
    }

    /// The backup, only once it succeeded; anything else is not found.
    pub async fn get_for_download(&self, actor: &User, id: i64) -> DomainResult<Backup> {
        require_admin(actor)?;
        self.backups
            .find(id)
            .await?
            .filter(|backup| backup.status == BackupStatus::Succeeded && backup.file_name.is_some())
            .ok_or(Failure::new(ErrorCode::BackupNotFound))
    }

    /// A succeeded backup with its file opened for streaming; not found when
    /// it is not succeeded or its file is gone.
    pub async fn download(&self, actor: &User, id: i64) -> DomainResult<(Backup, tokio::fs::File)> {
        let backup = self.get_for_download(actor, id).await?;
        let file_name = backup
            .file_name
            .as_deref()
            .ok_or(Failure::new(ErrorCode::BackupNotFound))?;
        let file = self.files.open(file_name).await?;
        Ok((backup, file))
    }

    /// Removes the file, then the row. A backup still pending or running
    /// cannot be deleted.
    pub async fn delete(&self, actor: &User, id: i64) -> DomainResult<()> {
        require_admin(actor)?;
        let backup = self
            .backups
            .find(id)
            .await?
            .ok_or(Failure::new(ErrorCode::BackupNotFound))?;
        if backup.status.is_active() {
            return Err(ErrorCode::BackupInProgress.into());
        }
        if let Some(file_name) = &backup.file_name {
            self.files.remove(file_name).await?;
        }
        if !self.backups.delete(id).await? {
            // Became active or vanished between the check and the delete.
            return Err(ErrorCode::BackupNotFound.into());
        }
        Ok(())
    }
}

/// Longest a backup may run before it is abandoned and failed.
pub const DEFAULT_BACKUP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120 * 60);

type Clock = Arc<dyn Fn() -> DateTime<Utc> + Send + Sync>;

pub struct BackupWorker {
    backups: Arc<dyn BackupRepository>,
    archiver: Arc<dyn BackupArchiver>,
    files: Arc<dyn BackupFiles>,
    heartbeat: std::time::Duration,
    timeout: std::time::Duration,
    clock: Clock,
}

impl BackupWorker {
    pub fn new(
        backups: Arc<dyn BackupRepository>,
        archiver: Arc<dyn BackupArchiver>,
        files: Arc<dyn BackupFiles>,
    ) -> Self {
        Self {
            backups,
            archiver,
            files,
            heartbeat: DEFAULT_HEARTBEAT,
            timeout: DEFAULT_BACKUP_TIMEOUT,
            clock: Arc::new(Utc::now),
        }
    }

    /// Overrides the maximum duration of one backup.
    pub fn with_timeout(mut self, timeout: std::time::Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Overrides the clock that stamps when a backup finished.
    pub fn with_clock(mut self, clock: impl Fn() -> DateTime<Utc> + Send + Sync + 'static) -> Self {
        self.clock = Arc::new(clock);
        self
    }

    /// Overrides how often the lease is extended while a backup is written.
    pub fn with_heartbeat(mut self, heartbeat: std::time::Duration) -> Self {
        self.heartbeat = heartbeat;
        self
    }

    /// One worker tick: fails backups whose lease expired, then runs at most
    /// one backup, the due scheduled one before a queued manual one. `false`
    /// when there was nothing to run.
    pub async fn run_once(&self, now: DateTime<Utc>) -> DomainResult<bool> {
        for id in self.backups.expire_stale(now).await? {
            tracing::warn!(backup_id = id, "backup lease expired; marked failed");
            self.remove_temp(id).await;
        }
        let lease_until = now + Duration::seconds(BACKUP_LEASE_SECONDS);
        let claimed = match self.backups.claim_scheduled(now, lease_until).await? {
            Some(backup) => Some(backup),
            None => self.backups.claim_manual(now, lease_until).await?,
        };
        let Some(backup) = claimed else {
            return Ok(false);
        };
        self.run(&backup, now).await?;
        Ok(true)
    }

    async fn run(&self, backup: &Backup, now: DateTime<Utc>) -> DomainResult<()> {
        let id = backup.id;
        match self.write(id, now).await {
            Ok((file_name, size_bytes, sha256)) => {
                if self
                    .backups
                    .mark_succeeded(id, &file_name, size_bytes, &sha256, (self.clock)())
                    .await?
                {
                    tracing::info!(backup_id = id, file_name, size_bytes, "backup finished");
                    if backup.kind == BackupKind::Scheduled {
                        self.rotate().await;
                    }
                } else {
                    // Lost the backup (lease expired and failed, or deleted).
                    self.remove_file(&file_name).await;
                }
            }
            Err(failure) => {
                tracing::warn!(backup_id = id, code = %failure.code, detail = ?failure.detail, "backup failed");
                self.remove_temp(id).await;
                let error = failure
                    .detail
                    .clone()
                    .unwrap_or_else(|| failure.code.to_string());
                self.backups.mark_failed(id, &error, (self.clock)()).await?;
            }
        }
        Ok(())
    }

    /// Writes the archive to the temporary path and promotes it to its
    /// final name.
    async fn write(&self, id: i64, now: DateTime<Utc>) -> DomainResult<(String, i64, String)> {
        let temp = self.files.temp_path(id);
        let summary = self.create_with_heartbeat(id, now, &temp).await?;
        let file_name = backup_file_name(now, id);
        self.files.promote(id, &file_name).await?;
        Ok((file_name, summary.size_bytes, summary.sha256))
    }

    /// Runs the archiver while extending the lease every heartbeat, so a
    /// long dump is not failed as stale. The lease end follows the injected
    /// clock: `now` plus the time elapsed since the claim.
    async fn create_with_heartbeat(
        &self,
        id: i64,
        now: DateTime<Utc>,
        temp: &std::path::Path,
    ) -> DomainResult<ArchiveSummary> {
        let started = tokio::time::Instant::now();
        let create = tokio::time::timeout(self.timeout, self.archiver.create(temp));
        tokio::pin!(create);
        let mut ticker = tokio::time::interval_at(started + self.heartbeat, self.heartbeat);
        ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                result = &mut create => {
                    return result.unwrap_or_else(|_| {
                        Err(Failure::internal(format!(
                            "backup timed out after {} minutes",
                            self.timeout.as_secs() / 60
                        )))
                    });
                }
                _ = ticker.tick() => {
                    let elapsed = Duration::from_std(started.elapsed()).unwrap_or(Duration::zero());
                    let lease_until = now + elapsed + Duration::seconds(BACKUP_LEASE_SECONDS);
                    match self.backups.renew_lease(id, lease_until).await {
                        Ok(true) => {}
                        Ok(false) => tracing::warn!(backup_id = id, "backup lost while running"),
                        Err(failure) => tracing::warn!(backup_id = id, code = %failure.code, "backup lease renewal failed"),
                    }
                }
            }
        }
    }

    /// Deletes the scheduled backups beyond the retention (files, then
    /// rows). Does nothing while scheduling is disabled. Failures are logged:
    /// the backup that triggered rotation already succeeded.
    async fn rotate(&self) {
        if let Err(failure) = self.try_rotate().await {
            tracing::warn!(code = %failure.code, detail = ?failure.detail, "backup rotation failed");
        }
    }

    async fn try_rotate(&self) -> DomainResult<()> {
        let schedule = self.backups.settings().await?.schedule;
        if !schedule.enabled {
            return Ok(());
        }
        let keep = usize::try_from(schedule.retention).unwrap_or(usize::MAX);
        let all = self.backups.list().await?;
        for id in backups_to_prune(&all, keep) {
            if let Some(file_name) = all
                .iter()
                .find(|backup| backup.id == id)
                .and_then(|backup| backup.file_name.as_deref())
                && let Err(failure) = self.files.remove(file_name).await
            {
                // Keep the row so the file is not orphaned; the next
                // rotation retries it.
                tracing::warn!(backup_id = id, file_name, code = %failure.code, detail = ?failure.detail, "old backup file could not be removed");
                continue;
            }
            if let Err(failure) = self.backups.delete(id).await {
                tracing::warn!(backup_id = id, code = %failure.code, "old backup row could not be deleted");
            }
        }
        Ok(())
    }

    async fn remove_temp(&self, id: i64) {
        if let Err(failure) = self.files.remove_temp(id).await {
            tracing::warn!(backup_id = id, code = %failure.code, "temporary backup file left behind");
        }
    }

    async fn remove_file(&self, file_name: &str) {
        if let Err(failure) = self.files.remove(file_name).await {
            tracing::warn!(file_name, code = %failure.code, "file of a lost backup left behind");
        }
    }
}

fn require_admin(actor: &User) -> DomainResult<()> {
    if actor.is_admin() {
        Ok(())
    } else {
        Err(ErrorCode::AccessAdminRequired.into())
    }
}
