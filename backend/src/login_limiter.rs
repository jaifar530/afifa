// SPDX-License-Identifier: AGPL-3.0-or-later
//! Password sign-in attempt limits (AF-012).
//!
//! Password sign-in is for staff, at an unlisted page. To keep it from being a
//! brute-force target, failed attempts are counted in memory over a sliding
//! window. Sign-in answers `429 too_many_attempts` without checking the
//! password when either of these is over its limit:
//!
//! - failures from one client (30 per 15 min, any e-mail);
//! - failures from one client for one e-mail (10 per 15 min).
//!
//! Nothing blocks an e-mail address on its own: otherwise anyone who knows the
//! admin's address could keep the admin locked out from somewhere else. The
//! failures per e-mail are still counted, for a log warning only.
//!
//! Clients are keyed with [`crate::registration::rate_limit_key`] (an IPv6
//! client by its /64). A successful sign-in clears that client's count for the
//! e-mail. Expired entries are dropped by [`spawn_pruning`] once a minute.
//! Counts are per backend process and reset on restart.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::registration::{rate_limit_key, RegistrationLimiter};

/// Failed attempts allowed from one client for one e-mail address in the window.
pub const LOGIN_FAILURES_PER_CLIENT_EMAIL: usize = 10;
/// Failed attempts allowed from one client in the window.
pub const LOGIN_FAILURES_PER_IP: usize = 30;
/// Failures for one e-mail (from anywhere) above which a warning is logged.
pub const LOGIN_FAILURES_PER_EMAIL_WARN: usize = 50;
/// Window for every count.
pub const LOGIN_FAILURE_WINDOW: Duration = Duration::from_secs(15 * 60);
/// How often expired entries are dropped.
pub const PRUNE_INTERVAL: Duration = Duration::from_secs(60);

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

    /// Records a failure and returns the key's count in the window, this one included.
    pub fn record_at(&self, key: &str, now: Instant) -> usize {
        let mut hits = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        let list = hits.entry(key.to_string()).or_default();
        self.recent(list, now);
        list.push(now);
        list.len()
    }

    pub fn clear(&self, key: &str) {
        let mut hits = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        hits.remove(key);
    }

    /// Drops failures older than the window and keys left without any.
    pub fn prune_at(&self, now: Instant) {
        let mut hits = self.hits.lock().unwrap_or_else(|e| e.into_inner());
        hits.retain(|_, list| {
            list.retain(|t| now.saturating_duration_since(*t) < self.window);
            !list.is_empty()
        });
    }

    /// Number of keys held (for tests).
    pub fn len(&self) -> usize {
        self.hits.lock().unwrap_or_else(|e| e.into_inner()).len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// The counters password sign-in uses.
pub struct LoginLimiter {
    by_ip: FailureCounter,
    by_ip_email: FailureCounter,
    /// Logging only: never blocks.
    by_email: FailureCounter,
    email_warn_above: usize,
}

impl Default for LoginLimiter {
    fn default() -> Self {
        Self::new(
            LOGIN_FAILURES_PER_IP,
            LOGIN_FAILURES_PER_CLIENT_EMAIL,
            LOGIN_FAILURES_PER_EMAIL_WARN,
            LOGIN_FAILURE_WINDOW,
        )
    }
}

fn ip_key(ip: IpAddr) -> String {
    rate_limit_key(ip).to_string()
}

fn pair_key(ip: IpAddr, email: &str) -> String {
    format!("{}|{email}", ip_key(ip))
}

/// The part of an address after `@`, for logs (never the whole address).
pub fn email_domain(email: &str) -> &str {
    email.rsplit_once('@').map(|(_, d)| d).unwrap_or("")
}

impl LoginLimiter {
    pub fn new(per_ip: usize, per_ip_email: usize, email_warn_above: usize, window: Duration) -> Self {
        Self {
            by_ip: FailureCounter::new(per_ip, window),
            by_ip_email: FailureCounter::new(per_ip_email, window),
            // `max` is not used for blocking on this counter.
            by_email: FailureCounter::new(usize::MAX, window),
            email_warn_above,
        }
    }

    /// True when the client, or the client for this e-mail, has too many
    /// recent failures.
    pub fn blocked(&self, ip: IpAddr, email: &str) -> bool {
        self.blocked_at(ip, email, Instant::now())
    }

    pub fn blocked_at(&self, ip: IpAddr, email: &str, now: Instant) -> bool {
        self.by_ip.blocked_at(&ip_key(ip), now) || self.by_ip_email.blocked_at(&pair_key(ip, email), now)
    }

    pub fn record_failure(&self, ip: IpAddr, email: &str) {
        self.record_failure_at(ip, email, Instant::now());
    }

    pub fn record_failure_at(&self, ip: IpAddr, email: &str, now: Instant) {
        self.by_ip.record_at(&ip_key(ip), now);
        self.by_ip_email.record_at(&pair_key(ip, email), now);
        let for_email = self.by_email.record_at(email, now);
        if for_email == self.email_warn_above + 1 {
            tracing::warn!(
                domain = email_domain(email),
                failures = for_email,
                window_secs = LOGIN_FAILURE_WINDOW.as_secs(),
                "many failed password sign-ins for one account (not blocked per account)"
            );
        }
    }

    /// A successful sign-in clears this client's count for the e-mail.
    pub fn record_success(&self, ip: IpAddr, email: &str) {
        self.by_ip_email.clear(&pair_key(ip, email));
    }

    pub fn prune_at(&self, now: Instant) {
        self.by_ip.prune_at(now);
        self.by_ip_email.prune_at(now);
        self.by_email.prune_at(now);
    }

    /// Keys held by the three counters (for tests).
    pub fn key_counts(&self) -> (usize, usize, usize) {
        (self.by_ip.len(), self.by_ip_email.len(), self.by_email.len())
    }
}

/// Drops expired entries from both in-memory limiters every minute, so no
/// request has to scan them.
pub fn spawn_pruning(login: Arc<LoginLimiter>, registration: Arc<RegistrationLimiter>) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(PRUNE_INTERVAL);
        loop {
            interval.tick().await;
            let now = Instant::now();
            login.prune_at(now);
            registration.prune_at(now);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> IpAddr {
        s.parse().unwrap()
    }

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
    fn failures_for_one_email_from_many_clients_do_not_block_it() {
        let l = LoginLimiter::new(30, 10, 50, Duration::from_secs(900));
        let t0 = Instant::now();
        for i in 0..40 {
            l.record_failure_at(ip(&format!("198.51.100.{i}")), "admin@example.com", t0);
        }
        // A fresh client is not blocked for that e-mail.
        assert!(!l.blocked_at(ip("198.51.100.200"), "admin@example.com", t0));
    }

    #[test]
    fn a_client_is_blocked_per_email_and_overall() {
        let l = LoginLimiter::new(5, 2, 50, Duration::from_secs(60));
        let t0 = Instant::now();
        let a = ip("198.51.100.1");
        let b = ip("198.51.100.2");
        l.record_failure_at(a, "x@example.com", t0);
        l.record_failure_at(a, "x@example.com", t0);
        // Two failures for this pair: blocked for that e-mail only.
        assert!(l.blocked_at(a, "x@example.com", t0));
        assert!(!l.blocked_at(a, "y@example.com", t0));
        assert!(!l.blocked_at(b, "x@example.com", t0));
        // Success clears the pair but not the client count.
        l.record_success(a, "x@example.com");
        assert!(!l.blocked_at(a, "x@example.com", t0));
        for i in 0..3 {
            l.record_failure_at(a, &format!("u{i}@example.com"), t0);
        }
        // Five failures from `a` in total: blocked for any e-mail.
        assert!(l.blocked_at(a, "new@example.com", t0));
        assert!(!l.blocked_at(b, "new@example.com", t0));
    }

    #[test]
    fn ipv6_clients_share_their_64() {
        let l = LoginLimiter::new(3, 10, 50, Duration::from_secs(60));
        let t0 = Instant::now();
        for i in 1..=3 {
            l.record_failure_at(ip(&format!("2001:db8:1:2::{i:x}")), &format!("u{i}@example.com"), t0);
        }
        assert!(l.blocked_at(ip("2001:db8:1:2:ffff::1"), "z@example.com", t0));
        assert!(!l.blocked_at(ip("2001:db8:1:3::1"), "z@example.com", t0));
    }

    #[test]
    fn pruning_drops_only_expired_entries() {
        let l = LoginLimiter::new(30, 10, 50, Duration::from_secs(60));
        let t0 = Instant::now();
        l.record_failure_at(ip("198.51.100.1"), "a@example.com", t0);
        l.record_failure_at(ip("198.51.100.2"), "b@example.com", t0 + Duration::from_secs(50));
        assert_eq!(l.key_counts(), (2, 2, 2));
        l.prune_at(t0 + Duration::from_secs(70));
        assert_eq!(l.key_counts(), (1, 1, 1));
        l.prune_at(t0 + Duration::from_secs(200));
        assert_eq!(l.key_counts(), (0, 0, 0));
    }

    #[test]
    fn email_domain_never_returns_the_local_part() {
        assert_eq!(email_domain("admin@example.com"), "example.com");
        assert_eq!(email_domain("no-at-sign"), "");
    }

    #[test]
    fn defaults() {
        assert_eq!(LOGIN_FAILURES_PER_CLIENT_EMAIL, 10);
        assert_eq!(LOGIN_FAILURES_PER_IP, 30);
        assert_eq!(LOGIN_FAILURES_PER_EMAIL_WARN, 50);
        assert_eq!(LOGIN_FAILURE_WINDOW, Duration::from_secs(900));
        assert_eq!(PRUNE_INTERVAL, Duration::from_secs(60));
    }
}
