// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-036 (plan section 13): two reminders before every **online** حلقة,
//! free halaqa or مقرر, at times the super admin sets.
//!
//! - **Stage A**, `reminder_a_minutes` before (default 180). Night rule R2:
//!   a moment between 22:00 and 06:00 Muscat moves to 20:00 the evening
//!   before. Sent once per حلقة and start time: the run claims
//!   `remind_a_run:<حلقة>:<start>` first, so a seat approved (or a حلقة
//!   created) after the moment gets no A, and two runs at once send once. Not
//!   sent when the start is near ([`a_skip_within`]: an hour at the default),
//!   nor during the night when a run catches up late.
//! - **Stage B**, `reminder_b_minutes` before (default 15), until the start;
//!   its own 60-second loop ([`run_stage_b`]); a restart sends it on the first
//!   run if the حلقة has not started.
//!
//! Each stage writes an in-app notice (`session_reminder_a` / `_b`, link
//! `/j/<code>`) to every student with an approved seat and to the أميرة, also
//! while e-mail is off; and queues the `session_reminder` e-mail (with its
//! `stage`) to those with a verified address, claimed in `reminder_claims` as
//! `remind_a:<حلقة>:<user>:<start>` / `remind_b:…` (the start in the key: a
//! moved حلقة gets new reminders). AF-013's `session_reminders` switch skips
//! the e-mail (the queue does), never the notice. A held e-mail is dropped
//! when useless: A 30 minutes before the start, B 10 minutes after it.
//!
//! **Budget (R9, 13.5).** Stage B's e-mail is the one left out: at 20:00
//! Muscat [`run_forecast`] counts tomorrow's reminder e-mails and, above the
//! day's reminder allowance (70% of `EMAIL_DAILY_BUDGET`), switches B's
//! e-mail off for that day and tells the super admins; and every B run only
//! queues e-mails that leave room for the A e-mails still due today
//! ([`b_mail_room`]). [`run_month_notice`] tells the super admins once a
//! month when 80% of `EMAIL_MONTHLY_BUDGET` is used.
//!
//! حضوري حلقات keep their one message at 20:00 the evening before
//! (`course_jobs`). The old `24h`/`1h` reminders and the أميرة's 2-hour nudge
//! are gone (R7: her stage A carries the number of students and the button).

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, NaiveDate, TimeZone, Timelike, Utc};
use chrono_tz::Asia::Muscat;
use serde_json::{json, Value};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::config::AppConfig;
use crate::in_app;

use super::budget::{self, EmailClass};
use super::format::{format_count, format_session_time_dual};
use super::queue::enqueue_in_tx_returning_id;
use super::templates::TemplateVars;

// ─────────────────────────── settings ───────────────────────────

pub const KEY_A_ENABLED: &str = "reminder_a_enabled";
pub const KEY_A_MINUTES: &str = "reminder_a_minutes";
pub const KEY_B_ENABLED: &str = "reminder_b_enabled";
pub const KEY_B_MINUTES: &str = "reminder_b_minutes";

pub const A_MINUTES_DEFAULT: i64 = 180;
pub const A_MINUTES_MIN: i64 = 60;
pub const A_MINUTES_MAX: i64 = 1440;
pub const B_MINUTES_DEFAULT: i64 = 15;
pub const B_MINUTES_MIN: i64 = 5;
pub const B_MINUTES_MAX: i64 = 60;

/// The four platform settings of 1.2 (code defaults; a missing row, or a
/// stored value that is not valid, reads as the default).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReminderSettings {
    pub a_enabled: bool,
    pub a_minutes: i64,
    pub b_enabled: bool,
    pub b_minutes: i64,
}

impl Default for ReminderSettings {
    fn default() -> Self {
        ReminderSettings {
            a_enabled: true,
            a_minutes: A_MINUTES_DEFAULT,
            b_enabled: true,
            b_minutes: B_MINUTES_DEFAULT,
        }
    }
}

/// Is `value` a valid number of minutes for `key`?
pub fn minutes_valid(key: &str, value: i64) -> bool {
    match key {
        KEY_A_MINUTES => (A_MINUTES_MIN..=A_MINUTES_MAX).contains(&value),
        KEY_B_MINUTES => (B_MINUTES_MIN..=B_MINUTES_MAX).contains(&value),
        _ => false,
    }
}

/// Reads the four settings in one query.
pub async fn load_settings<'e, E>(db: E) -> Result<ReminderSettings, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    let rows: Vec<(String, Value)> =
        sqlx::query_as("SELECT key, value FROM app_settings WHERE key = ANY($1)")
            .bind([KEY_A_ENABLED, KEY_A_MINUTES, KEY_B_ENABLED, KEY_B_MINUTES])
            .fetch_all(db)
            .await?;
    let mut s = ReminderSettings::default();
    for (key, value) in rows {
        match key.as_str() {
            KEY_A_ENABLED => s.a_enabled = value.as_bool().unwrap_or(s.a_enabled),
            KEY_B_ENABLED => s.b_enabled = value.as_bool().unwrap_or(s.b_enabled),
            KEY_A_MINUTES | KEY_B_MINUTES => {
                if let Some(n) = value.as_i64().filter(|n| minutes_valid(&key, *n)) {
                    if key == KEY_A_MINUTES {
                        s.a_minutes = n;
                    } else {
                        s.b_minutes = n;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(s)
}

/// Stores a whole-number setting (insert or replace), recording who changed
/// it.
pub async fn set_minutes<'e, E>(
    db: E,
    key: &str,
    value: i64,
    updated_by: Uuid,
) -> Result<(), sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query(
        "INSERT INTO app_settings (key, value, updated_at, updated_by) VALUES ($1, $2, NOW(), $3) \
         ON CONFLICT (key) DO UPDATE SET value = EXCLUDED.value, updated_at = NOW(), \
         updated_by = EXCLUDED.updated_by",
    )
    .bind(key)
    .bind(Value::from(value))
    .bind(updated_by)
    .execute(db)
    .await?;
    Ok(())
}

// ─────────────────────────── the rules (pure) ───────────────────────────

/// R2: no stage A e-mail between 22:00 and 06:00 Muscat.
pub const NIGHT_FROM_HOUR: u32 = 22;
pub const NIGHT_TO_HOUR: u32 = 6;
/// R2: a night moment goes at 20:00 the evening before.
pub const EVENING_HOUR: u32 = 20;
/// 13.4: a held A e-mail is dropped this long before the start.
pub const A_DROP_BEFORE_MINUTES: i64 = 30;
/// 13.4: a held B e-mail is dropped this long after the start.
pub const B_DROP_AFTER_MINUTES: i64 = 10;
/// 13.5: the forecast of tomorrow runs from 20:00 Muscat.
pub const FORECAST_HOUR: u32 = 20;

/// Is `at` in the night (22:00 to 06:00 Muscat)?
pub fn is_night(at: DateTime<Utc>) -> bool {
    let h = at.with_timezone(&Muscat).hour();
    !(NIGHT_TO_HOUR..NIGHT_FROM_HOUR).contains(&h)
}

/// 20:00 Muscat on `date`.
fn evening_of(date: NaiveDate) -> DateTime<Utc> {
    let local = date.and_hms_opt(EVENING_HOUR, 0, 0).expect("valid time");
    Muscat
        .from_local_datetime(&local)
        .single()
        .expect("Muscat has no DST")
        .with_timezone(&Utc)
}

/// Stage A's moment for a start: `a_minutes` before it, or (R2) 20:00 the
/// evening before when that falls in the night.
pub fn a_moment(start: DateTime<Utc>, a_minutes: i64) -> DateTime<Utc> {
    let at = start - Duration::minutes(a_minutes);
    let local = at.with_timezone(&Muscat);
    if local.hour() >= NIGHT_FROM_HOUR {
        evening_of(local.date_naive())
    } else if local.hour() < NIGHT_TO_HOUR {
        evening_of(local.date_naive() - Duration::days(1))
    } else {
        at
    }
}

/// 13.4: stage A is not sent once the start is this near (an hour at the
/// default; half of `a_minutes` when that is shorter, so a 60-minute A still
/// goes).
pub fn a_skip_within(a_minutes: i64) -> Duration {
    Duration::minutes(60.min(a_minutes / 2))
}

/// Is stage A due at `now` for a حلقة starting at `start`, created at
/// `created_at`? Its moment has come; the حلقة existed at that moment (one
/// created after it gets B only); the start is not near; not in the night
/// (a run that catches up late waits for the morning). A moment just before
/// 22:00 is still sent by a run up to [`A_NIGHT_GRACE_MINUTES`] after it, so
/// the 10-minute loop cannot push it into the night.
pub fn a_due(
    start: DateTime<Utc>,
    created_at: DateTime<Utc>,
    a_minutes: i64,
    now: DateTime<Utc>,
) -> bool {
    let at = a_moment(start, a_minutes);
    let in_grace = now - at <= chrono::Duration::minutes(A_NIGHT_GRACE_MINUTES);
    now >= at
        && created_at <= at
        && now < start - a_skip_within(a_minutes)
        && (!is_night(now) || in_grace)
}

/// R2: how long after its moment a stage A e-mail may still leave in the
/// night (a moment at 21:55 and the next run at 22:04).
pub const A_NIGHT_GRACE_MINUTES: i64 = 15;

/// Stage B's moment.
pub fn b_moment(start: DateTime<Utc>, b_minutes: i64) -> DateTime<Utc> {
    start - Duration::minutes(b_minutes)
}

/// Is stage B due at `now`? From its moment until the start.
pub fn b_due(start: DateTime<Utc>, b_minutes: i64, now: DateTime<Utc>) -> bool {
    now >= b_moment(start, b_minutes) && now < start
}

/// Minutes left until the start, rounded up (at least 1): the `{{minutes}}`
/// of stage B.
pub fn minutes_left(start: DateTime<Utc>, now: DateTime<Utc>) -> i64 {
    let secs = (start - now).num_seconds().max(0);
    ((secs + 59) / 60).max(1)
}

/// The start time in a claim key.
pub fn key_time(start: DateTime<Utc>) -> String {
    start.format("%Y%m%dT%H%M%SZ").to_string()
}

pub fn run_key(session: Uuid, start: DateTime<Utc>) -> String {
    format!("remind_a_run:{session}:{}", key_time(start))
}

/// `remind_a` / `remind_b` claim of one recipient's e-mail.
pub fn mail_key(stage: Stage, session: Uuid, user: Uuid, start: DateTime<Utc>) -> String {
    format!(
        "{}:{session}:{user}:{}",
        stage.claim_kind(),
        key_time(start)
    )
}

/// The in-app notice's dedupe key (unique per user).
pub fn notice_key(stage: Stage, session: Uuid, start: DateTime<Utc>) -> String {
    format!("{}:{session}:{}", stage.claim_kind(), key_time(start))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    A,
    B,
}

impl Stage {
    pub fn claim_kind(self) -> &'static str {
        match self {
            Stage::A => "remind_a",
            Stage::B => "remind_b",
        }
    }

    /// The template's `stage` value.
    pub fn key(self) -> &'static str {
        match self {
            Stage::A => "a",
            Stage::B => "b",
        }
    }

    pub fn notice_kind(self) -> &'static str {
        match self {
            Stage::A => in_app::KIND_SESSION_REMINDER_A,
            Stage::B => in_app::KIND_SESSION_REMINDER_B,
        }
    }

    /// The moment after which a held e-mail is useless.
    pub fn send_before(self, start: DateTime<Utc>) -> DateTime<Utc> {
        match self {
            Stage::A => start - Duration::minutes(A_DROP_BEFORE_MINUTES),
            Stage::B => start + Duration::minutes(B_DROP_AFTER_MINUTES),
        }
    }
}

/// `today` / `tomorrow` / the date, for the A subject, in the recipient's
/// language, as seen in the room's zone at the moment of sending.
pub fn day_label(
    locale: &str,
    start: DateTime<Utc>,
    now: DateTime<Utc>,
    tz: chrono_tz::Tz,
) -> String {
    let days =
        (start.with_timezone(&tz).date_naive() - now.with_timezone(&tz).date_naive()).num_days();
    match (days, locale) {
        (0, "en") => "today".into(),
        (0, "fr") => "aujourd'hui".into(),
        (0, _) => "اليوم".into(),
        (1, "en") => "tomorrow".into(),
        (1, "fr") => "demain".into(),
        (1, _) => "غدًا".into(),
        _ => super::format::format_day(start, locale, tz),
    }
}

// ─────────────────────────── recipients ───────────────────────────

#[derive(sqlx::FromRow, Clone, Debug)]
struct Recipient {
    session_id: Uuid,
    title: Option<String>,
    sequence_no: Option<i32>,
    scheduled_at: DateTime<Utc>,
    created_at: DateTime<Utc>,
    room_id: Uuid,
    room_name: String,
    room_tz: String,
    join_code: String,
    user_id: Uuid,
    email: String,
    preferred_language: String,
    user_timezone: Option<String>,
    verified: bool,
    is_teacher: bool,
    wants_mail: bool,
    students: i64,
}

/// SQL: every recipient of the online حلقات starting in `($1, $2]` whose
/// status is in `$3`: the أميرة and each student with an approved seat, of an
/// active series (a مقرر's: confirmed, published, not archived). Ordered by
/// start, the أميرة first.
const RECIPIENTS_SQL: &str = "\
SELECT s.id AS session_id, s.title, s.sequence_no, s.scheduled_at, s.created_at, \
       r.id AS room_id, r.name AS room_name, r.timezone AS room_tz, r.join_code, \
       u.id AS user_id, u.email, u.preferred_language, u.timezone AS user_timezone, \
       (u.email_verified_at IS NOT NULL) AS verified, (u.id = r.teacher_id) AS is_teacher, \
       NOT EXISTS (SELECT 1 FROM notification_preferences np \
                   WHERE np.user_id = u.id AND np.session_reminders = FALSE) AS wants_mail, \
       (SELECT COUNT(*) FROM enrollments e2 WHERE e2.room_id = r.id AND e2.status = 'approved') AS students \
FROM sessions s \
JOIN rooms r ON r.id = s.room_id \
LEFT JOIN courses c ON c.id = r.course_id \
JOIN users u ON (u.id = r.teacher_id OR u.id IN \
     (SELECT e.student_id FROM enrollments e WHERE e.room_id = r.id AND e.status = 'approved')) \
WHERE r.delivery_mode = 'online' AND r.is_active \
  AND (r.course_id IS NULL OR (r.series_state = 'confirmed' AND c.published_at IS NOT NULL AND c.archived_at IS NULL)) \
  AND s.status::text = ANY($3) AND s.scheduled_at > $1 AND s.scheduled_at <= $2 \
ORDER BY s.scheduled_at, s.id, (u.id = r.teacher_id) DESC, u.id";

async fn recipients(
    pool: &PgPool,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    statuses: &[&str],
) -> Result<Vec<Recipient>, sqlx::Error> {
    sqlx::query_as::<_, Recipient>(RECIPIENTS_SQL)
        .bind(from)
        .bind(to)
        .bind(statuses)
        .fetch_all(pool)
        .await
}

/// The rows grouped by حلقة, in start order.
fn by_session(rows: Vec<Recipient>) -> Vec<Vec<Recipient>> {
    let mut out: Vec<Vec<Recipient>> = Vec::new();
    for r in rows {
        match out.last_mut() {
            Some(g) if g[0].session_id == r.session_id => g.push(r),
            _ => out.push(vec![r]),
        }
    }
    out
}

/// Will this recipient's reminder be an e-mail (address verified, reminders
/// not switched off)?
fn mails(r: &Recipient) -> bool {
    r.verified && r.wants_mail
}

/// Furthest a stage A moment can be before its start: `a_minutes`, plus the
/// night rule's move (at most from 06:00 back to 20:00 the evening before).
fn a_horizon(a_minutes: i64) -> Duration {
    Duration::minutes(a_minutes) + Duration::hours(11)
}

// ─────────────────────────── one run ───────────────────────────

/// What a run did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ReminderCounts {
    /// E-mails queued (stage A, stage B).
    pub a_mails: usize,
    pub b_mails: usize,
    /// In-app notices written.
    pub a_notices: usize,
    pub b_notices: usize,
    /// Stage B e-mails left out by the budget (R9).
    pub b_mails_held_back: usize,
    pub forecast_notices: usize,
    pub month_notices: usize,
}

async fn claim(
    conn: &mut PgConnection,
    key: &str,
    kind: &str,
    session_id: Uuid,
    user_id: Option<Uuid>,
    for_date: Option<NaiveDate>,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let got: Option<String> = sqlx::query_scalar(
        "INSERT INTO reminder_claims (claim_key, kind, session_id, user_id, for_date, created_at) \
         VALUES ($1, $2, $3, $4, $5, $6) ON CONFLICT (claim_key) DO NOTHING RETURNING claim_key",
    )
    .bind(key)
    .bind(kind)
    .bind(session_id)
    .bind(user_id)
    .bind(for_date)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(got.is_some())
}

/// A day-wide marker (`reminder_forecast:<date>`, `reminder_b_off:<date>`),
/// not tied to a حلقة.
async fn claim_day(
    conn: &mut PgConnection,
    key: &str,
    kind: &str,
    date: NaiveDate,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let got: Option<String> = sqlx::query_scalar(
        "INSERT INTO reminder_claims (claim_key, kind, for_date, created_at) VALUES ($1, $2, $3, $4) \
         ON CONFLICT (claim_key) DO NOTHING RETURNING claim_key",
    )
    .bind(key)
    .bind(kind)
    .bind(date)
    .bind(now)
    .fetch_optional(&mut *conn)
    .await?;
    Ok(got.is_some())
}

/// Is the حلقة still as read (same start, a status in `statuses`)? Read under
/// a share lock, so a move either waits for this run (and then drops what it
/// queued) or has happened (and the run skips it).
async fn still_as_read(
    conn: &mut PgConnection,
    session_id: Uuid,
    start: DateTime<Utc>,
    statuses: &[&str],
) -> Result<bool, sqlx::Error> {
    let now: Option<(DateTime<Utc>, String)> =
        sqlx::query_as("SELECT scheduled_at, status::text FROM sessions WHERE id = $1 FOR SHARE")
            .bind(session_id)
            .fetch_optional(&mut *conn)
            .await?;
    Ok(matches!(now, Some((at, status)) if at == start && statuses.contains(&status.as_str())))
}

/// The in-app notice's payload.
fn notice_payload(r: &Recipient, stage: Stage, public_base_url: &str, now: DateTime<Utc>) -> Value {
    let code = crate::join_link::display(&r.join_code);
    json!({
        "session_id": r.session_id,
        "room_id": r.room_id,
        "room_name": r.room_name,
        "title": r.title,
        "sequence_no": r.sequence_no,
        "scheduled_at": r.scheduled_at,
        "timezone": r.room_tz,
        "stage": stage.key(),
        "link": format!("/j/{code}"),
        "join_url": crate::join_link::url(public_base_url, &r.join_code),
        "audience": if r.is_teacher { "teacher" } else { "student" },
        "students": r.students,
        "minutes": minutes_left(r.scheduled_at, now),
    })
}

/// The e-mail's variables.
fn mail_vars(r: &Recipient, stage: Stage, config: &AppConfig, now: DateTime<Utc>) -> TemplateVars {
    let locale = r.preferred_language.as_str();
    let tz = crate::timezone::parse_tz(&r.room_tz);
    let mut vars = TemplateVars::new()
        .with("stage", stage.key())
        .with("room_name", r.room_name.clone())
        .with(
            "session_title",
            crate::attendance::session_label(locale, r.title.as_deref(), r.sequence_no),
        )
        .with(
            "session_time",
            format_session_time_dual(
                r.scheduled_at,
                locale,
                &r.room_tz,
                r.user_timezone.as_deref(),
            ),
        )
        .with(
            "time",
            super::format::format_clock(r.scheduled_at, locale, tz),
        )
        .with("day", day_label(locale, r.scheduled_at, now, tz))
        .with(
            "minutes",
            format_count(minutes_left(r.scheduled_at, now) as usize, locale),
        )
        // AF-036 fix pass 1: the stage B subject says «٩ دقائق», "1 minute".
        .with(
            "minutes_phrase",
            super::format::minutes_phrase(minutes_left(r.scheduled_at, now) as usize, locale),
        )
        .with("count", format_count(r.students.max(0) as usize, locale))
        // The أميرة's stage A subject: «١٥ طالبة», «٣ طالبات», «طالبتان».
        .with(
            "students_phrase",
            super::format::students_phrase(r.students.max(0) as usize, locale),
        )
        .with(
            "session_url",
            format!(
                "{}/sessions/{}",
                config.app_base_url.trim_end_matches('/'),
                r.session_id
            ),
        )
        // AF-030 (R8): the join link is the button; never a Meet address and
        // never the mode.
        .with(
            "join_url",
            crate::join_link::url(&config.public_base_url, &r.join_code),
        );
    if r.is_teacher {
        vars = vars.with("audience", "teacher");
    }
    vars
}

/// Queues one stage e-mail on `conn` (claimed first); `true` when queued.
async fn queue_mail(
    conn: &mut PgConnection,
    config: &AppConfig,
    r: &Recipient,
    stage: Stage,
    now: DateTime<Utc>,
) -> Result<bool, sqlx::Error> {
    let key = mail_key(stage, r.session_id, r.user_id, r.scheduled_at);
    if !claim(
        conn,
        &key,
        stage.claim_kind(),
        r.session_id,
        Some(r.user_id),
        None,
        now,
    )
    .await?
    {
        return Ok(false);
    }
    let id = enqueue_in_tx_returning_id(
        conn,
        config,
        "session_reminder",
        &r.preferred_language,
        &r.email,
        Some(r.user_id),
        mail_vars(r, stage, config, now),
        Some(stage.send_before(r.scheduled_at)),
    )
    .await?;
    if let Some(id) = id {
        sqlx::query("UPDATE reminder_claims SET notification_id = $2 WHERE claim_key = $1")
            .bind(&key)
            .bind(id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(id.is_some())
}

/// Stage A at `now` (the 10-minute loop).
pub async fn run_stage_a(
    pool: &PgPool,
    config: &AppConfig,
    now: DateTime<Utc>,
) -> Result<ReminderCounts, sqlx::Error> {
    let settings = load_settings(pool).await?;
    let mut c = ReminderCounts::default();
    if !settings.a_enabled {
        return Ok(c);
    }
    let rows = recipients(
        pool,
        now,
        now + a_horizon(settings.a_minutes),
        &["scheduled"],
    )
    .await?;
    for group in by_session(rows) {
        let first = &group[0];
        if !a_due(
            first.scheduled_at,
            first.created_at,
            settings.a_minutes,
            now,
        ) {
            continue;
        }
        let mut tx = pool.begin().await?;
        if !still_as_read(
            &mut tx,
            first.session_id,
            first.scheduled_at,
            &["scheduled"],
        )
        .await?
        {
            tx.rollback().await?;
            continue;
        }
        let run = run_key(first.session_id, first.scheduled_at);
        if !claim(
            &mut tx,
            &run,
            "remind_a_run",
            first.session_id,
            None,
            None,
            now,
        )
        .await?
        {
            tx.rollback().await?;
            continue;
        }
        for r in &group {
            let key = notice_key(Stage::A, r.session_id, r.scheduled_at);
            let payload = notice_payload(r, Stage::A, &config.public_base_url, now);
            if in_app::notify(
                &mut tx,
                r.user_id,
                Stage::A.notice_kind(),
                payload,
                Some(&key),
                now,
            )
            .await?
            {
                c.a_notices += 1;
            }
            if config.notifications_enabled
                && mails(r)
                && queue_mail(&mut tx, config, r, Stage::A, now).await?
            {
                c.a_mails += 1;
            }
        }
        tx.commit().await?;
    }
    Ok(c)
}

/// Stage B at `now` (its own 60-second loop, and every `run_jobs`).
pub async fn run_stage_b(
    pool: &PgPool,
    config: &AppConfig,
    now: DateTime<Utc>,
) -> Result<ReminderCounts, sqlx::Error> {
    let settings = load_settings(pool).await?;
    let mut c = ReminderCounts::default();
    if !settings.b_enabled {
        return Ok(c);
    }
    let statuses = ["scheduled", "in_progress"];
    let rows = recipients(
        pool,
        now,
        now + Duration::minutes(settings.b_minutes),
        &statuses,
    )
    .await?;
    // Only those not reminded yet (the notice is written once per user).
    let mut pending: Vec<Recipient> = Vec::new();
    for r in rows {
        if !b_due(r.scheduled_at, settings.b_minutes, now) {
            continue;
        }
        let key = notice_key(Stage::B, r.session_id, r.scheduled_at);
        let done: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM in_app_notifications WHERE user_id = $1 AND dedupe_key = $2)",
        )
        .bind(r.user_id)
        .bind(&key)
        .fetch_one(pool)
        .await?;
        if !done {
            pending.push(r);
        }
    }
    if pending.is_empty() {
        return Ok(c);
    }
    let mut room = if config.notifications_enabled {
        b_mail_room(pool, config, &settings, now).await?
    } else {
        Some(0)
    };
    for group in by_session(pending) {
        let first = &group[0];
        let mut tx = pool.begin().await?;
        if !still_as_read(&mut tx, first.session_id, first.scheduled_at, &statuses).await? {
            tx.rollback().await?;
            continue;
        }
        for r in &group {
            let key = notice_key(Stage::B, r.session_id, r.scheduled_at);
            let payload = notice_payload(r, Stage::B, &config.public_base_url, now);
            if !in_app::notify(
                &mut tx,
                r.user_id,
                Stage::B.notice_kind(),
                payload,
                Some(&key),
                now,
            )
            .await?
            {
                continue; // another run did this one
            }
            c.b_notices += 1;
            if !(config.notifications_enabled && mails(r)) {
                continue;
            }
            if room == Some(0) {
                c.b_mails_held_back += 1;
                continue;
            }
            if queue_mail(&mut tx, config, r, Stage::B, now).await? {
                c.b_mails += 1;
                room = room.map(|n| n.saturating_sub(1));
            }
        }
        tx.commit().await?;
    }
    if c.b_mails_held_back > 0 {
        tracing::warn!(
            held_back = c.b_mails_held_back,
            "reminder stage B: e-mails left out to keep the day's allowance for stage A (in-app notice sent)"
        );
    }
    Ok(c)
}

/// R9: how many stage B e-mails may be queued now (`None`: no limit). Zero
/// when the forecast switched B's e-mail off for today; otherwise what is
/// left of the day's reminder allowance after the e-mails already counted,
/// those still queued, and the stage A e-mails still due today.
pub async fn b_mail_room(
    pool: &PgPool,
    config: &AppConfig,
    settings: &ReminderSettings,
    now: DateTime<Utc>,
) -> Result<Option<usize>, sqlx::Error> {
    let Some(allowance) = budget::class_limit(EmailClass::Reminder, config.email_daily_budget)
    else {
        return Ok(None);
    };
    let today = crate::timezone::muscat_day(now);
    let off: bool =
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM reminder_claims WHERE claim_key = $1)")
            .bind(b_off_key(today))
            .fetch_one(pool)
            .await?;
    if off {
        return Ok(Some(0));
    }
    let (day_start, day_end) = crate::timezone::muscat_day_bounds(now);
    let sent = budget::sent_on_day(pool, now).await?;
    // Reminder e-mails waiting to go today (not counted yet).
    let queued: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM notifications WHERE status IN ('queued', 'sending') \
         AND email_class = $1 AND scheduled_at >= $2 AND scheduled_at < $3",
    )
    .bind(EmailClass::Reminder.as_str())
    .bind(day_start)
    .bind(day_end)
    .fetch_one(pool)
    .await?;
    let still_a = if settings.a_enabled {
        let plan = plan(pool, settings, now, day_end).await?;
        plan.iter()
            .filter(|p| p.a_at.is_some_and(|at| at > now && at < day_end) && !p.a_done)
            .map(|p| p.mails)
            .sum::<usize>()
    } else {
        0
    };
    let used = sent as usize + queued.max(0) as usize + still_a;
    Ok(Some((allowance as usize).saturating_sub(used)))
}

// ─────────────────────────── forecast (R9, 13.5) ───────────────────────────

/// One حلقة in the forecast.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    pub session_id: Uuid,
    pub start: DateTime<Utc>,
    /// Stage A's moment (None: stage off or not due for this حلقة).
    pub a_at: Option<DateTime<Utc>>,
    /// Stage A already ran.
    pub a_done: bool,
    pub b_at: Option<DateTime<Utc>>,
    /// Reminder e-mails one stage costs (verified recipients who did not
    /// switch reminders off).
    pub mails: usize,
}

/// The scheduled online حلقات whose stage moments may fall in
/// `[from, to)`, with their moments and e-mail counts.
pub async fn plan(
    pool: &PgPool,
    settings: &ReminderSettings,
    from: DateTime<Utc>,
    to: DateTime<Utc>,
) -> Result<Vec<Planned>, sqlx::Error> {
    let horizon = a_horizon(settings.a_minutes).max(Duration::minutes(settings.b_minutes));
    let rows = recipients(pool, from, to + horizon, &["scheduled"]).await?;
    let mut out = Vec::new();
    for group in by_session(rows) {
        let first = &group[0];
        let a_at = a_moment(first.scheduled_at, settings.a_minutes);
        let a_ok = settings.a_enabled && first.created_at <= a_at;
        let a_done: bool = sqlx::query_scalar(
            "SELECT EXISTS (SELECT 1 FROM reminder_claims WHERE claim_key = $1)",
        )
        .bind(run_key(first.session_id, first.scheduled_at))
        .fetch_one(pool)
        .await?;
        out.push(Planned {
            session_id: first.session_id,
            start: first.scheduled_at,
            a_at: a_ok.then_some(a_at),
            a_done,
            b_at: settings
                .b_enabled
                .then(|| b_moment(first.scheduled_at, settings.b_minutes)),
            mails: group.iter().filter(|r| mails(r)).count(),
        });
    }
    Ok(out)
}

/// The forecast of one day: what the timetable asks for, and what leaves
/// under the allowance with R9.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Forecast {
    pub date: NaiveDate,
    pub a_mails: usize,
    pub b_mails: usize,
    /// `None`: no daily budget.
    pub allowance: Option<usize>,
    /// B's e-mail switched off for the day.
    pub b_off: bool,
    /// Recipients who get no reminder e-mail at all (even A does not fit;
    /// the earliest حلقات are served first).
    pub without_mail: usize,
    /// حلقات of which at least one recipient gets no e-mail.
    pub sessions_short: usize,
}

impl Forecast {
    pub fn total(&self) -> usize {
        self.a_mails + self.b_mails
    }

    /// Reminder e-mails that actually leave under R9.
    pub fn leaving(&self) -> usize {
        match self.allowance {
            None => self.total(),
            Some(_) if !self.b_off => self.total(),
            Some(_) => self.a_mails - self.without_mail,
        }
    }
}

/// The pure forecast of `date` from its planned حلقات (moments inside the
/// day only) and the day's allowance.
pub fn forecast_day(date: NaiveDate, planned: &[Planned], allowance: Option<usize>) -> Forecast {
    let (start, end) = day_bounds(date);
    let inside = |t: Option<DateTime<Utc>>| t.is_some_and(|t| t >= start && t < end);
    let mut a: Vec<&Planned> = planned
        .iter()
        .filter(|p| inside(p.a_at) && !p.a_done)
        .collect();
    a.sort_by_key(|p| (p.a_at, p.start));
    let a_mails: usize = a.iter().map(|p| p.mails).sum();
    let b_mails: usize = planned
        .iter()
        .filter(|p| inside(p.b_at))
        .map(|p| p.mails)
        .sum();
    let mut f = Forecast {
        date,
        a_mails,
        b_mails,
        allowance,
        b_off: false,
        without_mail: 0,
        sessions_short: 0,
    };
    let Some(allowance) = allowance else { return f };
    if a_mails + b_mails <= allowance {
        return f;
    }
    f.b_off = true;
    let mut left = allowance;
    for p in a {
        let served = p.mails.min(left);
        left -= served;
        if served < p.mails {
            f.without_mail += p.mails - served;
            f.sessions_short += 1;
        }
    }
    f
}

/// Midnight to midnight of `date` in Muscat.
fn day_bounds(date: NaiveDate) -> (DateTime<Utc>, DateTime<Utc>) {
    let at = |d: NaiveDate| {
        Muscat
            .from_local_datetime(&d.and_hms_opt(0, 0, 0).expect("midnight"))
            .single()
            .expect("Muscat has no DST")
            .with_timezone(&Utc)
    };
    (at(date), at(date + Duration::days(1)))
}

pub fn b_off_key(date: NaiveDate) -> String {
    format!("reminder_b_off:{date}")
}

fn forecast_key(date: NaiveDate) -> String {
    format!("reminder_forecast:{date}")
}

/// The super admins (role `admin`).
async fn super_admins(pool: &PgPool) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM users WHERE role::text = 'admin' ORDER BY id")
        .fetch_all(pool)
        .await
}

/// From 20:00 Muscat, once a day: tomorrow's forecast. Above the allowance,
/// stage B's e-mail is switched off for tomorrow and every super admin gets
/// the in-app notice `reminder_forecast` (`{date, total, allowance, a_mails,
/// b_mails, without_mail, sessions_short}`). Returns the forecast when this
/// run made it.
pub async fn run_forecast(
    pool: &PgPool,
    config: &AppConfig,
    now: DateTime<Utc>,
) -> Result<Option<Forecast>, sqlx::Error> {
    if now.with_timezone(&Muscat).hour() < FORECAST_HOUR || !config.notifications_enabled {
        return Ok(None);
    }
    let date = crate::timezone::muscat_day(now) + Duration::days(1);
    let settings = load_settings(pool).await?;
    let mut tx = pool.begin().await?;
    if !claim_day(&mut tx, &forecast_key(date), "reminder_forecast", date, now).await? {
        tx.rollback().await?;
        return Ok(None);
    }
    let (from, to) = day_bounds(date);
    let planned = plan(pool, &settings, from, to).await?;
    let allowance =
        budget::class_limit(EmailClass::Reminder, config.email_daily_budget).map(|n| n as usize);
    let f = forecast_day(date, &planned, allowance);
    if f.b_off {
        claim_day(&mut tx, &b_off_key(date), "reminder_b_off", date, now).await?;
        let payload = json!({
            "date": date,
            "total": f.total(),
            "allowance": f.allowance,
            "a_mails": f.a_mails,
            "b_mails": f.b_mails,
            "without_mail": f.without_mail,
            "sessions_short": f.sessions_short,
        });
        for admin in super_admins(pool).await? {
            in_app::notify(
                &mut tx,
                admin,
                in_app::KIND_REMINDER_FORECAST,
                payload.clone(),
                Some(&forecast_key(date)),
                now,
            )
            .await?;
        }
        tracing::warn!(
            %date,
            total = f.total(),
            allowance = ?f.allowance,
            without_mail = f.without_mail,
            "reminder forecast over the day's allowance: stage B e-mail off for that day"
        );
    }
    tx.commit().await?;
    Ok(Some(f))
}

// ─────────────────────────── the month ───────────────────────────

/// The month's e-mails and budget (`GET /api/admin/settings`'s `email_month`).
pub async fn month_count(
    pool: &PgPool,
    config: &AppConfig,
    now: DateTime<Utc>,
) -> Result<(u32, u32), sqlx::Error> {
    Ok((
        budget::sent_in_month(pool, now).await?,
        config.email_monthly_budget,
    ))
}

/// Once a Muscat month, when the e-mails counted since the 1st reach 80% of
/// `EMAIL_MONTHLY_BUDGET`: the in-app notice `email_month_80` (`{month, sent,
/// budget}`) to every super admin. Returns the notices written.
pub async fn run_month_notice(
    pool: &PgPool,
    config: &AppConfig,
    now: DateTime<Utc>,
) -> Result<usize, sqlx::Error> {
    let budget = config.email_monthly_budget;
    if budget == 0 {
        return Ok(0);
    }
    let sent = budget::sent_in_month(pool, now).await?;
    if u64::from(sent) * 100 < u64::from(budget) * u64::from(budget::MONTH_WARN_PERCENT) {
        return Ok(0);
    }
    let month = crate::timezone::muscat_day(now).format("%Y-%m").to_string();
    let key = format!("email_month_80:{month}");
    let payload = json!({ "month": month, "sent": sent, "budget": budget });
    let mut conn = pool.acquire().await?;
    let mut n = 0;
    for admin in super_admins(pool).await? {
        if in_app::notify(
            &mut conn,
            admin,
            in_app::KIND_EMAIL_MONTH_80,
            payload.clone(),
            Some(&key),
            now,
        )
        .await?
        {
            n += 1;
        }
    }
    if n > 0 {
        tracing::warn!(%month, sent, budget, "e-mails this month passed 80% of EMAIL_MONTHLY_BUDGET");
    }
    Ok(n)
}

/// Everything of AF-036 in the 10-minute loop (and `run-jobs`).
pub async fn run_all(
    pool: &PgPool,
    config: &AppConfig,
    now: DateTime<Utc>,
) -> Result<ReminderCounts, sqlx::Error> {
    let a = run_stage_a(pool, config, now).await?;
    let b = run_stage_b(pool, config, now).await?;
    let forecast = run_forecast(pool, config, now).await?;
    let month = run_month_notice(pool, config, now).await?;
    Ok(ReminderCounts {
        a_mails: a.a_mails,
        a_notices: a.a_notices,
        b_mails: b.b_mails,
        b_notices: b.b_notices,
        b_mails_held_back: b.b_mails_held_back,
        forecast_notices: usize::from(forecast.is_some_and(|f| f.b_off)),
        month_notices: month,
    })
}

/// Group helper for reports (tests): planned حلقات by date.
pub fn by_date(planned: &[Planned]) -> BTreeMap<NaiveDate, Vec<&Planned>> {
    let mut out: BTreeMap<NaiveDate, Vec<&Planned>> = BTreeMap::new();
    for p in planned {
        out.entry(crate::timezone::muscat_day(p.start))
            .or_default()
            .push(p);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Muscat wall time.
    fn mct(y: i32, m: u32, d: u32, h: u32, min: u32) -> DateTime<Utc> {
        Muscat
            .with_ymd_and_hms(y, m, d, h, min, 0)
            .unwrap()
            .with_timezone(&Utc)
    }

    #[test]
    fn stage_a_moment_just_before_the_night_is_not_lost() {
        // 00:55 حلقة with A at 180 min: moment 21:55 the evening before (not
        // night); the next run at 22:04 still sends it; one at 22:20 waits.
        let start = mct(2030, 5, 7, 0, 55);
        let created = mct(2030, 5, 1, 9, 0);
        assert_eq!(a_moment(start, 180), mct(2030, 5, 6, 21, 55));
        assert!(a_due(start, created, 180, mct(2030, 5, 6, 22, 4)));
        assert!(!a_due(start, created, 180, mct(2030, 5, 6, 22, 20)));
    }

    #[test]
    fn stage_a_at_its_minute_and_the_night_rule() {
        // 19:00 حلقة: A at 16:00.
        assert_eq!(
            a_moment(mct(2030, 5, 6, 19, 0), 180),
            mct(2030, 5, 6, 16, 0)
        );
        // 07:30 حلقة: 04:30 is night → 20:00 the evening before.
        assert_eq!(
            a_moment(mct(2030, 5, 7, 7, 30), 180),
            mct(2030, 5, 6, 20, 0)
        );
        // 01:00 حلقة: 22:00 the evening before is night → 20:00 that evening.
        assert_eq!(a_moment(mct(2030, 5, 7, 1, 0), 180), mct(2030, 5, 6, 20, 0));
        // 09:00 حلقة: 06:00 is morning, kept.
        assert_eq!(a_moment(mct(2030, 5, 7, 9, 0), 180), mct(2030, 5, 7, 6, 0));
        // 21:59 moment is not night.
        assert_eq!(
            a_moment(mct(2030, 5, 7, 0, 59), 180),
            mct(2030, 5, 6, 21, 59)
        );
        assert!(is_night(mct(2030, 5, 6, 22, 0)));
        assert!(is_night(mct(2030, 5, 7, 5, 59)));
        assert!(!is_night(mct(2030, 5, 7, 6, 0)));
        assert!(!is_night(mct(2030, 5, 6, 21, 59)));
    }

    #[test]
    fn stage_a_due_window() {
        let start = mct(2030, 5, 6, 19, 0);
        let made = mct(2030, 5, 1, 9, 0);
        assert!(!a_due(start, made, 180, mct(2030, 5, 6, 15, 59)));
        assert!(a_due(start, made, 180, mct(2030, 5, 6, 16, 0)));
        assert!(a_due(start, made, 180, mct(2030, 5, 6, 17, 59)));
        // Under an hour before the start: skipped.
        assert!(!a_due(start, made, 180, mct(2030, 5, 6, 18, 0)));
        // Created after A's moment (2 h before): B only.
        assert!(!a_due(
            start,
            mct(2030, 5, 6, 17, 0),
            180,
            mct(2030, 5, 6, 17, 0)
        ));
        // A 60-minute stage A still goes (skip window: 30 minutes).
        assert!(a_due(start, made, 60, mct(2030, 5, 6, 18, 5)));
        assert!(!a_due(start, made, 60, mct(2030, 5, 6, 18, 31)));
        // The night rule: due from 20:00 the evening before; a late run in
        // the night waits for 06:00.
        let early = mct(2030, 5, 7, 7, 30);
        assert!(a_due(early, made, 180, mct(2030, 5, 6, 20, 0)));
        assert!(!a_due(early, made, 180, mct(2030, 5, 6, 23, 0)));
        assert!(a_due(early, made, 180, mct(2030, 5, 7, 6, 0)));
        assert!(!a_due(early, made, 180, mct(2030, 5, 7, 6, 31)));
    }

    #[test]
    fn stage_b_due_until_the_start() {
        let start = mct(2030, 5, 6, 19, 0);
        assert!(!b_due(start, 15, mct(2030, 5, 6, 18, 44)));
        assert!(b_due(start, 15, mct(2030, 5, 6, 18, 45)));
        assert!(b_due(start, 15, mct(2030, 5, 6, 18, 59)));
        assert!(!b_due(start, 15, start));
        assert_eq!(minutes_left(start, mct(2030, 5, 6, 18, 45)), 15);
        assert_eq!(
            minutes_left(start, mct(2030, 5, 6, 18, 45) + Duration::seconds(20)),
            15
        );
        assert_eq!(minutes_left(start, start - Duration::seconds(5)), 1);
        assert_eq!(Stage::A.send_before(start), mct(2030, 5, 6, 18, 30));
        assert_eq!(Stage::B.send_before(start), mct(2030, 5, 6, 19, 10));
    }

    #[test]
    fn keys_carry_the_start() {
        let s = Uuid::nil();
        let u = Uuid::nil();
        let start = mct(2030, 5, 6, 19, 0);
        assert_eq!(key_time(start), "20300506T150000Z");
        assert_eq!(
            mail_key(Stage::A, s, u, start),
            format!("remind_a:{s}:{u}:20300506T150000Z")
        );
        assert_eq!(
            mail_key(Stage::B, s, u, start).split(':').next(),
            Some("remind_b")
        );
        assert_ne!(
            mail_key(Stage::A, s, u, start),
            mail_key(Stage::A, s, u, start + Duration::hours(1))
        );
    }

    #[test]
    fn settings_ranges() {
        assert!(minutes_valid(KEY_A_MINUTES, 60) && minutes_valid(KEY_A_MINUTES, 1440));
        assert!(!minutes_valid(KEY_A_MINUTES, 59) && !minutes_valid(KEY_A_MINUTES, 1441));
        assert!(minutes_valid(KEY_B_MINUTES, 5) && minutes_valid(KEY_B_MINUTES, 60));
        assert!(!minutes_valid(KEY_B_MINUTES, 4) && !minutes_valid(KEY_B_MINUTES, 61));
        assert!(!minutes_valid("other", 10));
        assert_eq!(ReminderSettings::default().a_minutes, 180);
        assert_eq!(ReminderSettings::default().b_minutes, 15);
    }

    /// `n` حلقات of 15 students on one day (16 e-mails a stage each: 15
    /// students and the أميرة), starting 16:00, 17:00, …
    fn day_of(n: usize) -> (NaiveDate, Vec<Planned>) {
        let date = NaiveDate::from_ymd_opt(2030, 5, 7).unwrap();
        let planned = (0..n)
            .map(|i| {
                let start = mct(2030, 5, 7, 16 + i as u32 % 6, 0);
                Planned {
                    session_id: Uuid::new_v4(),
                    start,
                    a_at: Some(a_moment(start, 180)),
                    a_done: false,
                    b_at: Some(b_moment(start, 15)),
                    mails: 16,
                }
            })
            .collect();
        (date, planned)
    }

    #[test]
    fn forecast_at_64_96_and_160() {
        let (d, p) = day_of(2);
        let f = forecast_day(d, &p, Some(70));
        assert_eq!(
            (f.total(), f.b_off, f.without_mail, f.leaving()),
            (64, false, 0, 64)
        );
        let (d, p) = day_of(3);
        let f = forecast_day(d, &p, Some(70));
        assert_eq!(
            (f.total(), f.b_off, f.without_mail, f.leaving()),
            (96, true, 0, 48)
        );
        let (d, p) = day_of(5);
        let f = forecast_day(d, &p, Some(70));
        assert_eq!(
            (
                f.total(),
                f.b_off,
                f.without_mail,
                f.sessions_short,
                f.leaving()
            ),
            (160, true, 10, 1, 70)
        );
        // No budget: everything leaves.
        let f = forecast_day(d, &p, None);
        assert_eq!((f.b_off, f.leaving()), (false, 160));
    }

    /// The phase A report's table: 5, 20 and 50 online حلقات of 15 students
    /// on one day, what the timetable asks for and what leaves under the 70
    /// allowance with R9 (best case: no other mail that day).
    #[test]
    fn report_table_5_20_50() {
        for (n, asked, leaving, without, short) in [
            (5, 160, 70, 10, 1),
            (20, 640, 70, 250, 16),
            (50, 1600, 70, 730, 46),
        ] {
            let (d, p) = day_of(n);
            let f = forecast_day(d, &p, Some(70));
            assert_eq!(
                (f.total(), f.leaving(), f.without_mail, f.sessions_short, f.b_off),
                (asked, leaving, without, short, true),
                "{n}"
            );
        }
    }
}
