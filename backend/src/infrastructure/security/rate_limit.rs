use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::application::ports::{RateLimiter, RatePolicy, RateScope};

const PRUNE_THRESHOLD: usize = 4096;
const MAX_ENTRIES: usize = 10_000;
const EVICTION_BATCH: usize = MAX_ENTRIES / 10;

struct Window {
    started: Instant,
    failures: u32,
}

pub struct InMemoryRateLimiter {
    policies: HashMap<RateScope, RatePolicy>,
    windows: Mutex<HashMap<(RateScope, String), Window>>,
}

impl Default for InMemoryRateLimiter {
    fn default() -> Self {
        Self::new(&RateScope::ALL.map(|scope| (scope, scope.default_policy())))
    }
}

impl InMemoryRateLimiter {
    pub fn new(policies: &[(RateScope, RatePolicy)]) -> Self {
        Self {
            policies: policies.iter().copied().collect(),
            windows: Mutex::new(HashMap::new()),
        }
    }

    fn policy(&self, scope: RateScope) -> RatePolicy {
        self.policies
            .get(&scope)
            .copied()
            .unwrap_or_else(|| scope.default_policy())
    }

    fn check_at(&self, scope: RateScope, key: &str, now: Instant) -> Result<(), Duration> {
        let policy = self.policy(scope);
        let windows = self.windows.lock().unwrap_or_else(|p| p.into_inner());
        match windows.get(&(scope, key.to_string())) {
            Some(window)
                if now.duration_since(window.started) < policy.window
                    && window.failures >= policy.max_failures =>
            {
                Err(policy.window - now.duration_since(window.started))
            }
            _ => Ok(()),
        }
    }

    fn record_failure_at(&self, scope: RateScope, key: &str, now: Instant) {
        let policy = self.policy(scope);
        let mut windows = self.windows.lock().unwrap_or_else(|p| p.into_inner());
        if windows.len() >= PRUNE_THRESHOLD {
            windows.retain(|(entry_scope, _), window| {
                now.duration_since(window.started) < self.policy(*entry_scope).window
            });
        }
        if windows.len() >= MAX_ENTRIES {
            let mut by_expiry: Vec<_> = windows
                .iter()
                .map(|(entry, window)| {
                    (window.started + self.policy(entry.0).window, entry.clone())
                })
                .collect();
            by_expiry.sort_by_key(|(expiry, _)| *expiry);
            for (_, entry) in by_expiry.into_iter().take(EVICTION_BATCH) {
                windows.remove(&entry);
            }
        }
        let window = windows.entry((scope, key.to_string())).or_insert(Window {
            started: now,
            failures: 0,
        });
        if now.duration_since(window.started) >= policy.window {
            window.started = now;
            window.failures = 0;
        }
        window.failures = window.failures.saturating_add(1);
    }
}

impl RateLimiter for InMemoryRateLimiter {
    fn check(&self, scope: RateScope, key: &str) -> Result<(), Duration> {
        self.check_at(scope, key, Instant::now())
    }

    fn record_failure(&self, scope: RateScope, key: &str) {
        self.record_failure_at(scope, key, Instant::now());
    }

    fn reset(&self, scope: RateScope, key: &str) {
        self.windows
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(&(scope, key.to_string()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limiter() -> InMemoryRateLimiter {
        InMemoryRateLimiter::new(&[(
            RateScope::Login,
            RatePolicy {
                max_failures: 2,
                window: Duration::from_secs(60),
            },
        )])
    }

    #[test]
    fn blocks_after_the_allowed_failures_until_the_window_ends() {
        let limiter = limiter();
        let start = Instant::now();
        limiter.record_failure_at(RateScope::Login, "a", start);
        assert!(limiter.check_at(RateScope::Login, "a", start).is_ok());
        limiter.record_failure_at(RateScope::Login, "a", start);
        let retry = limiter
            .check_at(RateScope::Login, "a", start + Duration::from_secs(10))
            .unwrap_err();
        assert_eq!(retry, Duration::from_secs(50));
        assert!(
            limiter
                .check_at(RateScope::Login, "a", start + Duration::from_secs(60))
                .is_ok()
        );
    }

    #[test]
    fn keys_and_scopes_are_independent_and_reset_clears() {
        let limiter = limiter();
        let now = Instant::now();
        limiter.record_failure_at(RateScope::Login, "a", now);
        limiter.record_failure_at(RateScope::Login, "a", now);
        assert!(limiter.check_at(RateScope::Login, "b", now).is_ok());
        assert!(limiter.check_at(RateScope::Refresh, "a", now).is_ok());
        limiter.reset(RateScope::Login, "a");
        assert!(limiter.check_at(RateScope::Login, "a", now).is_ok());
    }

    #[test]
    fn an_expired_window_restarts_the_count() {
        let limiter = limiter();
        let start = Instant::now();
        limiter.record_failure_at(RateScope::Login, "a", start);
        let later = start + Duration::from_secs(61);
        limiter.record_failure_at(RateScope::Login, "a", later);
        assert!(limiter.check_at(RateScope::Login, "a", later).is_ok());
    }

    #[test]
    fn the_map_never_grows_past_its_cap() {
        let limiter = limiter();
        let start = Instant::now();
        for index in 0..(MAX_ENTRIES + 2_000) {
            let now = start + Duration::from_millis(index as u64);
            limiter.record_failure_at(RateScope::Login, &format!("key-{index}"), now);
        }
        let len = limiter.windows.lock().unwrap().len();
        assert!(len <= MAX_ENTRIES, "{len}");
        let newest = format!("key-{}", MAX_ENTRIES + 1_999);
        assert!(
            limiter
                .windows
                .lock()
                .unwrap()
                .contains_key(&(RateScope::Login, newest))
        );
    }
}
