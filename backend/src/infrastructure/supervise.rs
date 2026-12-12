//! Supervision of the background loops. Every loop of the process runs each
//! of its cycles through [`run_isolated`], so a panic in one cycle is logged
//! and the loop carries on with the next one instead of dying silently.

use std::future::Future;

use tokio::task::{AbortHandle, JoinHandle};

/// Aborts the cycle task when the loop that awaits it is dropped or aborted,
/// so a cycle never outlives its loop (and drops what it holds: connections,
/// locks).
struct AbortOnDrop(AbortHandle);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Runs one cycle on a task of its own and waits for it. `None` means the
/// cycle crashed (it is logged as an error with `name`). The caller awaits
/// the cycle, so two cycles of one loop never overlap.
pub async fn run_isolated<T, F>(name: &str, cycle: F) -> Option<T>
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    let handle = tokio::spawn(cycle);
    let _abort = AbortOnDrop(handle.abort_handle());
    match handle.await {
        Ok(value) => Some(value),
        Err(error) => {
            tracing::error!(%error, "{name} cycle crashed; the loop goes on with the next one");
            None
        }
    }
}

/// Spawns a loop that runs `cycle` isolated, then waits for `pause` (a fixed
/// sleep, a sleep cut short by a wake-up...) before the next cycle. A cycle
/// that crashes is followed by the same pause, so a crashing cycle never
/// makes the loop spin.
pub fn spawn_loop<C, CF, P, PF>(name: &'static str, cycle: C, pause: P) -> JoinHandle<()>
where
    C: FnMut() -> CF + Send + 'static,
    CF: Future<Output = ()> + Send + 'static,
    P: FnMut() -> PF + Send + 'static,
    PF: Future<Output = ()> + Send + 'static,
{
    spawn(name, false, cycle, pause)
}

/// Like [`spawn_loop`], but waits one `pause` before the very first cycle, for
/// work that must not run the moment the process starts.
pub fn spawn_loop_pause_first<C, CF, P, PF>(
    name: &'static str,
    cycle: C,
    pause: P,
) -> JoinHandle<()>
where
    C: FnMut() -> CF + Send + 'static,
    CF: Future<Output = ()> + Send + 'static,
    P: FnMut() -> PF + Send + 'static,
    PF: Future<Output = ()> + Send + 'static,
{
    spawn(name, true, cycle, pause)
}

fn spawn<C, CF, P, PF>(
    name: &'static str,
    pause_first: bool,
    mut cycle: C,
    mut pause: P,
) -> JoinHandle<()>
where
    C: FnMut() -> CF + Send + 'static,
    CF: Future<Output = ()> + Send + 'static,
    P: FnMut() -> PF + Send + 'static,
    PF: Future<Output = ()> + Send + 'static,
{
    tokio::spawn(async move {
        if pause_first {
            pause().await;
        }
        loop {
            run_isolated(name, cycle()).await;
            pause().await;
        }
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    use super::spawn_loop;

    const PERIOD: Duration = Duration::from_secs(10);

    #[tokio::test(start_paused = true)]
    async fn a_panicking_cycle_does_not_stop_the_loop() {
        let runs = Arc::new(AtomicUsize::new(0));
        let counter = runs.clone();
        let handle = spawn_loop(
            "test",
            move || {
                let counter = counter.clone();
                async move {
                    if counter.fetch_add(1, Ordering::SeqCst) == 0 {
                        panic!("odd data");
                    }
                }
            },
            || tokio::time::sleep(PERIOD),
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(runs.load(Ordering::SeqCst), 1, "the first cycle ran");
        // The crash does not make the loop spin: the next cycle waits its pause.
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(runs.load(Ordering::SeqCst), 1);
        tokio::time::sleep(Duration::from_secs(5)).await;
        assert_eq!(runs.load(Ordering::SeqCst), 2, "the next cycle ran");
        tokio::time::sleep(PERIOD).await;
        assert_eq!(runs.load(Ordering::SeqCst), 3);
        handle.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn two_cycles_of_one_loop_never_overlap() {
        let running = Arc::new(AtomicUsize::new(0));
        let highest = Arc::new(AtomicUsize::new(0));
        let started = Arc::new(AtomicUsize::new(0));
        let (r, h, s) = (running.clone(), highest.clone(), started.clone());
        let handle = spawn_loop(
            "test",
            move || {
                let (r, h, s) = (r.clone(), h.clone(), s.clone());
                async move {
                    s.fetch_add(1, Ordering::SeqCst);
                    h.fetch_max(r.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                    // Longer than the pause: an overlapping loop would start another.
                    tokio::time::sleep(Duration::from_secs(25)).await;
                    r.fetch_sub(1, Ordering::SeqCst);
                }
            },
            || tokio::time::sleep(PERIOD),
        );
        tokio::time::sleep(Duration::from_secs(100)).await;
        assert_eq!(highest.load(Ordering::SeqCst), 1);
        // Cycles start at 0, 35 and 70 seconds.
        assert_eq!(started.load(Ordering::SeqCst), 3);
        handle.abort();
    }

    #[tokio::test(start_paused = true)]
    async fn stopping_the_loop_drops_the_running_cycle() {
        struct Dropped(Arc<AtomicBool>);
        impl Drop for Dropped {
            fn drop(&mut self) {
                self.0.store(true, Ordering::SeqCst);
            }
        }
        let dropped = Arc::new(AtomicBool::new(false));
        let flag = dropped.clone();
        let handle = spawn_loop(
            "test",
            move || {
                let guard = Dropped(flag.clone());
                async move {
                    let _guard = guard;
                    std::future::pending::<()>().await;
                }
            },
            || tokio::time::sleep(PERIOD),
        );
        tokio::time::sleep(Duration::from_secs(1)).await;
        handle.abort();
        let _ = handle.await;
        tokio::task::yield_now().await;
        assert!(dropped.load(Ordering::SeqCst));
    }
}
