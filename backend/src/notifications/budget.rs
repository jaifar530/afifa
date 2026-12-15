// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-024 phase A: a daily e-mail budget with priorities (build note B7, study
//! section 7 decision 1, migration 071).
//!
//! Resend's free plan stops at 100 e-mails a day. `EMAIL_DAILY_BUDGET`
//! (default 100, `0` = no budget) is shared by four classes, highest first:
//!
//! | class | examples | sent while the day's count is below |
//! |---|---|---|
//! | security | OTP code, staff invitation, password and verification links | always (it still counts) |
//! | change | cancelled, rescheduled, request decided, enrolment decided, the two attendance mails of C4 | 85% of the budget |
//! | reminder | session reminders, the session summary | 70% |
//! | nudge | onboarding and teacher nudges, digests | 50% |
//!
//! Fix pass 1 (findings 1, 2): change mail stops at 85%, so at least 15% of
//! the day is left for security mail whatever users do; the attendance
//! reminder to the أميرة and the notice to her مشرفة (owner comment C4) are
//! change mail: held, never dropped.
//! The count is kept per Asia/Muscat day in `email_daily_counts`, so a restart
//! does not reset it. A held reminder or nudge waits only until its moment
//! (`send_before`, or the end of the day it was queued on) and is then dropped
//! with a log line; a held change mail waits for the next day. A warning is
//! logged once a day when the count reaches 80%.

use chrono::{DateTime, Utc};
use sqlx::PgPool;

pub const DEFAULT_DAILY_BUDGET: u32 = 100;
/// AF-036: `EMAIL_MONTHLY_BUDGET` default (Resend's free plan, 3,000 a month).
pub const DEFAULT_MONTHLY_BUDGET: u32 = 3000;
/// AF-036: share of the month's budget at which the super admins are told.
pub const MONTH_WARN_PERCENT: u32 = 80;
/// Share of the budget at which the day's warning is logged.
pub const WARN_PERCENT: u32 = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EmailClass {
    Security,
    Change,
    Reminder,
    Nudge,
}

impl EmailClass {
    pub const ALL: [EmailClass; 4] = [EmailClass::Security, EmailClass::Change, EmailClass::Reminder, EmailClass::Nudge];

    /// Stored in `notifications.email_class`.
    pub fn as_str(self) -> &'static str {
        match self {
            EmailClass::Security => "security",
            EmailClass::Change => "change",
            EmailClass::Reminder => "reminder",
            EmailClass::Nudge => "nudge",
        }
    }

    pub fn parse(s: &str) -> Option<EmailClass> {
        EmailClass::ALL.into_iter().find(|c| c.as_str() == s)
    }

    /// Percent of the budget at which this class stops; `None`: never held.
    pub fn stop_percent(self) -> Option<u32> {
        match self {
            EmailClass::Security => None,
            EmailClass::Change => Some(85),
            EmailClass::Reminder => Some(70),
            EmailClass::Nudge => Some(50),
        }
    }
}

/// The class of every e-mail kind. A test checks that every template in
/// `templates.rs` is listed, so a new e-mail cannot skip the decision.
pub fn classify(template_key: &str) -> Option<EmailClass> {
    use EmailClass::*;
    Some(match template_key {
        // Account and security: a lost one locks somebody out.
        "welcome_verify" | "password_reset" | "staff_invite" | "university_email_code" => Security,
        // Something changed for the recipient, or a person wrote to her.
        "session_cancelled"
        | "session_rescheduled"
        | "enrollment_requested"
        | "enrollment_approved"
        | "enrollment_rejected"
        | "enrollment_removed"
        | "halaqah_invite"
        | "student_custom_message"
        | "teacher_custom_message"
        | "recitation_feedback"
        | "certificate_issued"
        // AF-024 phase B: the launch e-mail to أميرات and a place change.
        | "course_launch"
        | "place_changed"
        // AF-024 phase C: the confirmation of a seat or a switch.
        | "series_subscribed"
        | "series_switched"
        // AF-024 phase E: a change request decided (B7).
        | "change_request_decided"
        // Fix pass 1 (finding 10): one summary when a series is re-timed.
        | "series_retimed"
        // Fix pass 1 (finding 1): the attendance reminder to the أميرة (D32)
        // and the notice to her مشرفة (D33) are the owner's rule (C4): held
        // when the day is full, never dropped.
        | "attendance_reminder"
        | "attendance_notice" => Change,
        // Timely: useless a day late.
        "session_reminder" | "session_summary" => Reminder,
        // Encouragement and digests.
        "teacher_session_nudge"
        | "profile_completion_reminder"
        | "first_session_guide"
        | "setup_incomplete"
        | "share_nudge"
        | "new_signup_digest"
        // AF-024 phase D: the title digest (D8).
        | "title_reminder" => Nudge,
        _ => return None,
    })
}

/// The class used when queueing. An unlisted key counts as a change mail (it
/// waits for the next day rather than being dropped).
pub fn class_for_template(template_key: &str) -> EmailClass {
    classify(template_key).unwrap_or(EmailClass::Change)
}

/// How many mails may have gone out today before `class` is held; `None`:
/// no limit (security, or no budget).
pub fn class_limit(class: EmailClass, budget: u32) -> Option<u32> {
    if budget == 0 {
        return None;
    }
    class
        .stop_percent()
        .map(|p| (u64::from(budget) * u64::from(p) / 100) as u32)
}

/// May a mail of `class` go out when `sent_today` mails already did?
pub fn allowed(class: EmailClass, sent_today: u32, budget: u32) -> bool {
    match class_limit(class, budget) {
        None => true,
        Some(limit) => sent_today < limit,
    }
}

/// The count at which the day's warning is logged; `None` without a budget.
pub fn warn_threshold(budget: u32) -> Option<u32> {
    (budget > 0).then(|| (u64::from(budget) * u64::from(WARN_PERCENT) / 100).max(1) as u32)
}

/// What happens to a mail the budget holds back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    /// Its moment has passed: never sent.
    Drop,
    /// Looked at again at this instant.
    RetryAt(DateTime<Utc>),
}

/// The next Asia/Muscat midnight after `now`.
pub fn next_day_start(now: DateTime<Utc>) -> DateTime<Utc> {
    crate::timezone::muscat_day_bounds(now).1
}

/// The moment after which a held reminder or nudge is useless: its
/// `send_before`, or the end of the Asia/Muscat day it was queued on.
pub fn moment(send_before: Option<DateTime<Utc>>, created_at: DateTime<Utc>) -> DateTime<Utc> {
    send_before.unwrap_or_else(|| next_day_start(created_at))
}

/// Reminders and nudges wait until their moment and are then dropped; change
/// mail waits for the next day (security mail is never held).
pub fn held(
    class: EmailClass,
    send_before: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
    now: DateTime<Utc>,
) -> Held {
    match class {
        EmailClass::Security | EmailClass::Change => Held::RetryAt(next_day_start(now)),
        EmailClass::Reminder | EmailClass::Nudge => {
            let moment = moment(send_before, created_at);
            if now >= moment {
                Held::Drop
            } else {
                Held::RetryAt(moment.min(next_day_start(now)))
            }
        }
    }
}

/// Counts one mail of `class` for the Asia/Muscat day of `now` if the budget
/// lets it go, in one statement (two workers cannot both take the last slot).
/// `Some(count after)` when admitted, `None` when held.
pub async fn admit(pool: &PgPool, class: EmailClass, budget: u32, now: DateTime<Utc>) -> Result<Option<u32>, sqlx::Error> {
    let limit = class_limit(class, budget);
    if limit == Some(0) {
        return Ok(None);
    }
    let day = crate::timezone::muscat_day(now);
    let limit = limit.map(i64::from).unwrap_or(i64::MAX);
    let sent: Option<i32> = sqlx::query_scalar(
        "INSERT INTO email_daily_counts (day, sent, updated_at) VALUES ($1, 1, now()) \
         ON CONFLICT (day) DO UPDATE SET sent = email_daily_counts.sent + 1, updated_at = now() \
         WHERE email_daily_counts.sent < $2 \
         RETURNING sent",
    )
    .bind(day)
    .bind(limit)
    .fetch_optional(pool)
    .await?;
    let Some(sent) = sent else {
        return Ok(None);
    };
    let sent = sent.max(0) as u32;
    if let Some(threshold) = warn_threshold(budget) {
        if sent >= threshold {
            let first: Option<chrono::NaiveDate> = sqlx::query_scalar(
                "UPDATE email_daily_counts SET warned_at = now() \
                 WHERE day = $1 AND warned_at IS NULL RETURNING day",
            )
            .bind(day)
            .fetch_optional(pool)
            .await?;
            if first.is_some() {
                tracing::warn!(
                    %day,
                    sent,
                    budget,
                    "daily e-mail budget passed {WARN_PERCENT}%: reminders and nudges are held for the rest of the day"
                );
            }
        }
    }
    Ok(Some(sent))
}

/// Gives back the slot of a mail the provider did not take.
pub async fn refund(pool: &PgPool, now: DateTime<Utc>) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE email_daily_counts SET sent = GREATEST(sent - 1, 0), updated_at = now() WHERE day = $1")
        .bind(crate::timezone::muscat_day(now))
        .execute(pool)
        .await?;
    Ok(())
}

/// AF-036: mails counted from the 1st of the Asia/Muscat month of `now` up to
/// its day (the sum of the daily counts).
pub async fn sent_in_month(pool: &PgPool, now: DateTime<Utc>) -> Result<u32, sqlx::Error> {
    use chrono::Datelike;
    let today = crate::timezone::muscat_day(now);
    let first = today.with_day(1).unwrap_or(today);
    let sent: Option<i64> =
        sqlx::query_scalar("SELECT SUM(sent)::bigint FROM email_daily_counts WHERE day >= $1 AND day <= $2")
            .bind(first)
            .bind(today)
            .fetch_one(pool)
            .await?;
    Ok(sent.unwrap_or(0).clamp(0, i64::from(u32::MAX)) as u32)
}

/// Mails counted on the Asia/Muscat day of `now`.
pub async fn sent_on_day(pool: &PgPool, now: DateTime<Utc>) -> Result<u32, sqlx::Error> {
    let sent: Option<i32> = sqlx::query_scalar("SELECT sent FROM email_daily_counts WHERE day = $1")
        .bind(crate::timezone::muscat_day(now))
        .fetch_optional(pool)
        .await?;
    Ok(sent.unwrap_or(0).max(0) as u32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::{Duration, TimeZone};

    #[test]
    fn thresholds_with_the_default_budget() {
        use EmailClass::*;
        let b = DEFAULT_DAILY_BUDGET;
        // Nudges stop at 50, reminders at 70, change mail at 85 (fix pass 1:
        // security keeps at least 15% of the day).
        assert!(allowed(Nudge, 49, b));
        assert!(!allowed(Nudge, 50, b));
        assert!(allowed(Reminder, 69, b));
        assert!(!allowed(Reminder, 70, b));
        assert!(allowed(Change, 84, b));
        assert!(!allowed(Change, 85, b));
        // Security is never held, even past the budget.
        for sent in [0, 99, 100, 500] {
            assert!(allowed(Security, sent, b), "{sent}");
        }
        assert_eq!(class_limit(Nudge, b), Some(50));
        assert_eq!(class_limit(Reminder, b), Some(70));
        assert_eq!(class_limit(Change, b), Some(85));
        assert_eq!(class_limit(Security, b), None);
        assert_eq!(warn_threshold(b), Some(80));
    }

    #[test]
    fn no_budget_holds_nothing_and_small_budgets_round_down() {
        for class in EmailClass::ALL {
            assert!(allowed(class, 1_000_000, 0), "{class:?}");
            assert_eq!(class_limit(class, 0), None);
        }
        assert_eq!(warn_threshold(0), None);
        assert_eq!(class_limit(EmailClass::Nudge, 1), Some(0));
        assert!(!allowed(EmailClass::Nudge, 0, 1));
        assert!(allowed(EmailClass::Security, 0, 1));
        assert_eq!(class_limit(EmailClass::Reminder, 3000), Some(2100));
        assert_eq!(warn_threshold(1), Some(1));
    }

    #[test]
    fn classes_round_trip_and_rank() {
        for c in EmailClass::ALL {
            assert_eq!(EmailClass::parse(c.as_str()), Some(c));
        }
        assert_eq!(EmailClass::parse("other"), None);
        assert!(EmailClass::Security < EmailClass::Change);
        assert!(EmailClass::Change < EmailClass::Reminder);
        assert!(EmailClass::Reminder < EmailClass::Nudge);
    }

    #[test]
    fn every_template_has_a_budget_class() {
        let src = include_str!("templates.rs");
        let render_fn = src
            .split("pub fn render(")
            .nth(1)
            .expect("render fn")
            .split("#[cfg(test)]")
            .next()
            .unwrap();
        let mut seen = 0;
        for line in render_fn.lines() {
            if !line.starts_with("        \"") || line.starts_with("         ") {
                continue;
            }
            let arm = line.split("=>").next().unwrap_or("");
            for part in arm.split('|') {
                let k = part.trim().trim_matches('"');
                if !k.is_empty() && k.chars().all(|c| c.is_ascii_lowercase() || c == '_') {
                    seen += 1;
                    assert!(classify(k).is_some(), "template `{k}` has no budget class");
                }
            }
        }
        assert!(seen >= 20, "scanner found only {seen} keys");
        assert_eq!(classify("university_email_code"), Some(EmailClass::Security));
        assert_eq!(classify("staff_invite"), Some(EmailClass::Security));
        assert_eq!(classify("session_cancelled"), Some(EmailClass::Change));
        assert_eq!(classify("session_reminder"), Some(EmailClass::Reminder));
        assert_eq!(classify("share_nudge"), Some(EmailClass::Nudge));
        // Fix pass 1 (finding 1): the C4 mails are never dropped.
        assert_eq!(classify("attendance_reminder"), Some(EmailClass::Change));
        assert_eq!(classify("attendance_notice"), Some(EmailClass::Change));
        assert_eq!(class_for_template("something_new"), EmailClass::Change);
    }

    #[test]
    fn held_reminders_wait_for_their_moment_then_drop_and_change_mail_waits_a_day() {
        use EmailClass::*;
        // 2026-12-13 15:00 Muscat = 11:00 UTC; next Muscat midnight = 20:00 UTC.
        let now = Utc.with_ymd_and_hms(2026, 12, 13, 11, 0, 0).unwrap();
        let midnight = Utc.with_ymd_and_hms(2026, 12, 13, 20, 0, 0).unwrap();
        let session = Utc.with_ymd_and_hms(2026, 12, 13, 14, 0, 0).unwrap();
        assert_eq!(held(Reminder, Some(session), now, now), Held::RetryAt(session));
        assert_eq!(held(Reminder, Some(session), now, session), Held::Drop);
        // A session tomorrow: looked at again at midnight (a new day's budget).
        let tomorrow = session + Duration::days(1);
        assert_eq!(held(Reminder, Some(tomorrow), now, now), Held::RetryAt(midnight));
        // No moment given: the end of the day it was queued on.
        assert_eq!(held(Nudge, None, now, now), Held::RetryAt(midnight));
        assert_eq!(held(Nudge, None, now, midnight), Held::Drop);
        // Change mail is never dropped: it waits for the next day.
        assert_eq!(held(Change, Some(session), now, session + Duration::hours(1)), Held::RetryAt(midnight));
    }
}
