use chrono::{DateTime, Duration, TimeZone, Utc};

use facturas_backend::application::backups::{BACKUP_LEASE_SECONDS, BackupService, BackupWorker};
use facturas_backend::domain::backup::{
    Backup, BackupKind, BackupSchedule, BackupScheduleInput, BackupStatus,
};
use facturas_backend::domain::error::ErrorCode;
use facturas_backend::domain::user::{Role, User};

use crate::fakes::{FakeBackups, Memory};

struct Rig {
    fake: FakeBackups,
    service: BackupService,
    worker: BackupWorker,
    admin: User,
    user: User,
}

fn rig() -> Rig {
    let fake = FakeBackups::default();
    let memory = Memory::default();
    Rig {
        service: BackupService::new(fake.repository(), fake.files(), fake.queue()),
        worker: BackupWorker::new(fake.repository(), fake.archiver(), fake.files()),
        admin: memory.add_user("admin", Role::Admin),
        user: memory.add_user("user", Role::User),
        fake,
    }
}

fn at(day: u32, hour: u32) -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 3, day, hour, 0, 0).unwrap()
}

/// Daily at 02:00 Caracas (06:00 UTC), keeping `retention`.
fn input(enabled: bool, retention: i32) -> BackupScheduleInput {
    BackupScheduleInput {
        enabled,
        frequency: "daily".into(),
        weekday: None,
        day_of_month: None,
        time: "02:00".into(),
        timezone: "America/Caracas".into(),
        retention,
    }
}

fn enabled_schedule(retention: i32) -> BackupSchedule {
    input(true, retention).prepare().unwrap()
}

fn code<T: std::fmt::Debug>(
    result: Result<T, facturas_backend::domain::error::Failure>,
) -> ErrorCode {
    result.unwrap_err().code
}

fn scheduled_successes(fake: &FakeBackups) -> Vec<Backup> {
    fake.backups()
        .into_iter()
        .filter(|b| b.kind == BackupKind::Scheduled && b.status == BackupStatus::Succeeded)
        .collect()
}

#[tokio::test]
async fn every_service_method_requires_an_admin() {
    let rig = rig();
    let done = rig
        .fake
        .seed(BackupKind::Manual, BackupStatus::Succeeded, at(1, 0));
    let denied = ErrorCode::AccessAdminRequired;
    assert_eq!(code(rig.service.get_settings(&rig.user).await), denied);
    assert_eq!(
        code(
            rig.service
                .update_settings(&rig.user, &input(true, 7), at(1, 0))
                .await
        ),
        denied
    );
    assert_eq!(code(rig.service.trigger_manual(&rig.user).await), denied);
    assert_eq!(code(rig.service.list(&rig.user).await), denied);
    assert_eq!(
        code(rig.service.get_for_download(&rig.user, done.id).await),
        denied
    );
    assert_eq!(code(rig.service.delete(&rig.user, done.id).await), denied);
    assert!(rig.fake.backup(done.id).is_some());
    assert_eq!(rig.fake.wakes(), 0);
}

#[tokio::test]
async fn enabling_computes_next_run_and_disabling_clears_it() {
    let rig = rig();
    let settings = rig.service.get_settings(&rig.admin).await.unwrap();
    assert!(!settings.schedule.enabled);
    assert_eq!(settings.next_run_at, None);

    let enabled = rig
        .service
        .update_settings(&rig.admin, &input(true, 7), at(10, 12))
        .await
        .unwrap();
    assert_eq!(enabled.next_run_at, Some(at(11, 6)));
    assert_eq!(rig.fake.current_settings().next_run_at, Some(at(11, 6)));

    let disabled = rig
        .service
        .update_settings(&rig.admin, &input(false, 7), at(10, 13))
        .await
        .unwrap();
    assert_eq!(disabled.next_run_at, None);
    assert_eq!(rig.fake.current_settings().next_run_at, None);
}

#[tokio::test]
async fn changing_the_schedule_recomputes_but_resaving_it_keeps_the_next_run() {
    let rig = rig();
    rig.service
        .update_settings(&rig.admin, &input(true, 7), at(10, 12))
        .await
        .unwrap();
    // Same schedule, later: the pending run is not pushed back.
    let same = rig
        .service
        .update_settings(&rig.admin, &input(true, 7), at(11, 5))
        .await
        .unwrap();
    assert_eq!(same.next_run_at, Some(at(11, 6)));
    // A different retention alone is not a schedule change either.
    let retention = rig
        .service
        .update_settings(&rig.admin, &input(true, 3), at(11, 5))
        .await
        .unwrap();
    assert_eq!(retention.next_run_at, Some(at(11, 6)));
    // A different time is: 03:00 Caracas = 07:00 UTC.
    let later = BackupScheduleInput {
        time: "03:00".into(),
        ..input(true, 3)
    };
    let changed = rig
        .service
        .update_settings(&rig.admin, &later, at(11, 5))
        .await
        .unwrap();
    assert_eq!(changed.next_run_at, Some(at(11, 7)));
}

#[tokio::test]
async fn invalid_settings_are_rejected_and_nothing_is_stored() {
    let rig = rig();
    let bad = BackupScheduleInput {
        retention: 0,
        ..input(true, 7)
    };
    assert_eq!(
        code(
            rig.service
                .update_settings(&rig.admin, &bad, at(1, 0))
                .await
        ),
        ErrorCode::BackupRetentionInvalid
    );
    assert!(!rig.fake.current_settings().schedule.enabled);
}

#[tokio::test]
async fn a_due_scheduled_run_executes_once_even_when_several_slots_were_missed() {
    let rig = rig();
    // The server was down for days: the run was due on the 5th.
    rig.fake.set_settings(enabled_schedule(7), Some(at(5, 6)));
    let now = at(9, 12);

    assert!(rig.worker.run_once(now).await.unwrap());
    assert!(!rig.worker.run_once(now).await.unwrap());

    assert_eq!(rig.fake.archive_calls(), 1);
    let done = scheduled_successes(&rig.fake);
    assert_eq!(done.len(), 1);
    let file = done[0].file_name.clone().unwrap();
    assert!(file.starts_with("backup-20260309T120000Z-"), "{file}");
    assert!(file.ends_with(".tar.gz"));
    assert!(rig.fake.has_file(&file));
    assert_eq!(done[0].size_bytes, Some(1234));
    assert_eq!(done[0].sha256.as_deref(), Some("ab".repeat(32).as_str()));
    assert_eq!(rig.fake.temp_count(), 0);
    // The next run is computed from now, not from the missed slot.
    assert_eq!(rig.fake.current_settings().next_run_at, Some(at(10, 6)));
}

#[tokio::test]
async fn nothing_runs_before_the_next_run_or_while_disabled() {
    let rig = rig();
    rig.fake.set_settings(enabled_schedule(7), Some(at(10, 6)));
    assert!(!rig.worker.run_once(at(10, 5)).await.unwrap());

    let mut disabled = enabled_schedule(7);
    disabled.enabled = false;
    rig.fake.set_settings(disabled, None);
    assert!(!rig.worker.run_once(at(20, 0)).await.unwrap());
    assert_eq!(rig.fake.archive_calls(), 0);
    assert!(rig.fake.backups().is_empty());
}

#[tokio::test]
async fn rotation_keeps_the_newest_scheduled_and_never_touches_manual_backups() {
    let rig = rig();
    let old = |kind, day| rig.fake.seed(kind, BackupStatus::Succeeded, at(day, 6));
    let first = old(BackupKind::Scheduled, 1);
    let second = old(BackupKind::Scheduled, 2);
    let third = old(BackupKind::Scheduled, 3);
    let manual = old(BackupKind::Manual, 1);
    rig.fake.set_settings(enabled_schedule(2), Some(at(5, 6)));

    assert!(rig.worker.run_once(at(5, 7)).await.unwrap());

    // Kept: the new backup and the 3rd; the 1st and 2nd are gone, file and row.
    let remaining: Vec<i64> = scheduled_successes(&rig.fake)
        .iter()
        .map(|b| b.id)
        .collect();
    assert_eq!(remaining.len(), 2);
    assert!(remaining.contains(&third.id));
    for gone in [&first, &second] {
        assert!(rig.fake.backup(gone.id).is_none());
        assert!(!rig.fake.has_file(gone.file_name.as_deref().unwrap()));
    }
    assert!(rig.fake.backup(manual.id).is_some());
    assert!(rig.fake.has_file(manual.file_name.as_deref().unwrap()));
}

#[tokio::test]
async fn a_failed_backup_deletes_nothing_and_leaves_no_temporary_file() {
    let rig = rig();
    let previous = rig
        .fake
        .seed(BackupKind::Scheduled, BackupStatus::Succeeded, at(1, 6));
    rig.fake.set_settings(enabled_schedule(1), Some(at(2, 6)));
    rig.fake
        .fail_next_archive(ErrorCode::InternalUnexpected.into());

    assert!(rig.worker.run_once(at(2, 7)).await.unwrap());

    assert!(rig.fake.backup(previous.id).is_some());
    assert!(rig.fake.has_file(previous.file_name.as_deref().unwrap()));
    assert_eq!(rig.fake.file_count(), 1);
    assert_eq!(rig.fake.temp_count(), 0);
    let failed: Vec<Backup> = rig
        .fake
        .backups()
        .into_iter()
        .filter(|b| b.status == BackupStatus::Failed)
        .collect();
    assert_eq!(failed.len(), 1);
    assert!(failed[0].error.is_some());
    assert_eq!(failed[0].file_name, None);
    // The failure does not reschedule the run: the next slot stays the next day.
    assert_eq!(rig.fake.current_settings().next_run_at, Some(at(3, 6)));
}

#[tokio::test]
async fn no_rotation_happens_when_scheduling_was_disabled_meanwhile() {
    let rig = rig();
    let previous = rig
        .fake
        .seed(BackupKind::Scheduled, BackupStatus::Succeeded, at(1, 6));
    rig.fake.set_settings(enabled_schedule(1), Some(at(2, 6)));
    rig.fake.disable_while_archiving();

    assert!(rig.worker.run_once(at(2, 7)).await.unwrap());

    assert_eq!(scheduled_successes(&rig.fake).len(), 2);
    assert!(rig.fake.backup(previous.id).is_some());
}

#[tokio::test]
async fn a_manual_backup_works_while_scheduling_is_disabled_and_never_rotates() {
    let rig = rig();
    assert!(!rig.fake.current_settings().schedule.enabled);
    let old = rig
        .fake
        .seed(BackupKind::Scheduled, BackupStatus::Succeeded, at(1, 6));

    let queued = rig.service.trigger_manual(&rig.admin).await.unwrap();
    assert_eq!(queued.status, BackupStatus::Pending);
    assert_eq!(queued.kind, BackupKind::Manual);
    assert_eq!(queued.created_by, Some(rig.admin.id));
    assert_eq!(rig.fake.wakes(), 1);

    assert!(rig.worker.run_once(at(2, 0)).await.unwrap());

    let done = rig.fake.backup(queued.id).unwrap();
    assert_eq!(done.status, BackupStatus::Succeeded);
    assert!(rig.fake.has_file(done.file_name.as_deref().unwrap()));
    assert!(rig.fake.backup(old.id).is_some());
    assert_eq!(rig.fake.current_settings().next_run_at, None);
}

#[tokio::test]
async fn a_second_trigger_while_one_is_pending_or_running_is_rejected() {
    let rig = rig();
    rig.service.trigger_manual(&rig.admin).await.unwrap();
    assert_eq!(
        code(rig.service.trigger_manual(&rig.admin).await),
        ErrorCode::BackupAlreadyRunning
    );
    assert_eq!(rig.fake.wakes(), 1);
    rig.fake.set_settings(enabled_schedule(7), None);
    // Once claimed it is running, which also blocks a new trigger.
    let claimed = rig
        .fake
        .repository()
        .claim_manual(at(1, 0), at(1, 1))
        .await
        .unwrap();
    assert!(claimed.is_some());
    assert_eq!(
        code(rig.service.trigger_manual(&rig.admin).await),
        ErrorCode::BackupAlreadyRunning
    );
}

#[tokio::test]
async fn a_pending_manual_backup_runs_before_the_due_scheduled_one_is_retried() {
    let rig = rig();
    rig.fake.set_settings(enabled_schedule(7), Some(at(1, 6)));
    let queued = rig.service.trigger_manual(&rig.admin).await.unwrap();

    // The scheduled run is due but a backup is already active: the manual one runs.
    assert!(rig.worker.run_once(at(2, 0)).await.unwrap());
    assert_eq!(
        rig.fake.backup(queued.id).unwrap().status,
        BackupStatus::Succeeded
    );
    // Then the still-due scheduled run goes.
    assert!(rig.worker.run_once(at(2, 0)).await.unwrap());
    assert_eq!(scheduled_successes(&rig.fake).len(), 1);
}

#[tokio::test]
async fn deleting_removes_file_and_row_but_not_while_active() {
    let rig = rig();
    let done = rig
        .fake
        .seed(BackupKind::Manual, BackupStatus::Succeeded, at(1, 0));
    let pending = rig
        .fake
        .seed(BackupKind::Manual, BackupStatus::Pending, at(2, 0));
    let running = rig
        .fake
        .seed(BackupKind::Scheduled, BackupStatus::Running, at(3, 0));

    for active in [&pending, &running] {
        assert_eq!(
            code(rig.service.delete(&rig.admin, active.id).await),
            ErrorCode::BackupInProgress
        );
        assert!(rig.fake.backup(active.id).is_some());
    }
    rig.service.delete(&rig.admin, done.id).await.unwrap();
    assert!(rig.fake.backup(done.id).is_none());
    assert!(!rig.fake.has_file(done.file_name.as_deref().unwrap()));
    assert_eq!(
        code(rig.service.delete(&rig.admin, done.id).await),
        ErrorCode::BackupNotFound
    );
}

#[tokio::test]
async fn only_a_succeeded_backup_can_be_downloaded() {
    let rig = rig();
    let ok = rig
        .fake
        .seed(BackupKind::Manual, BackupStatus::Succeeded, at(1, 0));
    assert_eq!(
        rig.service
            .get_for_download(&rig.admin, ok.id)
            .await
            .unwrap()
            .id,
        ok.id
    );
    for status in [
        BackupStatus::Failed,
        BackupStatus::Pending,
        BackupStatus::Running,
    ] {
        let other = rig.fake.seed(BackupKind::Manual, status, at(2, 0));
        assert_eq!(
            code(rig.service.get_for_download(&rig.admin, other.id).await),
            ErrorCode::BackupNotFound,
            "{status:?}"
        );
    }
    assert_eq!(
        code(rig.service.get_for_download(&rig.admin, 9999).await),
        ErrorCode::BackupNotFound
    );
}

#[tokio::test]
async fn list_returns_the_history_newest_first() {
    let rig = rig();
    let a = rig
        .fake
        .seed(BackupKind::Manual, BackupStatus::Succeeded, at(1, 0));
    let b = rig
        .fake
        .seed(BackupKind::Scheduled, BackupStatus::Failed, at(2, 0));
    let ids: Vec<i64> = rig
        .service
        .list(&rig.admin)
        .await
        .unwrap()
        .iter()
        .map(|backup| backup.id)
        .collect();
    assert_eq!(ids, vec![b.id, a.id]);
}

#[tokio::test]
async fn a_running_backup_whose_lease_expired_is_failed_and_its_temp_file_removed() {
    let rig = rig();
    let stuck = rig
        .fake
        .seed(BackupKind::Manual, BackupStatus::Running, at(1, 0));
    rig.fake.set_lease(stuck.id, at(1, 1));
    assert_eq!(rig.fake.temp_count(), 1);

    // Not yet expired: untouched, and nothing else to do.
    assert!(
        !rig.worker
            .run_once(at(1, 0) + Duration::minutes(30))
            .await
            .unwrap()
    );
    assert_eq!(
        rig.fake.backup(stuck.id).unwrap().status,
        BackupStatus::Running
    );

    assert!(!rig.worker.run_once(at(1, 2)).await.unwrap());
    assert_eq!(
        rig.fake.backup(stuck.id).unwrap().status,
        BackupStatus::Failed
    );
    assert_eq!(rig.fake.temp_count(), 0);
}

#[tokio::test]
async fn a_long_backup_keeps_renewing_its_lease_while_the_archiver_runs() {
    let mut rig = rig();
    rig.worker = BackupWorker::new(rig.fake.repository(), rig.fake.archiver(), rig.fake.files())
        .with_heartbeat(std::time::Duration::from_millis(20));
    rig.fake
        .set_archive_delay(std::time::Duration::from_millis(250));
    rig.service.trigger_manual(&rig.admin).await.unwrap();

    assert!(rig.worker.run_once(at(2, 0)).await.unwrap());

    let renewals = rig.fake.lease_renewals();
    assert!(renewals.len() >= 3, "renewed {} times", renewals.len());
    let first_lease = at(2, 0) + Duration::seconds(BACKUP_LEASE_SECONDS);
    assert!(renewals.iter().all(|lease| *lease > first_lease));
    assert!(renewals.windows(2).all(|pair| pair[0] < pair[1]));
    assert_eq!(
        rig.fake.backups()[0].status,
        BackupStatus::Succeeded,
        "{:?}",
        rig.fake.backups()[0]
    );
}

#[tokio::test]
async fn finished_at_is_the_finishing_time_not_the_claim_time() {
    let mut rig = rig();
    rig.worker = BackupWorker::new(rig.fake.repository(), rig.fake.archiver(), rig.fake.files())
        .with_clock(|| at(2, 5));
    rig.service.trigger_manual(&rig.admin).await.unwrap();
    assert!(rig.worker.run_once(at(2, 0)).await.unwrap());
    let backup = &rig.fake.backups()[0];
    assert_eq!(backup.started_at, Some(at(2, 0)));
    assert_eq!(backup.finished_at, Some(at(2, 5)));

    rig.fake
        .fail_next_archive(ErrorCode::InternalUnexpected.into());
    // A second manual backup that fails also gets the finishing time.
    rig.service.trigger_manual(&rig.admin).await.unwrap();
    assert!(rig.worker.run_once(at(3, 0)).await.unwrap());
    let failed = rig
        .fake
        .backups()
        .into_iter()
        .find(|b| b.status == BackupStatus::Failed)
        .unwrap();
    assert_eq!(failed.finished_at, Some(at(2, 5)));
}

#[tokio::test]
async fn saving_the_same_schedule_after_a_claim_keeps_the_advanced_next_run() {
    let rig = rig();
    rig.fake.set_settings(enabled_schedule(7), Some(at(2, 6)));
    assert!(rig.worker.run_once(at(2, 7)).await.unwrap());
    assert_eq!(rig.fake.current_settings().next_run_at, Some(at(3, 6)));

    rig.service
        .update_settings(&rig.admin, &input(true, 7), at(2, 8))
        .await
        .unwrap();

    assert_eq!(rig.fake.current_settings().next_run_at, Some(at(3, 6)));
}

#[tokio::test]
async fn a_backup_that_exceeds_the_maximum_duration_fails_and_leaves_no_temp_file() {
    let mut rig = rig();
    rig.worker = BackupWorker::new(rig.fake.repository(), rig.fake.archiver(), rig.fake.files())
        .with_timeout(std::time::Duration::from_millis(50));
    rig.fake
        .set_archive_delay(std::time::Duration::from_secs(3600));
    rig.service.trigger_manual(&rig.admin).await.unwrap();

    assert!(rig.worker.run_once(at(2, 0)).await.unwrap());

    let backup = &rig.fake.backups()[0];
    assert_eq!(backup.status, BackupStatus::Failed);
    assert!(backup.error.as_deref().unwrap().contains("timed out"));
    assert_eq!(rig.fake.temp_count(), 0);
    // The slot is free again for the next backup.
    assert!(rig.service.trigger_manual(&rig.admin).await.is_ok());
}

#[tokio::test]
async fn rotation_continues_past_a_file_that_cannot_be_removed() {
    let rig = rig();
    let oldest = rig
        .fake
        .seed(BackupKind::Scheduled, BackupStatus::Succeeded, at(1, 6));
    let stuck = rig
        .fake
        .seed(BackupKind::Scheduled, BackupStatus::Succeeded, at(2, 6));
    let newer = rig
        .fake
        .seed(BackupKind::Scheduled, BackupStatus::Succeeded, at(3, 6));
    rig.fake.fail_removing(stuck.file_name.as_deref().unwrap());
    rig.fake.set_settings(enabled_schedule(1), Some(at(4, 6)));

    assert!(rig.worker.run_once(at(4, 7)).await.unwrap());

    assert!(
        rig.fake.backup(stuck.id).is_some(),
        "row kept with its file"
    );
    assert!(rig.fake.has_file(stuck.file_name.as_deref().unwrap()));
    for gone in [oldest, newer] {
        assert!(rig.fake.backup(gone.id).is_none(), "{gone:?}");
        assert!(!rig.fake.has_file(gone.file_name.as_deref().unwrap()));
    }
}

mod postgres {
    use std::sync::Arc;

    use chrono::{DateTime, Duration, Utc};
    use facturas_backend::application::ports::BackupRepository;
    use facturas_backend::domain::backup::{BackupKind, BackupStatus};
    use facturas_backend::domain::error::ErrorCode;
    use facturas_backend::infrastructure::postgres::backups::PgBackupRepository;
    use facturas_backend::infrastructure::postgres::{connect, migrate};

    use super::{at, code, enabled_schedule};

    const TEST_DATABASE_URL: &str = "TEST_DATABASE_URL";

    /// A fresh, migrated database so the one-active-backup rule never meets
    /// another test's rows. Dropped by the caller.
    async fn fresh_database() -> Option<(sqlx::PgPool, sqlx::PgPool, String)> {
        let Ok(url) = std::env::var(TEST_DATABASE_URL) else {
            eprintln!("skipping Postgres backup test: {TEST_DATABASE_URL} is not set");
            return None;
        };
        let admin = connect(&url, 2).await.expect("test database");
        let name = format!("backups_{}", uuid::Uuid::new_v4().simple());
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!("CREATE DATABASE {name}")))
            .execute(&admin)
            .await
            .expect("create database");
        let (base, _) = url.rsplit_once('/').expect("database url");
        let pool = connect(&format!("{base}/{name}"), 4)
            .await
            .expect("fresh database");
        migrate(&pool).await.expect("migrations");
        Some((admin, pool, name))
    }

    async fn drop_database(admin: sqlx::PgPool, pool: sqlx::PgPool, name: &str) {
        pool.close().await;
        sqlx::raw_sql(sqlx::AssertSqlSafe(format!(
            "DROP DATABASE {name} WITH (FORCE)"
        )))
        .execute(&admin)
        .await
        .expect("drop database");
    }

    fn lease(from: DateTime<Utc>) -> DateTime<Utc> {
        from + Duration::hours(1)
    }

    #[tokio::test]
    async fn settings_queue_lease_and_the_single_active_rule() {
        let Some((admin, pool, name)) = fresh_database().await else {
            return;
        };
        let user_id: i64 = sqlx::query_scalar(
            "INSERT INTO users (username, display_name, password_hash, role) \
             VALUES ('boss', 'Boss', 'x', 'admin') RETURNING id",
        )
        .fetch_one(&pool)
        .await
        .unwrap();
        let repo = Arc::new(PgBackupRepository::new(pool.clone()));

        // Defaults come from the migration.
        let defaults = repo.settings().await.unwrap();
        assert!(!defaults.schedule.enabled);
        assert_eq!(defaults.schedule.retention, 7);
        assert_eq!(defaults.schedule.timezone.name(), "America/Caracas");
        assert_eq!(defaults.next_run_at, None);
        assert!(
            repo.claim_scheduled(at(10, 0), lease(at(10, 0)))
                .await
                .unwrap()
                .is_none()
        );

        // Settings round trip, weekly and monthly variants included.
        let weekly = facturas_backend::domain::backup::BackupScheduleInput {
            enabled: true,
            frequency: "weekly".into(),
            weekday: Some("friday".into()),
            day_of_month: None,
            time: "23:30".into(),
            timezone: "America/New_York".into(),
            retention: 30,
        }
        .prepare()
        .unwrap();
        let saved = repo.save_settings(&weekly, Some(at(5, 6))).await.unwrap();
        assert_eq!(saved.schedule, weekly);
        assert_eq!(repo.settings().await.unwrap().next_run_at, Some(at(5, 6)));
        let monthly = facturas_backend::domain::backup::BackupScheduleInput {
            frequency: "monthly".into(),
            weekday: None,
            day_of_month: Some(28),
            ..facturas_backend::domain::backup::BackupScheduleInput {
                enabled: true,
                frequency: String::new(),
                weekday: None,
                day_of_month: None,
                time: "02:00".into(),
                timezone: "UTC".into(),
                retention: 7,
            }
        }
        .prepare()
        .unwrap();
        assert_eq!(
            repo.save_settings(&monthly, None).await.unwrap().schedule,
            monthly
        );

        // Not due yet: nothing is claimed.
        let schedule = enabled_schedule(7);
        repo.save_settings(&schedule, Some(at(10, 6)))
            .await
            .unwrap();
        assert!(
            repo.claim_scheduled(at(10, 5), lease(at(10, 5)))
                .await
                .unwrap()
                .is_none()
        );

        // Due after several missed days: one running scheduled backup, and the
        // next run is computed from now.
        let now = at(14, 12);
        let claimed = repo
            .claim_scheduled(now, lease(now))
            .await
            .unwrap()
            .expect("due run");
        assert_eq!(claimed.kind, BackupKind::Scheduled);
        assert_eq!(claimed.status, BackupStatus::Running);
        assert_eq!(repo.settings().await.unwrap().next_run_at, Some(at(15, 6)));
        assert!(
            repo.claim_scheduled(now, lease(now))
                .await
                .unwrap()
                .is_none()
        );

        // A running backup blocks manual triggers (409).
        assert_eq!(
            code(repo.enqueue_manual(user_id).await),
            ErrorCode::BackupAlreadyRunning
        );
        assert!(!repo.delete(claimed.id).await.unwrap());
        assert!(
            repo.mark_succeeded(claimed.id, "a.tar.gz", 10, "ff", now)
                .await
                .unwrap()
        );
        // Fenced: a second completion is a no-op.
        assert!(
            !repo
                .mark_succeeded(claimed.id, "b.tar.gz", 10, "ff", now)
                .await
                .unwrap()
        );
        assert!(!repo.mark_failed(claimed.id, "late", now).await.unwrap());
        let done = repo.find(claimed.id).await.unwrap().unwrap();
        assert_eq!(done.status, BackupStatus::Succeeded);
        assert_eq!(done.file_name.as_deref(), Some("a.tar.gz"));
        assert_eq!(done.size_bytes, Some(10));

        // Concurrent manual triggers: exactly one is queued.
        let (a, b) = tokio::join!(repo.enqueue_manual(user_id), repo.enqueue_manual(user_id));
        assert_eq!(a.is_ok() as u8 + b.is_ok() as u8, 1);
        let pending = a.or(b).unwrap();
        assert_eq!(pending.status, BackupStatus::Pending);
        assert_eq!(pending.created_by, Some(user_id));

        // While one is pending, a due scheduled run waits and stays due.
        repo.save_settings(&schedule, Some(at(15, 6)))
            .await
            .unwrap();
        let later = at(16, 0);
        assert!(
            repo.claim_scheduled(later, lease(later))
                .await
                .unwrap()
                .is_none()
        );
        assert_eq!(repo.settings().await.unwrap().next_run_at, Some(at(15, 6)));

        // The pending one is claimed, then its stale lease expires.
        let running = repo
            .claim_manual(later, later - Duration::minutes(1))
            .await
            .unwrap()
            .expect("pending backup");
        assert_eq!(running.id, pending.id);
        assert_eq!(running.status, BackupStatus::Running);
        assert!(
            repo.claim_manual(later, lease(later))
                .await
                .unwrap()
                .is_none()
        );
        // Renewing the lease keeps it from being expired; only running
        // backups can be renewed.
        assert!(repo.renew_lease(running.id, lease(later)).await.unwrap());
        assert!(repo.expire_stale(later).await.unwrap().is_empty());
        assert!(!repo.renew_lease(claimed.id, lease(later)).await.unwrap());
        assert!(
            repo.renew_lease(running.id, later - Duration::minutes(1))
                .await
                .unwrap()
        );
        assert_eq!(repo.expire_stale(later).await.unwrap(), vec![pending.id]);
        let failed = repo.find(pending.id).await.unwrap().unwrap();
        assert_eq!(failed.status, BackupStatus::Failed);
        assert!(failed.error.is_some());

        // History is newest first and finished rows can be deleted.
        let ids: Vec<i64> = repo.list().await.unwrap().iter().map(|b| b.id).collect();
        assert_eq!(ids, vec![pending.id, claimed.id]);
        assert!(repo.delete(pending.id).await.unwrap());
        assert!(repo.find(pending.id).await.unwrap().is_none());
        assert!(!repo.delete(pending.id).await.unwrap());

        // Deleting the user keeps the backup and clears its author.
        let queued = repo.enqueue_manual(user_id).await.unwrap();
        sqlx::query("DELETE FROM users WHERE id = $1")
            .bind(user_id)
            .execute(&pool)
            .await
            .unwrap();
        assert_eq!(
            repo.find(queued.id).await.unwrap().unwrap().created_by,
            None
        );

        drop_database(admin, pool, &name).await;
    }

    #[tokio::test]
    async fn saving_an_identical_schedule_after_a_claim_leaves_next_run_in_the_future() {
        let Some((admin, pool, name)) = fresh_database().await else {
            return;
        };
        let repo = PgBackupRepository::new(pool.clone());
        let schedule = enabled_schedule(7);
        repo.save_settings(&schedule, Some(at(10, 6)))
            .await
            .unwrap();
        let now = at(14, 12);
        repo.claim_scheduled(now, lease(now))
            .await
            .unwrap()
            .expect("due run");
        assert_eq!(repo.settings().await.unwrap().next_run_at, Some(at(15, 6)));

        let saved = repo.update_schedule(&schedule, now).await.unwrap();
        assert_eq!(saved.next_run_at, Some(at(15, 6)));

        // Enabling from disabled, a timing change and disabling keep their rules.
        let disabled = facturas_backend::domain::backup::BackupSchedule {
            enabled: false,
            ..schedule
        };
        assert_eq!(
            repo.update_schedule(&disabled, now)
                .await
                .unwrap()
                .next_run_at,
            None
        );
        assert_eq!(
            repo.update_schedule(&schedule, now)
                .await
                .unwrap()
                .next_run_at,
            Some(at(15, 6))
        );
        drop_database(admin, pool, &name).await;
    }
}
