use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use chrono::{DateTime, TimeZone, Utc};
use facturas_backend::application::backups::{BackupService, BackupWorker};
use facturas_backend::application::maintenance::{
    CHALLENGE_RETENTION, MAX_BATCHES, MaintenanceService, PURGE_BATCH, SESSION_RETENTION,
};
use facturas_backend::application::ports::{Clock, ExportQueue, MaintenanceStore};
use facturas_backend::domain::backup::BackupStatus;
use facturas_backend::domain::error::DomainResult;
use facturas_backend::domain::invoice::InvoiceDirection::Issued;
use facturas_backend::domain::user::Role;
use facturas_backend::infrastructure::backup::queue::{BackupNotifyQueue, spawn_backup_worker};
use facturas_backend::infrastructure::export::queue::{NotifyQueue, spawn_worker};

use crate::fakes::{FakeBackups, Memory};
use facturas_backend::infrastructure::maintenance::spawn_purge_worker_every;

struct FixedClock(DateTime<Utc>);

impl Clock for FixedClock {
    fn now(&self) -> DateTime<Utc> {
        self.0
    }
}

/// A store holding `sessions` / `challenges` dead rows, deleting at most
/// `limit` per call and remembering how it was asked.
struct CountingStore {
    sessions: Mutex<u64>,
    challenges: Mutex<u64>,
    calls: Mutex<Vec<(&'static str, DateTime<Utc>, i64)>>,
}

impl CountingStore {
    fn new(sessions: u64, challenges: u64) -> Arc<Self> {
        Arc::new(Self {
            sessions: Mutex::new(sessions),
            challenges: Mutex::new(challenges),
            calls: Mutex::new(Vec::new()),
        })
    }
}

fn take(rows: &Mutex<u64>, limit: i64) -> u64 {
    let mut rows = rows.lock().unwrap();
    let taken = (*rows).min(limit.unsigned_abs());
    *rows -= taken;
    taken
}

#[async_trait]
impl MaintenanceStore for CountingStore {
    async fn purge_sessions(&self, cutoff: DateTime<Utc>, limit: i64) -> DomainResult<u64> {
        self.calls.lock().unwrap().push(("sessions", cutoff, limit));
        Ok(take(&self.sessions, limit))
    }

    async fn purge_challenges(&self, cutoff: DateTime<Utc>, limit: i64) -> DomainResult<u64> {
        self.calls
            .lock()
            .unwrap()
            .push(("challenges", cutoff, limit));
        Ok(take(&self.challenges, limit))
    }
}

fn now() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 12, 12, 0, 0).unwrap()
}

fn service(store: &Arc<CountingStore>) -> MaintenanceService {
    MaintenanceService::new(store.clone(), Arc::new(FixedClock(now())))
}

#[tokio::test]
async fn the_purge_uses_the_retention_cutoffs_and_batches_until_a_short_batch() {
    let store = CountingStore::new(2500, 3);
    let summary = service(&store).purge_once().await.unwrap();
    assert_eq!((summary.sessions, summary.challenges), (2500, 3));
    let calls = store.calls.lock().unwrap().clone();
    // 1000, 1000, 500 for sessions; one call for challenges.
    assert_eq!(calls.len(), 4);
    for (table, cutoff, limit) in calls {
        assert_eq!(limit, PURGE_BATCH);
        match table {
            "sessions" => assert_eq!(cutoff, now() - SESSION_RETENTION),
            _ => assert_eq!(cutoff, now() - CHALLENGE_RETENTION),
        }
    }
}

#[tokio::test]
async fn one_purge_run_is_bounded_and_leaves_the_rest_for_the_next() {
    let per_run = PURGE_BATCH.unsigned_abs() * MAX_BATCHES as u64;
    let store = CountingStore::new(per_run + 5, 0);
    let summary = service(&store).purge_once().await.unwrap();
    assert_eq!(summary.sessions, per_run);
    assert_eq!(*store.sessions.lock().unwrap(), 5);
    assert_eq!(service(&store).purge_once().await.unwrap().sessions, 5);
}

#[tokio::test(start_paused = true)]
async fn the_purge_worker_waits_one_interval_before_its_first_cycle() {
    let store = CountingStore::new(0, 0);
    let interval = std::time::Duration::from_secs(3600);
    let handle = spawn_purge_worker_every(Arc::new(service(&store)), interval);
    tokio::time::sleep(interval - std::time::Duration::from_secs(1)).await;
    assert!(
        store.calls.lock().unwrap().is_empty(),
        "no purge at start-up"
    );
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    // One run: one call per table (nothing to delete).
    assert_eq!(store.calls.lock().unwrap().len(), 2);
    handle.abort();
}

/// A queue worker polling once an hour still runs its next cycle right after
/// it is woken: the real loop, the real notify queue, in-memory repositories.
#[tokio::test(start_paused = true)]
async fn the_export_worker_runs_its_next_cycle_promptly_after_a_wake_up() {
    let (w, first, second) = crate::export_world().await;
    let queue = Arc::new(NotifyQueue::default());
    let hour = std::time::Duration::from_secs(3600);
    let handle = spawn_worker(w.services.export_worker.clone(), queue.clone(), hour);
    // The first cycle finds nothing and the loop starts its hour of waiting.
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    let export = w
        .services
        .exports
        .request(&w.reader, w.owner.id, &[first, second], Issued, None)
        .await
        .unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(60)).await;
    assert!(
        w.memory.archive(export.id).is_none(),
        "not before the wake-up"
    );
    queue.wake();
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    assert!(w.memory.archive(export.id).is_some(), "right after it");
    handle.abort();
}

#[tokio::test(start_paused = true)]
async fn the_backup_worker_runs_its_next_cycle_promptly_after_a_wake_up() {
    let fake = FakeBackups::default();
    let memory = Memory::default();
    let admin = memory.add_user("admin", Role::Admin);
    let queue = Arc::new(BackupNotifyQueue::default());
    let service = BackupService::new(fake.repository(), fake.files(), queue.clone());
    let worker = Arc::new(BackupWorker::new(
        fake.repository(),
        fake.archiver(),
        fake.files(),
    ));
    let hour = std::time::Duration::from_secs(3600);
    let handle = spawn_backup_worker(worker, queue, hour);
    tokio::time::sleep(std::time::Duration::from_secs(1)).await;
    // `trigger_manual` queues the backup and wakes the loop through the queue.
    let queued = service.trigger_manual(&admin).await.unwrap();
    tokio::time::sleep(std::time::Duration::from_secs(5)).await;
    let done = fake.backup(queued.id).unwrap();
    assert_eq!(done.status, BackupStatus::Succeeded);
    handle.abort();
}
