// SPDX-License-Identifier: AGPL-3.0-or-later
//! Caps on halaqah invitation e-mails (AF-019, finding S6).
//!
//! The e-mail provider allows about 100 messages a day for the whole domain,
//! and invitations go to any address the sender types. Two fixed caps:
//!
//! - at most [`INVITES_PER_REQUEST`] addresses in one request (`400
//!   too_many_invites`, nothing is sent);
//! - at most [`INVITES_PER_DAY`] invitation e-mails per sender over a rolling
//!   24 hours (`429 invite_quota`, nothing is sent).
//!
//! The daily count is the invitation links the sender created in the last 24
//! hours (from the database, so it survives a restart) plus the re-sends she
//! made in that time. A re-send creates no row, so re-sends are counted in
//! memory here; that part starts again from zero when the backend restarts.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use uuid::Uuid;

/// Addresses accepted in one invitation request.
pub const INVITES_PER_REQUEST: usize = 30;
/// Invitation e-mails one sender may send in a rolling day.
pub const INVITES_PER_DAY: i64 = 100;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Re-sends per sender over the last day (per backend process).
#[derive(Default)]
pub struct InviteResendLog {
    inner: Mutex<HashMap<Uuid, Vec<Instant>>>,
}

impl InviteResendLog {
    /// Re-sends by `sender` in the last 24 hours.
    pub fn count(&self, sender: Uuid) -> i64 {
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        match map.get_mut(&sender) {
            Some(list) => {
                list.retain(|t| now.duration_since(*t) < DAY);
                list.len() as i64
            }
            None => 0,
        }
    }

    pub fn record(&self, sender: Uuid) {
        let mut map = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        let list = map.entry(sender).or_default();
        list.retain(|t| now.duration_since(*t) < DAY);
        list.push(now);
    }
}

/// Invitation e-mails `sender` may still send today, given what she sent.
pub fn remaining(links_last_day: i64, resends_last_day: i64) -> i64 {
    (INVITES_PER_DAY - links_last_day - resends_last_day).max(0)
}

/// Invitation links `sender` created in the last 24 hours.
pub async fn links_last_day(db: &sqlx::PgPool, sender: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM share_links \
         WHERE created_by = $1 AND target_type = 'invite' AND created_at > NOW() - INTERVAL '24 hours'",
    )
    .bind(sender)
    .fetch_one(db)
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remaining_never_goes_below_zero() {
        assert_eq!(remaining(0, 0), 100);
        assert_eq!(remaining(95, 0), 5);
        assert_eq!(remaining(95, 5), 0);
        assert_eq!(remaining(120, 3), 0);
    }

    #[test]
    fn resends_are_counted_per_sender() {
        let log = InviteResendLog::default();
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        log.record(a);
        log.record(a);
        log.record(b);
        assert_eq!(log.count(a), 2);
        assert_eq!(log.count(b), 1);
        assert_eq!(log.count(Uuid::new_v4()), 0);
    }
}
