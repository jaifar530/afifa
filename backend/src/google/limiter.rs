// SPDX-License-Identifier: AGPL-3.0-or-later
//! In-memory token buckets that keep Afifa well below Google's Calendar quotas
//! (plan 2.2): `GOOGLE_RPM_PER_USER` per teacher and `GOOGLE_RPM_TOTAL` overall.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use uuid::Uuid;

#[derive(Debug, Clone)]
struct Bucket {
    tokens: f64,
    last: Instant,
}

impl Bucket {
    fn full(capacity: f64, now: Instant) -> Self {
        Self {
            tokens: capacity,
            last: now,
        }
    }

    fn refill(&mut self, capacity: f64, now: Instant) {
        let elapsed = now.saturating_duration_since(self.last).as_secs_f64();
        self.tokens = (self.tokens + elapsed * capacity / 60.0).min(capacity);
        self.last = now;
    }

    /// Time until one token is available.
    fn wait(&self, capacity: f64) -> Duration {
        let missing = (1.0 - self.tokens).max(0.0);
        Duration::from_secs_f64(missing * 60.0 / capacity)
    }
}

#[derive(Debug)]
pub struct RateLimiter {
    per_user: f64,
    total: f64,
    users: HashMap<Uuid, Bucket>,
    global: Bucket,
}

impl RateLimiter {
    pub fn new(per_user_per_minute: u32, total_per_minute: u32) -> Self {
        let now = Instant::now();
        let total = total_per_minute.max(1) as f64;
        Self {
            per_user: per_user_per_minute.max(1) as f64,
            total,
            users: HashMap::new(),
            global: Bucket::full(total, now),
        }
    }

    /// Take one call for `user`, or say how long to wait.
    pub fn try_take(&mut self, user: Uuid, now: Instant) -> Result<(), Duration> {
        let per_user = self.per_user;
        self.global.refill(self.total, now);
        let bucket = self
            .users
            .entry(user)
            .or_insert_with(|| Bucket::full(per_user, now));
        bucket.refill(per_user, now);
        if bucket.tokens < 1.0 {
            return Err(bucket.wait(per_user));
        }
        if self.global.tokens < 1.0 {
            return Err(self.global.wait(self.total));
        }
        bucket.tokens -= 1.0;
        self.global.tokens -= 1.0;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn per_user_limit_then_refill() {
        let mut l = RateLimiter::new(3, 1000);
        let t0 = Instant::now();
        let u = Uuid::new_v4();
        for _ in 0..3 {
            assert!(l.try_take(u, t0).is_ok());
        }
        let wait = l.try_take(u, t0).unwrap_err();
        assert!(wait.as_secs_f64() > 19.0 && wait.as_secs_f64() <= 20.0, "{wait:?}");
        // Another teacher is not affected.
        assert!(l.try_take(Uuid::new_v4(), t0).is_ok());
        // 20 s later one call is back.
        assert!(l.try_take(u, t0 + Duration::from_secs(20)).is_ok());
    }

    #[test]
    fn global_limit_applies_across_teachers() {
        let mut l = RateLimiter::new(100, 2);
        let t0 = Instant::now();
        assert!(l.try_take(Uuid::new_v4(), t0).is_ok());
        assert!(l.try_take(Uuid::new_v4(), t0).is_ok());
        assert!(l.try_take(Uuid::new_v4(), t0).is_err());
    }
}
