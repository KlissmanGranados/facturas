//! The loop that wakes the recurring invoice generator. Templates live in
//! PostgreSQL; the loop polls (like the backup scheduler) and drains every
//! template that is due before sleeping.

use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use tokio::task::JoinHandle;

use crate::application::recurring_generator::RecurringGenerator;
use crate::infrastructure::supervise::spawn_loop;

/// Due templates are noticed at least this often.
pub const POLL_INTERVAL: Duration = Duration::from_secs(60);

pub fn spawn_recurring_worker(
    generator: Arc<RecurringGenerator>,
    poll: Duration,
) -> JoinHandle<()> {
    spawn_loop(
        "recurring invoice worker",
        move || {
            let generator = generator.clone();
            async move {
                loop {
                    match generator.run_once(Utc::now()).await {
                        Ok(true) => continue,
                        Ok(false) => break,
                        Err(failure) => {
                            tracing::warn!(code = %failure.code, detail = ?failure.detail, "recurring invoice queue unavailable");
                            break;
                        }
                    }
                }
            }
        },
        move || tokio::time::sleep(poll),
    )
}
