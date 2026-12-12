// SPDX-License-Identifier: AGPL-3.0-or-later
//! Caps on invitation e-mails (AF-019, finding S6, and the e-mail addendum).
//!
//! Production sends e-mail through Resend, which allows 100 e-mails a day for
//! the whole account, shared by every e-mail the platform sends. Invitations
//! go to any address the sender types, so they are capped:
//!
//! - at most [`INVITES_PER_REQUEST`] addresses in one request (`400
//!   too_many_invites`, nothing is sent);
//! - at most [`INVITES_PER_DAY`] invitation e-mails per sender over a rolling
//!   24 hours (`429 invite_quota`, nothing is sent);
//! - at most [`SITE_INVITES_PER_DAY`] invitation e-mails for the whole
//!   platform over a rolling 24 hours, all senders together (`429
//!   invite_quota_site`, nothing is sent). This leaves at least 40 of the
//!   provider's 100 a day for verification, password reset and notification
//!   e-mails.
//!
//! Room invitations, re-sends and staff invitations all count, in both caps.
//! Both caps are checked for the whole request before anything is sent. Only
//! e-mails actually queued count: with mail not configured nothing counts and
//! nothing is refused (only the per-request cap applies).
//!
//! Where the counts come from:
//! - per sender, from the database (survives a restart): the room invitation
//!   links she created (`share_links`, one e-mail each) and the staff
//!   invitations she e-mailed (`audit_log`, `staff_invited` with
//!   `email_sent: true`); plus her re-sends, which leave no row and are kept
//!   in memory here;
//! - platform-wide, in memory here: every invitation e-mail this backend
//!   queued. No table records each invitation e-mail with its sender, and a
//!   count over shared rows would also take in links made while mail was off.
//!
//! The in-memory part (re-sends, and the platform-wide count) starts again
//! from zero when the backend restarts.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use uuid::Uuid;

/// Addresses accepted in one invitation request.
pub const INVITES_PER_REQUEST: usize = 30;
/// Invitation e-mails one sender may send in a rolling day.
pub const INVITES_PER_DAY: i64 = 40;
/// Invitation e-mails the whole platform may send in a rolling day.
pub const SITE_INVITES_PER_DAY: i64 = 60;
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// Which cap a request would pass.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Over {
    /// The sender's own daily cap: `429 invite_quota`.
    Sender,
    /// The platform's daily cap: `429 invite_quota_site`.
    Site,
}

impl Over {
    pub fn code(self) -> &'static str {
        match self {
            Over::Sender => "invite_quota",
            Over::Site => "invite_quota_site",
        }
    }

    pub fn message(self) -> &'static str {
        match self {
            Over::Sender => "بلغتِ الحد اليومي لرسائل الدعوة (٤٠ رسالة)، حاولي غدًا",
            Over::Site => "تم بلوغ الحد اليومي لرسائل الدعوة على المنصة، حاولي غدًا",
        }
    }
}

/// Whether `wanted` more e-mails would pass a cap, given what the sender and
/// the platform sent in the last day. The sender's own cap is reported first.
pub fn over(sender_sent: i64, site_sent: i64, wanted: i64) -> Option<Over> {
    if wanted > (INVITES_PER_DAY - sender_sent).max(0) {
        Some(Over::Sender)
    } else if wanted > (SITE_INVITES_PER_DAY - site_sent).max(0) {
        Some(Over::Site)
    } else {
        None
    }
}

/// The invitation e-mails this backend queued over the last day: re-sends
/// per sender, and every invitation e-mail for the platform-wide count.
#[derive(Default)]
pub struct InviteMailLog {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    resends: HashMap<Uuid, Vec<Instant>>,
    site: VecDeque<Instant>,
}

impl Inner {
    fn prune(&mut self, now: Instant) {
        while self
            .site
            .front()
            .is_some_and(|t| now.duration_since(*t) >= DAY)
        {
            self.site.pop_front();
        }
        self.resends.retain(|_, list| {
            list.retain(|t| now.duration_since(*t) < DAY);
            !list.is_empty()
        });
    }
}

impl InviteMailLog {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Re-sends by `sender` in the last 24 hours.
    pub fn resends(&self, sender: Uuid) -> i64 {
        self.resends_at(sender, Instant::now())
    }

    /// Invitation e-mails queued on the platform in the last 24 hours.
    pub fn site(&self) -> i64 {
        self.site_at(Instant::now())
    }

    /// One invitation e-mail queued (room or staff invitation).
    pub fn record_sent(&self) {
        self.record_at(None, Instant::now());
    }

    /// One re-send queued by `sender`.
    pub fn record_resend(&self, sender: Uuid) {
        self.record_at(Some(sender), Instant::now());
    }

    fn resends_at(&self, sender: Uuid, now: Instant) -> i64 {
        let mut inner = self.lock();
        inner.prune(now);
        inner.resends.get(&sender).map_or(0, |l| l.len() as i64)
    }

    fn site_at(&self, now: Instant) -> i64 {
        let mut inner = self.lock();
        inner.prune(now);
        inner.site.len() as i64
    }

    fn record_at(&self, resend_by: Option<Uuid>, now: Instant) {
        let mut inner = self.lock();
        inner.prune(now);
        inner.site.push_back(now);
        if let Some(sender) = resend_by {
            inner.resends.entry(sender).or_default().push(now);
        }
    }
}

/// Invitation e-mails `sender` sent in the last 24 hours that the database
/// records: the room invitation links she created, and her staff invitations
/// that were e-mailed.
pub async fn sent_last_day_in_db(db: &sqlx::PgPool, sender: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT \
           (SELECT COUNT(*) FROM share_links \
             WHERE created_by = $1 AND target_type = 'invite' \
               AND created_at > NOW() - INTERVAL '24 hours') \
         + (SELECT COUNT(*) FROM audit_log \
             WHERE actor_id = $1 AND action = 'staff_invited' \
               AND details->>'email_sent' = 'true' \
               AND at > NOW() - INTERVAL '24 hours')",
    )
    .bind(sender)
    .fetch_one(db)
    .await
}

/// Checks both caps before `wanted` invitation e-mails from `sender` are
/// sent. With mail not configured nothing counts: always `None`.
pub async fn check(
    db: &sqlx::PgPool,
    log: &InviteMailLog,
    mail_on: bool,
    sender: Uuid,
    wanted: i64,
) -> Result<Option<Over>, sqlx::Error> {
    if !mail_on {
        return Ok(None);
    }
    let in_db = sent_last_day_in_db(db, sender).await?;
    let sender_sent = in_db + log.resends(sender);
    let site_sent = log.site();
    let refused = over(sender_sent, site_sent, wanted);
    if let Some(cap) = refused {
        tracing::warn!(%sender, sender_sent, site_sent, wanted, code = cap.code(), "invitation e-mail quota reached");
    }
    Ok(refused)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_are_40_per_sender_and_60_for_the_platform() {
        assert_eq!(INVITES_PER_DAY, 40);
        assert_eq!(SITE_INVITES_PER_DAY, 60);
        assert_eq!(INVITES_PER_REQUEST, 30);
    }

    #[test]
    fn over_checks_the_sender_then_the_platform() {
        assert_eq!(over(0, 0, 30), None);
        assert_eq!(over(39, 59, 1), None);
        assert_eq!(over(40, 0, 1), Some(Over::Sender));
        assert_eq!(over(35, 0, 10), Some(Over::Sender), "refused whole");
        assert_eq!(over(0, 60, 1), Some(Over::Site));
        assert_eq!(over(10, 55, 6), Some(Over::Site));
        assert_eq!(over(40, 60, 1), Some(Over::Sender), "her own cap first");
        assert_eq!(over(120, 300, 1), Some(Over::Sender), "never below zero");
        assert_eq!(over(0, 0, 0), None);
    }

    #[test]
    fn codes_and_messages() {
        assert_eq!(Over::Sender.code(), "invite_quota");
        assert_eq!(Over::Site.code(), "invite_quota_site");
        assert!(Over::Sender.message().contains("٤٠"));
        assert!(Over::Site.message().contains("المنصة"));
    }

    #[test]
    fn resends_are_per_sender_and_every_email_counts_for_the_site() {
        let log = InviteMailLog::default();
        let a = Uuid::new_v4();
        let b = Uuid::new_v4();
        log.record_resend(a);
        log.record_resend(a);
        log.record_resend(b);
        log.record_sent();
        assert_eq!(log.resends(a), 2);
        assert_eq!(log.resends(b), 1);
        assert_eq!(log.resends(Uuid::new_v4()), 0);
        assert_eq!(log.site(), 4);
    }

    #[test]
    fn entries_older_than_a_day_drop_off() {
        let log = InviteMailLog::default();
        let a = Uuid::new_v4();
        let t0 = Instant::now();
        log.record_at(Some(a), t0);
        log.record_at(None, t0 + Duration::from_secs(3600));
        let almost = t0 + DAY - Duration::from_secs(1);
        assert_eq!(log.site_at(almost), 2);
        assert_eq!(log.resends_at(a, almost), 1);
        let later = t0 + DAY;
        assert_eq!(log.site_at(later), 1);
        assert_eq!(log.resends_at(a, later), 0);
        assert_eq!(log.site_at(t0 + DAY + Duration::from_secs(3600)), 0);
    }
}
