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

    /// Time until `need` tokens are available.
    fn wait(&self, capacity: f64, need: f64) -> Duration {
        let missing = (need - self.tokens).max(0.0);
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
        self.try_take_keeping(user, 0.0, now)
    }

    /// Take one call for `user` only while `keep` calls stay in her bucket
    /// (and in the global one) afterwards, or say how long to wait. AF-035
    /// fix pass 1 (review 3): the Meet attendance reader leaves a share of
    /// her minute to the start, the check and «رابط جديد». `keep` is capped
    /// at half a bucket so a small bucket still lets the reader through.
    pub fn try_take_keeping(
        &mut self,
        user: Uuid,
        keep: f64,
        now: Instant,
    ) -> Result<(), Duration> {
        let per_user = self.per_user;
        let keep_user = keep.clamp(0.0, (per_user / 2.0).floor());
        let keep_total = keep.clamp(0.0, (self.total / 2.0).floor());
        self.global.refill(self.total, now);
        let bucket = self
            .users
            .entry(user)
            .or_insert_with(|| Bucket::full(per_user, now));
        bucket.refill(per_user, now);
        if bucket.tokens < 1.0 + keep_user {
            return Err(bucket.wait(per_user, 1.0 + keep_user));
        }
        if self.global.tokens < 1.0 + keep_total {
            return Err(self.global.wait(self.total, 1.0 + keep_total));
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
    fn keeping_a_share_leaves_it_to_the_other_calls() {
        let mut l = RateLimiter::new(60, 1000);
        let t0 = Instant::now();
        let u = Uuid::new_v4();
        let mut taken = 0;
        while l.try_take_keeping(u, 10.0, t0).is_ok() {
            taken += 1;
        }
        assert_eq!(taken, 50, "the reader stops with 10 left");
        for _ in 0..10 {
            assert!(l.try_take(u, t0).is_ok(), "the start still gets its calls");
        }
        assert!(l.try_take(u, t0).is_err());
        // A small bucket: the share is at most half of it.
        let mut small = RateLimiter::new(4, 1000);
        assert!(small.try_take_keeping(u, 10.0, t0).is_ok());
        assert!(small.try_take_keeping(u, 10.0, t0).is_ok());
        assert!(small.try_take_keeping(u, 10.0, t0).is_err());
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
