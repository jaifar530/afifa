// SPDX-License-Identifier: AGPL-3.0-or-later
//! Password sign-in attempt limits (AF-012).
//!
//! Password sign-in is for staff, at an unlisted page. To keep it from being a
//! brute-force target, failed attempts are counted in memory per client
//! address and per e-mail address over a sliding window. Once a key reaches its
//! limit, sign-in answers `429 too_many_attempts` without checking the
//! password, until old failures leave the window. A successful sign-in clears
//! the e-mail's count. Counts are per backend process and reset on restart.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Failed attempts allowed per e-mail address in the window.
pub const LOGIN_FAILURES_PER_EMAIL: usize = 10;
/// Failed attempts allowed per client address in the window.
pub const LOGIN_FAILURES_PER_IP: usize = 30;
/// Window for both counts.
pub const LOGIN_FAILURE_WINDOW: Duration = Duration::from_secs(15 * 60);

/// Above this many keys, stale keys are dropped on the next write.
const PRUNE_ABOVE: usize = 10_000;

/// Failures per key over a sliding window.
pub struct FailureCounter {
    max: usize,
    window: Duration,
    hits: Mutex<HashMap<String, Vec<Instant>>>,
}

impl FailureCounter {
    pub fn new(max: usize, window: Duration) -> Self {
        Self { max, window, hits: Mutex::new(HashMap::new()) }
    }

    fn recent(&self, list: &mut Vec<Instant>, now: Instant) {
        list.retain(|t| now.saturating_duration_since(*t) < self.window);
    }

    /// True when the key has reached its limit at `now`.
    pub fn blocked_at(&self, key: &str, now: Instant) -> bool {
        let mut hits = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        match hits.get_mut(key) {
            Some(list) => {
                self.recent(list, now);
                list.len() >= self.max
            }
            None => false,
        }
    }

    pub fn record_at(&self, key: &str, now: Instant) {
        let mut hits = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        if hits.len() > PRUNE_ABOVE {
            hits.retain(|_, list| {
                list.retain(|t| now.saturating_duration_since(*t) < self.window);
                !list.is_empty()
            });
        }
        let list = hits.entry(key.to_string()).or_default();
        self.recent(list, now);
        list.push(now);
    }

    pub fn clear(&self, key: &str) {
        let mut hits = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        hits.remove(key);
    }
}

/// The two counters password sign-in uses.
pub struct LoginLimiter {
    by_ip: FailureCounter,
    by_email: FailureCounter,
}

impl Default for LoginLimiter {
    fn default() -> Self {
        Self::new(LOGIN_FAILURES_PER_IP, LOGIN_FAILURES_PER_EMAIL, LOGIN_FAILURE_WINDOW)
    }
}

impl LoginLimiter {
    pub fn new(per_ip: usize, per_email: usize, window: Duration) -> Self {
        Self {
            by_ip: FailureCounter::new(per_ip, window),
            by_email: FailureCounter::new(per_email, window),
        }
    }

    /// True when either the address or the e-mail has too many recent failures.
    pub fn blocked(&self, ip: IpAddr, email: &str) -> bool {
        let now = Instant::now();
        self.by_ip.blocked_at(&ip.to_string(), now) || self.by_email.blocked_at(email, now)
    }

    pub fn record_failure(&self, ip: IpAddr, email: &str) {
        let now = Instant::now();
        self.by_ip.record_at(&ip.to_string(), now);
        self.by_email.record_at(email, now);
    }

    pub fn record_success(&self, email: &str) {
        self.by_email.clear(email);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counter_blocks_at_the_limit_and_forgets_after_the_window() {
        let c = FailureCounter::new(3, Duration::from_secs(60));
        let t0 = Instant::now();
        for i in 0..3 {
            assert!(!c.blocked_at("k", t0), "attempt {i}");
            c.record_at("k", t0);
        }
        assert!(c.blocked_at("k", t0));
        assert!(!c.blocked_at("other", t0));
        assert!(!c.blocked_at("k", t0 + Duration::from_secs(61)));
    }

    #[test]
    fn limiter_blocks_by_email_or_by_address() {
        let l = LoginLimiter::new(5, 2, Duration::from_secs(60));
        let a: IpAddr = "198.51.100.1".parse().unwrap();
        let b: IpAddr = "198.51.100.2".parse().unwrap();
        l.record_failure(a, "x@example.com");
        l.record_failure(b, "x@example.com");
        // Two failures for the e-mail from two addresses: the e-mail is blocked.
        assert!(l.blocked("198.51.100.3".parse().unwrap(), "x@example.com"));
        assert!(!l.blocked(a, "y@example.com"));
        // Success clears the e-mail but not the address count.
        l.record_success("x@example.com");
        assert!(!l.blocked(a, "x@example.com"));
        for i in 0..5 {
            l.record_failure(a, &format!("u{i}@example.com"));
        }
        assert!(l.blocked(a, "new@example.com"));
        assert!(!l.blocked(b, "new@example.com"));
    }

    #[test]
    fn defaults() {
        assert_eq!(LOGIN_FAILURES_PER_EMAIL, 10);
        assert_eq!(LOGIN_FAILURES_PER_IP, 30);
        assert_eq!(LOGIN_FAILURE_WINDOW, Duration::from_secs(900));
    }
}
