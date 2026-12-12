//! The one place CPU-heavy work leaves the async worker threads.
//!
//! Password hashing (Argon2, 50 to 200 ms) and PDF rendering are plain
//! synchronous ports; run directly in a handler they would stall every other
//! request on the worker. Every call site goes through [`run`] (or the
//! password helpers below) instead of repeating `spawn_blocking`.

use std::sync::Arc;

use crate::domain::error::{DomainResult, Failure};

use super::ports::PasswordHasher;

/// Bounds how many tasks of one kind occupy the blocking pool at once.
#[derive(Clone)]
pub struct Limiter {
    permits: Arc<tokio::sync::Semaphore>,
}

impl Limiter {
    pub fn new(permits: usize) -> Self {
        Self {
            permits: Arc::new(tokio::sync::Semaphore::new(permits)),
        }
    }

    /// Permits not held right now.
    pub fn available(&self) -> usize {
        self.permits.available_permits()
    }

    pub async fn run<T, F>(&self, work: F) -> DomainResult<T>
    where
        T: Send + 'static,
        F: FnOnce() -> T + Send + 'static,
    {
        // Waiting is asynchronous. The permit then moves into the closure, so
        // the bound holds even if the caller is dropped while the work runs.
        let permit = self
            .permits
            .clone()
            .acquire_owned()
            .await
            .map_err(|_| Failure::internal("blocking limiter closed"))?;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work()
        })
        .await
        .map_err(describe)
    }
}

fn describe(error: tokio::task::JoinError) -> Failure {
    Failure::internal(if error.is_panic() {
        "blocking task panicked"
    } else {
        "blocking task cancelled"
    })
}

pub fn password_permit_count() -> usize {
    std::thread::available_parallelism()
        .map_or(2, |n| n.get())
        .max(2)
}

/// One process-wide pool for password work, so a burst of sign-ins cannot
/// hold unbounded Argon2 memory or fill the blocking pool.
pub fn passwords() -> &'static Limiter {
    static L: std::sync::LazyLock<Limiter> =
        std::sync::LazyLock::new(|| Limiter::new(password_permit_count()));
    &L
}

/// Its own pool for PDF rendering, so downloads and sign-ins never starve
/// each other.
pub fn renderings() -> &'static Limiter {
    static L: std::sync::LazyLock<Limiter> =
        std::sync::LazyLock::new(|| Limiter::new(password_permit_count()));
    &L
}

pub async fn render<T, F>(work: F) -> DomainResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    renderings().run(work).await
}

pub async fn hash_password_with(
    limiter: &Limiter,
    hasher: &Arc<dyn PasswordHasher>,
    password: &str,
) -> DomainResult<String> {
    let hasher = hasher.clone();
    let password = password.to_owned();
    limiter.run(move || hasher.hash(&password)).await?
}

pub async fn verify_password_with(
    limiter: &Limiter,
    hasher: &Arc<dyn PasswordHasher>,
    password: &str,
    hash: &str,
) -> DomainResult<bool> {
    let hasher = hasher.clone();
    let password = password.to_owned();
    let hash = hash.to_owned();
    limiter.run(move || hasher.verify(&password, &hash)).await
}

/// Hashes `password` off the async workers.
pub async fn hash_password(
    hasher: &Arc<dyn PasswordHasher>,
    password: &str,
) -> DomainResult<String> {
    hash_password_with(passwords(), hasher, password).await
}

/// Checks `password` against `hash` off the async workers. `Err` means the
/// check itself failed (panic, cancellation), never "wrong password".
pub async fn verify_password(
    hasher: &Arc<dyn PasswordHasher>,
    password: &str,
    hash: &str,
) -> DomainResult<bool> {
    verify_password_with(passwords(), hasher, password, hash).await
}
