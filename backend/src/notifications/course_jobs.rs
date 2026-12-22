// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase D: the reminder jobs of the مقرر (build notes B5, B6, B8;
//! study D8, D32, D33, D37). Every job takes `now`; `run-jobs --now` moves it.
//!
//! - **Course student reminder (B8):** one per حلقة and student in a حضوري
//!   course series, at 20:00 (course zone) the evening before, with the
//!   place. AF-036: online حلقات (course or free) have the two stages of
//!   `reminders.rs` instead.
//! - **Title reminders (R7, D8):** an untitled حلقة hits a stage 7, 4, 2, 1
//!   and 0 days before its date (course zone); from 09:00 each أميرة gets one
//!   e-mail listing the حلقات that hit a stage, and an in-app entry. Each
//!   (حلقة, stage) is claimed first and goes once; a stage reached later the
//!   same day (a series confirmed at 10:00) goes in one more e-mail that day
//!   (fix pass 1, finding 17). A missed day is not caught up.
//! - **Attendance due (D32):** at the scheduled end an in-app entry for the
//!   أميرة (the banners read the same open state).
//! - **Attendance reminder (D32, C4):** `attendance_reminder_after_minutes`
//!   after the end, if still open, one e-mail to the أميرة. Never a second,
//!   and only for حلقات that ended within the last [`TEACHER_MAIL_DAYS`]
//!   days (older ones are the مشرفة's notice and the lists; fix pass 1).
//! - **Notice to the مشرفة (D33, C4):** from `attendance_notice_hour` on the
//!   day after the حلقة's date, if still open, the حلقة is reported once: one
//!   e-mail a day per مشرفة listing every newly reported حلقة of her أميرات
//!   with the older open ones beneath, and an in-app entry per حلقة. No
//!   مشرفة, or a مشرفة's own حلقة: the admins. AF-065: a مشرفة المنصة with
//!   أميرات of her own gets both lists in one e-mail (two when they fall due
//!   at different hours), and is never told about her own حلقات.
//!
//! - **Stale change requests (fix pass 2, finding 7):** a pending request
//!   whose حلقة started or whose مقرر finished becomes `expired`.
//!
//! - **Next year's set-up (AF-049 phase B3, WZ4):** from
//!   [`NEXT_YEAR_NOTICE_DAYS`] days before the last teaching day of a
//!   published مقرر (its zone's date) to that day, one in-app entry
//!   («حان وقت إعداد مقرر العام القادم») for every admin and مشرفة المنصة,
//!   once per مقرر and user. Not for an archived مقرر, nor when another
//!   year already has a newer non-archived مقرر (one whose teaching starts
//!   later, a draft too). No e-mail.
//!
//! E-mail stages claim their `reminder_claims` row first (B6) in the
//! transaction that queues, so a job that runs twice sends once; they run
//! only while e-mail is on (a stage is not burnt while it is off). In-app
//! entries are written either way (deduplicated by their own key). Every
//! claim of an e-mail is linked to the queued row, so a mail the budget drops
//! releases its claim (fix pass 1, finding 1).
//!
//! Fix pass 1 (finding 3): every job leaves out in SQL what it already did
//! (claimed, or written in-app) and handles at most [`JOB_ENQUEUE_CAP`] rows a
//! run, oldest first, instead of skipping the run: a backlog of old open
//! sheets never stops the chase of new ones.

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, NaiveDate, Timelike, Utc};
use serde_json::json;
use sqlx::{Connection, PgConnection, PgPool};
use uuid::Uuid;

use crate::attendance::{self, rules};
use crate::config::AppConfig;
use crate::courses::schedule::local_instant;
use crate::in_app;
use crate::timezone::parse_tz;

use super::format::{format_count, format_session_time};
use super::queue::enqueue_in_tx_returning_id;
use super::templates::TemplateVars;
use super::JOB_ENQUEUE_CAP;

/// R7: days before the حلقة's date.
pub const TITLE_STAGES: [i64; 5] = [7, 4, 2, 1, 0];
/// D8: the title e-mail goes at 09:00 in the course zone.
pub const TITLE_HOUR: u32 = 9;
/// B8: the حضوري reminder goes at 20:00 the evening before (course zone).
pub const IN_PERSON_EVENING_MINUTE: i16 = 20 * 60;
/// B8: the online reminder goes 1 hour before.
pub const ONLINE_BEFORE_MINUTES: i64 = 60;
/// Fix pass 1 (finding 3): the أميرة's attendance e-mail is sent only for
/// حلقات that ended within this many days.
pub const TEACHER_MAIL_DAYS: i64 = 2;
/// AF-049 phase B3 (WZ4): the set-up notice goes this many days before the
/// last teaching day (course zone).
pub const NEXT_YEAR_NOTICE_DAYS: i64 = 30;

/// What one run did (printed by `run-jobs`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CourseJobCounts {
    pub course_reminders: usize,
    pub title_mails: usize,
    pub title_in_app: usize,
    pub attendance_due_in_app: usize,
    pub attendance_reminders: usize,
    pub notice_mails: usize,
    pub notice_in_app: usize,
    /// Fix pass 2 (finding 7): pending change requests closed as `expired`.
    pub requests_expired: usize,
    /// AF-049 phase B3 (WZ4): next year's set-up entries written.
    pub next_year_in_app: usize,
}

pub async fn run(pool: &PgPool, config: &AppConfig, now: DateTime<Utc>) -> Result<CourseJobCounts, sqlx::Error> {
    run_with_cap(pool, config, now, JOB_ENQUEUE_CAP).await
}

/// [`run`] with another per-job cap (tests use a small one).
pub async fn run_with_cap(
    pool: &PgPool,
    config: &AppConfig,
    now: DateTime<Utc>,
    cap: usize,
) -> Result<CourseJobCounts, sqlx::Error> {
    let mut c = CourseJobCounts::default();
    if config.notifications_enabled {
        c.course_reminders = course_student_reminders(pool, config, now, cap).await?;
    }
    title_reminders(pool, config, now, cap, &mut c).await?;
    attendance_due(pool, now, cap, &mut c).await?;
    if config.notifications_enabled {
        c.attendance_reminders = attendance_teacher_reminders(pool, config, now, cap).await?;
    }
    supervisor_notices(pool, config, now, cap, &mut c).await?;
    c.requests_expired = crate::courses::requests::expire_stale(pool, now).await?;
    c.next_year_in_app = next_year_notices(pool, now).await?;
    Ok(c)
}

// ---------------------------------------------------------------------------
// Next year's set-up (AF-049 phase B3, WZ4)
// ---------------------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct NextYearRow {
    id: Uuid,
    name_ar: String,
    academic_year: String,
    surah: Option<i16>,
    timezone: String,
    teaching_ends_on: NaiveDate,
}

/// WZ4: is `today` (the course zone's date) inside the notice's window, from
/// [`NEXT_YEAR_NOTICE_DAYS`] days before the last teaching day to that day?
pub fn next_year_notice_due(today: NaiveDate, teaching_ends_on: NaiveDate) -> bool {
    today >= teaching_ends_on - Duration::days(NEXT_YEAR_NOTICE_DAYS) && today <= teaching_ends_on
}

/// WZ4: one entry per due مقرر for every admin and مشرفة المنصة who does not
/// hold it yet ([`in_app::notify_each`] with the key `course_next_year:<id>`,
/// so a run every ten minutes writes it once and a read entry stays read).
async fn next_year_notices(pool: &PgPool, now: DateTime<Utc>) -> Result<usize, sqlx::Error> {
    // The SQL window is a day wider on each side; the zone's date decides.
    let rows: Vec<NextYearRow> = sqlx::query_as(
        "SELECT c.id, c.name_ar, c.academic_year, c.surah, c.timezone, c.teaching_ends_on FROM courses c \
         WHERE c.published_at IS NOT NULL AND c.archived_at IS NULL \
         AND c.teaching_ends_on >= ($1::timestamptz AT TIME ZONE 'UTC')::date - 1 \
         AND c.teaching_ends_on <= ($1::timestamptz AT TIME ZONE 'UTC')::date + $2::int + 1 \
         AND NOT EXISTS (SELECT 1 FROM courses n WHERE n.archived_at IS NULL \
             AND n.academic_year_id <> c.academic_year_id AND n.teaching_starts_on > c.teaching_starts_on) \
         ORDER BY c.teaching_ends_on, c.id",
    )
    .bind(now)
    .bind(NEXT_YEAR_NOTICE_DAYS as i32)
    .fetch_all(pool)
    .await?;
    let due: Vec<NextYearRow> = rows
        .into_iter()
        .filter(|r| {
            next_year_notice_due(
                rules::local_date(parse_tz(&r.timezone), now),
                r.teaching_ends_on,
            )
        })
        .collect();
    if due.is_empty() {
        return Ok(0);
    }
    let staff: Vec<Uuid> = sqlx::query_scalar(&format!(
        "SELECT id FROM users WHERE role::text IN {} ORDER BY id",
        crate::authz::ADMIN_ROLES_SQL
    ))
    .fetch_all(pool)
    .await?;
    let mut conn = pool.acquire().await?;
    let mut written = 0;
    for r in due {
        let payload = json!({
            "course_id": r.id,
            "course_name": r.name_ar,
            "surah": r.surah,
            "academic_year": r.academic_year,
            "teaching_ends_on": r.teaching_ends_on,
            "link": format!("/admin/courses/setup?from={}", r.id),
        });
        let key = format!("{}:{}", in_app::KIND_COURSE_NEXT_YEAR, r.id);
        written += in_app::notify_each(
            &mut conn,
            &staff,
            in_app::KIND_COURSE_NEXT_YEAR,
            payload,
            &key,
            now,
        )
        .await?;
    }
    Ok(usize::try_from(written).unwrap_or(usize::MAX))
}

/// Keeps the first `cap` items (the oldest: callers sort), with a log line
/// when some wait for the next run.
fn capped<T>(job: &str, mut items: Vec<T>, cap: usize) -> Vec<T> {
    if items.len() > cap {
        tracing::warn!(job, count = items.len(), cap, "job cap reached; the rest wait for the next run");
        items.truncate(cap);
    }
    items
}

fn sql_limit(cap: usize) -> i64 {
    i64::try_from(cap).unwrap_or(i64::MAX)
}

/// B6: claims `key`; `true` when this call took it.
async fn claim(
    conn: &mut PgConnection,
    key: &str,
    kind: &str,
    session_id: Option<Uuid>,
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

async fn link_claim(conn: &mut PgConnection, key: &str, notification_id: Option<Uuid>) -> Result<(), sqlx::Error> {
    link_claims(conn, &[key.to_string()], notification_id).await
}

/// Links claims to the e-mail queued for them (finding 1: a dropped e-mail
/// releases them; "sent" is read from it).
async fn link_claims(conn: &mut PgConnection, keys: &[String], notification_id: Option<Uuid>) -> Result<(), sqlx::Error> {
    if let Some(id) = notification_id {
        sqlx::query("UPDATE reminder_claims SET notification_id = $2 WHERE claim_key = ANY($1)")
            .bind(keys)
            .bind(id)
            .execute(&mut *conn)
            .await?;
    }
    Ok(())
}

fn base_url(config: &AppConfig) -> &str {
    config.app_base_url.trim_end_matches('/')
}

// ---------------------------------------------------------------------------
// Course student reminder (B8)
// ---------------------------------------------------------------------------

#[derive(sqlx::FromRow)]
struct CourseReminderRow {
    session_id: Uuid,
    title: Option<String>,
    sequence_no: Option<i32>,
    scheduled_at: DateTime<Utc>,
    room_name: String,
    course_tz: String,
    delivery_mode: String,
    /// AF-030: the series' join code.
    join_code: String,
    place_name: Option<String>,
    user_id: Uuid,
    email: String,
    preferred_language: String,
    user_timezone: Option<String>,
}

/// B8: the moment of the one reminder of a course حلقة.
pub fn course_reminder_at(in_person: bool, tz: chrono_tz::Tz, scheduled_at: DateTime<Utc>) -> DateTime<Utc> {
    if in_person {
        let eve = rules::local_date(tz, scheduled_at) - Duration::days(1);
        local_instant(tz, eve, IN_PERSON_EVENING_MINUTE)
    } else {
        scheduled_at - Duration::minutes(ONLINE_BEFORE_MINUTES)
    }
}

async fn course_student_reminders(
    pool: &PgPool,
    config: &AppConfig,
    now: DateTime<Utc>,
    cap: usize,
) -> Result<usize, sqlx::Error> {
    let rows: Vec<CourseReminderRow> = sqlx::query_as(
        "SELECT s.id AS session_id, s.title, s.sequence_no, s.scheduled_at, r.name AS room_name, \
         c.timezone AS course_tz, r.delivery_mode, \
         r.join_code, \
         (SELECT p.name_ar FROM places p WHERE p.id = COALESCE(s.place_id, r.place_id)) AS place_name, \
         u.id AS user_id, u.email, u.preferred_language, u.timezone AS user_timezone \
         FROM sessions s JOIN rooms r ON r.id = s.room_id JOIN courses c ON c.id = r.course_id \
         JOIN enrollments e ON e.room_id = r.id AND e.status = 'approved' \
         JOIN users u ON u.id = e.student_id \
         WHERE s.status = 'scheduled' AND r.series_state = 'confirmed' AND r.is_active \
         AND r.delivery_mode = 'in_person' \
         AND c.published_at IS NOT NULL AND c.archived_at IS NULL \
         AND u.email_verified_at IS NOT NULL \
         AND s.scheduled_at > $1 AND s.scheduled_at <= $1 + interval '36 hours' \
         AND NOT EXISTS (SELECT 1 FROM reminder_claims rc \
             WHERE rc.claim_key = 'course_reminder:' || s.id::text || ':' || u.id::text) \
         ORDER BY s.scheduled_at, s.id, u.id",
    )
    .bind(now)
    .fetch_all(pool)
    .await?;
    let due: Vec<CourseReminderRow> = rows
        .into_iter()
        .filter(|r| {
            let in_person = r.delivery_mode == crate::courses::DELIVERY_IN_PERSON;
            now >= course_reminder_at(in_person, parse_tz(&r.course_tz), r.scheduled_at)
        })
        .collect();
    let due = capped("course_session_reminder", due, cap);
    let mut sent = 0;
    for row in due {
        let mut tx = pool.begin().await?;
        // Review 3 (finding 3): the حلقة may have been moved or cancelled
        // since the list was read. Re-read it under a share lock: a move then
        // either waits for this claim (and drops its queued mail when it
        // releases the reminders) or has already happened (and is skipped
        // here, so the claim never blocks the reminder for the new time).
        let current: Option<(DateTime<Utc>, String)> =
            sqlx::query_as("SELECT scheduled_at, status::text FROM sessions WHERE id = $1 FOR SHARE")
                .bind(row.session_id)
                .fetch_optional(&mut *tx)
                .await?;
        if !matches!(&current, Some((at, status)) if *at == row.scheduled_at && status == "scheduled") {
            tx.rollback().await?;
            continue;
        }
        let key = format!("course_reminder:{}:{}", row.session_id, row.user_id);
        if !claim(&mut tx, &key, "course_reminder", Some(row.session_id), Some(row.user_id), None, now).await? {
            tx.rollback().await?;
            continue;
        }
        let locale = row.preferred_language.as_str();
        let session_time = super::format::format_session_time_dual(
            row.scheduled_at,
            locale,
            &row.course_tz,
            row.user_timezone.as_deref(),
        );
        let mut vars = TemplateVars::new()
            .with("session_title", attendance::session_label(locale, row.title.as_deref(), row.sequence_no))
            .with("room_name", row.room_name)
            .with("session_time", session_time)
            .with("session_url", format!("{}/sessions/{}", base_url(config), row.session_id))
            // AF-030 (plan 7.2 row 3): the join link is the button, with the
            // sentence online and the place for حضوري; never a Meet address.
            .with("join_url", crate::join_link::url(&config.public_base_url, &row.join_code));
        if row.delivery_mode == crate::courses::DELIVERY_IN_PERSON {
            vars = vars.with("place_name", row.place_name.unwrap_or_default());
        }
        let id = enqueue_in_tx_returning_id(
            &mut tx,
            config,
            "session_reminder",
            locale,
            &row.email,
            Some(row.user_id),
            vars,
            Some(row.scheduled_at),
        )
        .await?;
        link_claim(&mut tx, &key, id).await?;
        tx.commit().await?;
        sent += 1;
    }
    Ok(sent)
}

// ---------------------------------------------------------------------------
// Title reminders (R7, D8)
// ---------------------------------------------------------------------------

#[derive(sqlx::FromRow, Clone)]
struct UntitledRow {
    session_id: Uuid,
    sequence_no: Option<i32>,
    scheduled_at: DateTime<Utc>,
    room_id: Uuid,
    room_name: String,
    teacher_id: Uuid,
    timezone: String,
    email: String,
    preferred_language: String,
    name: String,
    verified: bool,
}

/// R7: the stage (days before) an untitled حلقة hits at `now`, or `None`.
/// Before 09:00 (course zone) nothing hits; a حلقة that has started is
/// not reminded.
pub fn title_stage(tz: chrono_tz::Tz, scheduled_at: DateTime<Utc>, now: DateTime<Utc>) -> Option<i64> {
    let local_now = now.with_timezone(&tz);
    if local_now.hour() < TITLE_HOUR || scheduled_at <= now {
        return None;
    }
    let days = (rules::local_date(tz, scheduled_at) - local_now.date_naive()).num_days();
    TITLE_STAGES.contains(&days).then_some(days)
}

fn when_label(locale: &str, days: i64) -> String {
    match (locale, days) {
        ("en", 0) => "today".into(),
        ("en", 1) => "tomorrow".into(),
        ("en", n) => format!("in {n} days"),
        ("fr", 0) => "aujourd'hui".into(),
        ("fr", 1) => "demain".into(),
        ("fr", n) => format!("dans {n} jours"),
        (_, 0) => "اليوم".into(),
        (_, 1) => "غدًا".into(),
        (_, 2) => "بعد يومين".into(),
        (_, n) => format!("بعد {} أيام", format_count(n as usize, "ar")),
    }
}

async fn title_reminders(
    pool: &PgPool,
    config: &AppConfig,
    now: DateTime<Utc>,
    cap: usize,
    counts: &mut CourseJobCounts,
) -> Result<(), sqlx::Error> {
    let rows: Vec<UntitledRow> = sqlx::query_as(
        "SELECT s.id AS session_id, s.sequence_no, s.scheduled_at, r.id AS room_id, r.name AS room_name, \
         r.teacher_id, c.timezone, u.email, u.preferred_language, u.name, \
         (u.email_verified_at IS NOT NULL) AS verified \
         FROM sessions s JOIN rooms r ON r.id = s.room_id JOIN courses c ON c.id = r.course_id \
         JOIN users u ON u.id = r.teacher_id \
         WHERE r.series_state = 'confirmed' AND r.is_active \
         AND c.published_at IS NOT NULL AND c.archived_at IS NULL \
         AND s.status::text <> 'cancelled' AND (s.title IS NULL OR btrim(s.title) = '') \
         AND s.scheduled_at > $1 AND s.scheduled_at <= $1 + interval '9 days' \
         ORDER BY s.scheduled_at, s.id",
    )
    .bind(now)
    .fetch_all(pool)
    .await?;
    let mut by_teacher: BTreeMap<Uuid, Vec<(UntitledRow, i64, NaiveDate)>> = BTreeMap::new();
    for row in rows {
        let tz = parse_tz(&row.timezone);
        if let Some(days) = title_stage(tz, row.scheduled_at, now) {
            let today = now.with_timezone(&tz).date_naive();
            by_teacher.entry(row.teacher_id).or_default().push((row, days, today));
        }
    }
    let teachers = capped("title_reminder", by_teacher.into_iter().collect(), cap);
    for (teacher_id, items) in teachers {
        let today = items[0].2;
        // Fix pass 1 (finding 17): each (حلقة, stage) is claimed first, in
        // the order of the list (two runs at once wait on the same first
        // claim), so a stage reached after the day's entry and e-mail went
        // still gets one more of each, and never twice.
        // In-app: the stages not yet listed, in one entry.
        let mut tx = pool.begin().await?;
        let mut listed = Vec::new();
        for (row, days, _) in &items {
            let key = format!("title_app:{}:{}", row.session_id, days);
            if claim(&mut tx, &key, "title_app", Some(row.session_id), Some(teacher_id), Some(today), now).await? {
                listed.push((row, *days));
            }
        }
        if listed.is_empty() {
            tx.rollback().await?;
        } else {
            let payload = json!({
                "date": today,
                "sessions": listed.iter().map(|(r, days)| json!({
                    "session_id": r.session_id, "room_id": r.room_id, "room_name": r.room_name,
                    "sequence_no": r.sequence_no, "scheduled_at": r.scheduled_at, "days_left": days,
                    "timezone": r.timezone,
                })).collect::<Vec<_>>(),
            });
            in_app::notify(&mut tx, teacher_id, in_app::KIND_TITLE_REMINDER, payload, None, now).await?;
            tx.commit().await?;
            counts.title_in_app += 1;
        }

        let first = &items[0].0;
        if !config.notifications_enabled || !first.verified {
            continue;
        }
        let mut tx = pool.begin().await?;
        let mut claimed = Vec::new();
        let mut keys = Vec::new();
        for (row, days, _) in &items {
            let key = format!("title:{}:{}", row.session_id, days);
            if claim(&mut tx, &key, "title", Some(row.session_id), Some(teacher_id), Some(today), now).await? {
                claimed.push((row, *days));
                keys.push(key);
            }
        }
        if claimed.is_empty() {
            tx.rollback().await?;
            continue;
        }
        let locale = first.preferred_language.as_str();
        let lines: Vec<String> = claimed
            .iter()
            .map(|(r, days)| {
                format!(
                    "«{}» — {} — {} ({})",
                    r.room_name,
                    attendance::session_label(locale, None, r.sequence_no),
                    format_session_time(r.scheduled_at, locale, &r.timezone),
                    when_label(locale, *days)
                )
            })
            .collect();
        let one_room = claimed.iter().all(|(r, _)| r.room_id == claimed[0].0.room_id);
        let link = if one_room {
            format!("{}/series/{}/titles", base_url(config), claimed[0].0.room_id)
        } else {
            format!("{}/my-series", base_url(config))
        };
        let vars = TemplateVars::new()
            .with("name", first.name.clone())
            .with("count", format_count(claimed.len(), locale))
            .with("app_url", link)
            .with_list_lines(lines);
        let id = enqueue_in_tx_returning_id(&mut tx, config, "title_reminder", locale, &first.email, Some(teacher_id), vars, None)
            .await?;
        link_claims(&mut tx, &keys, id).await?;
        tx.commit().await?;
        counts.title_mails += 1;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Attendance (D32, D33)
// ---------------------------------------------------------------------------

#[derive(sqlx::FromRow, Clone)]
struct OpenRow {
    session_id: Uuid,
    room_id: Uuid,
    room_name: String,
    title: Option<String>,
    sequence_no: Option<i32>,
    scheduled_at: DateTime<Utc>,
    duration_minutes: i32,
    timezone: String,
    reminder_after: i32,
    notice_hour: i16,
    teacher_id: Uuid,
    teacher_name: String,
    teacher_email: String,
    teacher_language: String,
    teacher_verified: bool,
    /// The أميرة is a مشرفة herself (her own حلقات go to the admins).
    teacher_is_supervisor: bool,
    supervisor_id: Option<Uuid>,
}

/// SQL (on `sessions s`, `courses c`, `$1` = now): the notice moment of D33
/// has come, `attendance_notice_hour`:00 (course zone) on the day after the
/// حلقة's date (`rules::notice_at`, which the job checks again).
const NOTICE_DUE_SQL: &str = " AND ((((s.scheduled_at AT TIME ZONE c.timezone)::date + 1)::timestamp \
     + make_interval(hours => LEAST(GREATEST(c.attendance_notice_hour::int, 0), 23))) AT TIME ZONE c.timezone) <= $1";

/// The حلقة was reported to its مشرفة (or the admins) by e-mail.
const NOTICE_CLAIMED_SQL: &str =
    "EXISTS (SELECT 1 FROM reminder_claims rc WHERE rc.claim_key = 'attendance_notice:' || s.id::text)";

/// The حلقة was reported in-app (e-mail off).
const NOTICE_IN_APP_SQL: &str = "EXISTS (SELECT 1 FROM in_app_notifications n \
     WHERE n.kind = 'attendance_notice' AND n.dedupe_key = 'attendance_notice:' || s.id::text)";

/// The open sheets at `now` (`attendance::open_where`) that also meet
/// `extra` (SQL starting with ` AND`, `$1` = now), oldest first, at most
/// `cap` (fix pass 1, finding 3: what a job already did is left out in SQL,
/// so old sheets never fill the batch).
async fn open_rows(pool: &PgPool, now: DateTime<Utc>, extra: &str, cap: usize) -> Result<Vec<OpenRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT s.id AS session_id, s.room_id, r.name AS room_name, s.title, s.sequence_no, s.scheduled_at, \
         s.duration_minutes, c.timezone, c.attendance_reminder_after_minutes AS reminder_after, \
         c.attendance_notice_hour AS notice_hour, r.teacher_id, {full} AS teacher_name, tu.email AS teacher_email, \
         tu.preferred_language AS teacher_language, (tu.email_verified_at IS NOT NULL) AS teacher_verified, \
         (tu.role::text = 'supervisor') AS teacher_is_supervisor, \
         (SELECT ts.supervisor_id FROM teacher_supervision ts WHERE ts.teacher_id = r.teacher_id) AS supervisor_id \
         FROM sessions s JOIN rooms r ON r.id = s.room_id JOIN courses c ON c.id = r.course_id \
         JOIN users tu ON tu.id = r.teacher_id \
         WHERE {open}{extra} ORDER BY s.scheduled_at, s.id LIMIT $2",
        full = crate::name_parts::sql_full_name("tu."),
        open = attendance::open_where("$1"),
    ))
    .bind(now)
    .bind(sql_limit(cap))
    .fetch_all(pool)
    .await
}

fn session_payload(r: &OpenRow) -> serde_json::Value {
    json!({
        "session_id": r.session_id, "room_id": r.room_id, "room_name": r.room_name,
        "title": r.title, "sequence_no": r.sequence_no, "scheduled_at": r.scheduled_at,
        "timezone": r.timezone, "teacher_id": r.teacher_id, "teacher_name": r.teacher_name,
    })
}

async fn attendance_due(
    pool: &PgPool,
    now: DateTime<Utc>,
    cap: usize,
    counts: &mut CourseJobCounts,
) -> Result<(), sqlx::Error> {
    let rows = open_rows(
        pool,
        now,
        " AND NOT EXISTS (SELECT 1 FROM in_app_notifications n \
           WHERE n.user_id = r.teacher_id AND n.dedupe_key = 'attendance_due:' || s.id::text)",
        cap,
    )
    .await?;
    let mut conn = pool.acquire().await?;
    for r in &rows {
        let key = format!("attendance_due:{}", r.session_id);
        if in_app::notify(&mut conn, r.teacher_id, in_app::KIND_ATTENDANCE_DUE, session_payload(r), Some(&key), now).await? {
            counts.attendance_due_in_app += 1;
        }
    }
    Ok(())
}

async fn attendance_teacher_reminders(
    pool: &PgPool,
    config: &AppConfig,
    now: DateTime<Utc>,
    cap: usize,
) -> Result<usize, sqlx::Error> {
    // Her address verified, the moment reached, ended within the last
    // TEACHER_MAIL_DAYS days, not claimed yet.
    let extra = format!(
        " AND tu.email_verified_at IS NOT NULL \
         AND s.scheduled_at + make_interval(mins => GREATEST(s.duration_minutes, 0) \
             + GREATEST(c.attendance_reminder_after_minutes, 0)) <= $1 \
         AND s.scheduled_at + make_interval(mins => GREATEST(s.duration_minutes, 0)) > $1 - interval '{TEACHER_MAIL_DAYS} days' \
         AND NOT EXISTS (SELECT 1 FROM reminder_claims rc WHERE rc.claim_key = 'attendance_teacher:' || s.id::text)"
    );
    let rows: Vec<OpenRow> = open_rows(pool, now, &extra, cap)
        .await?
        .into_iter()
        .filter(|r| r.teacher_verified && now >= rules::reminder_at(r.scheduled_at, r.duration_minutes, r.reminder_after))
        .collect();
    let mut sent = 0;
    for r in rows {
        let mut tx = pool.begin().await?;
        let key = format!("attendance_teacher:{}", r.session_id);
        if !claim(&mut tx, &key, "attendance_teacher", Some(r.session_id), Some(r.teacher_id), None, now).await? {
            tx.rollback().await?;
            continue;
        }
        let locale = r.teacher_language.as_str();
        let mut vars = TemplateVars::new()
            .with("name", r.teacher_name.clone())
            .with("room_name", r.room_name.clone())
            .with("session_label", attendance::session_label(locale, r.title.as_deref(), r.sequence_no))
            .with("session_time", format_session_time(r.scheduled_at, locale, &r.timezone))
            .with("sheet_url", format!("{}/sessions/{}/attendance", base_url(config), r.session_id));
        // AF-035 (plan 5.9.6): read from Google Meet with students left: the
        // line says how many (`att.meet.reminderLeft`).
        let left: i64 = sqlx::query_scalar(&format!(
            "SELECT {} FROM sessions s WHERE s.id = $1",
            crate::attendance::meet::LEFT_SQL
        ))
        .bind(r.session_id)
        .fetch_one(&mut *tx)
        .await?;
        if left > 0 {
            vars = vars.with("left_count", left.to_string());
        }
        let id = enqueue_in_tx_returning_id(
            &mut tx,
            config,
            "attendance_reminder",
            locale,
            &r.teacher_email,
            Some(r.teacher_id),
            vars,
            None,
        )
        .await?;
        link_claim(&mut tx, &key, id).await?;
        tx.commit().await?;
        sent += 1;
    }
    Ok(sent)
}

/// Who is told about a حلقة of this أميرة (D33): her مشرفة, or the admins
/// when she has none or is a مشرفة herself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum NoticeTarget {
    Supervisor(Uuid),
    Admins,
}

impl NoticeTarget {
    /// The end of the claim key of the day's e-mail.
    fn key(&self) -> &'static str {
        match self {
            NoticeTarget::Supervisor(_) => "supervisor",
            NoticeTarget::Admins => "admins",
        }
    }
}

pub fn notice_target(teacher_is_supervisor: bool, supervisor_id: Option<Uuid>) -> NoticeTarget {
    match (teacher_is_supervisor, supervisor_id) {
        (false, Some(s)) => NoticeTarget::Supervisor(s),
        _ => NoticeTarget::Admins,
    }
}

#[derive(sqlx::FromRow, Clone)]
struct Recipient {
    id: Uuid,
    email: String,
    preferred_language: String,
    name: String,
    verified: bool,
}

async fn recipients(pool: &PgPool, target: NoticeTarget) -> Result<Vec<Recipient>, sqlx::Error> {
    match target {
        NoticeTarget::Supervisor(id) => {
            sqlx::query_as(
                "SELECT id, email, preferred_language, name, (email_verified_at IS NOT NULL) AS verified \
                 FROM users WHERE id = $1",
            )
            .bind(id)
            .fetch_all(pool)
            .await
        }
        // AF-031 (P11): "the admins" are the super admins and platform staff.
        NoticeTarget::Admins => {
            sqlx::query_as(&format!(
                "SELECT id, email, preferred_language, name, (email_verified_at IS NOT NULL) AS verified \
                 FROM users WHERE role IN {} ORDER BY created_at",
                crate::authz::ADMIN_ROLES_SQL
            ))
            .fetch_all(pool)
            .await
        }
    }
}

fn notice_line(locale: &str, r: &OpenRow) -> String {
    format!(
        "{} — «{}» — {} — {}",
        r.teacher_name,
        r.room_name,
        attendance::session_label(locale, r.title.as_deref(), r.sequence_no),
        format_session_time(r.scheduled_at, locale, &r.timezone)
    )
}

fn older_heading(locale: &str) -> &'static str {
    match locale {
        "en" => "Still open from earlier days:",
        "fr" => "Toujours ouvertes depuis les jours précédents :",
        _ => "وما زالت هذه مفتوحة من أيام سابقة:",
    }
}

fn by_target(rows: Vec<OpenRow>) -> BTreeMap<NoticeTarget, Vec<OpenRow>> {
    let mut out: BTreeMap<NoticeTarget, Vec<OpenRow>> = BTreeMap::new();
    for r in rows {
        out.entry(notice_target(r.teacher_is_supervisor, r.supervisor_id)).or_default().push(r);
    }
    out
}

/// A حلقة is never reported to the أميرة who holds it (AF-065: a مشرفة المنصة
/// is one of the admins her own حلقات are reported to; the others hear of it).
fn hears_of(p: &Recipient, r: &OpenRow) -> bool {
    p.id != r.teacher_id
}

/// Somebody has an address to tell about `r`, but all of them had today's
/// e-mail of the group before this run (`claimed`: those who had not).
fn waits_for_tomorrow(verified: &[&Recipient], claimed: &[(&Recipient, String)], r: &OpenRow) -> bool {
    verified.iter().any(|p| hears_of(p, r)) && !claimed.iter().any(|(p, _)| hears_of(p, r))
}

/// One person's notice e-mail of this run, over every group she is told
/// about: her claims of the day, the newly reported حلقات, the older ones.
struct Digest<'a> {
    person: &'a Recipient,
    keys: Vec<String>,
    new: Vec<&'a OpenRow>,
    older: Vec<&'a OpenRow>,
}

async fn supervisor_notices(
    pool: &PgPool,
    config: &AppConfig,
    now: DateTime<Utc>,
    cap: usize,
    counts: &mut CourseJobCounts,
) -> Result<(), sqlx::Error> {
    let email_on = config.notifications_enabled;
    // New: not reported yet (by e-mail while it is on, in-app while it is off).
    let new_sql = format!(
        "{NOTICE_DUE_SQL} AND NOT {}",
        if email_on { NOTICE_CLAIMED_SQL } else { NOTICE_IN_APP_SQL }
    );
    let rows: Vec<OpenRow> = open_rows(pool, now, &new_sql, cap)
        .await?
        .into_iter()
        .filter(|r| now >= rules::notice_at(parse_tz(&r.timezone), r.scheduled_at, r.notice_hour))
        .collect();
    if rows.is_empty() {
        return Ok(());
    }
    // The ones reported on earlier days and still open, listed beneath.
    let older = if email_on {
        by_target(open_rows(pool, now, &format!("{NOTICE_DUE_SQL} AND {NOTICE_CLAIMED_SQL}"), cap).await?)
    } else {
        BTreeMap::new()
    };
    let mut groups = Vec::new();
    for (target, items) in by_target(rows) {
        groups.push((target, recipients(pool, target).await?, items));
    }
    // In-app: one entry per حلقة and recipient, whatever e-mail does.
    let mut conn = pool.acquire().await?;
    for (_, people, items) in &groups {
        for r in items {
            let key = format!("attendance_notice:{}", r.session_id);
            for p in people.iter().filter(|p| hears_of(p, r)) {
                if in_app::notify(&mut conn, p.id, in_app::KIND_ATTENDANCE_NOTICE, session_payload(r), Some(&key), now).await? {
                    counts.notice_in_app += 1;
                }
            }
        }
    }
    drop(conn);
    if !email_on {
        return Ok(());
    }

    // The claims, group by group: one e-mail a day per person and group. A
    // مشرفة المنصة with أميرات of her own is in two groups (AF-065), and they
    // may fall due at different hours of the day, so neither uses up the
    // other's claim.
    let mut tx = pool.begin().await?;
    let mut digests: Vec<Digest> = Vec::new();
    let mut reported: Vec<(&Vec<Recipient>, &OpenRow)> = Vec::new();
    for (target, people, items) in &groups {
        let today = now.with_timezone(&parse_tz(&items[0].timezone)).date_naive();
        let verified: Vec<&Recipient> = people.iter().filter(|p| p.verified).collect();
        // A savepoint: a group with nothing to report leaves no claim.
        let mut group_tx = tx.begin().await?;
        let mut claimed = Vec::new();
        for p in &verified {
            let key = format!("attendance_notice_digest:{}:{today}:{}", p.id, target.key());
            if claim(&mut group_tx, &key, "attendance_notice_digest", None, Some(p.id), Some(today), now).await? {
                claimed.push((*p, key));
            }
        }
        let mut new = Vec::new();
        for r in items {
            // Today's e-mail went already: this one is reported tomorrow.
            // Nobody can be e-mailed (no verified address): the claim says
            // the حلقة was reported (in-app), so it is not picked again.
            if waits_for_tomorrow(&verified, &claimed, r) {
                continue;
            }
            let key = format!("attendance_notice:{}", r.session_id);
            if claim(&mut group_tx, &key, "attendance_notice", Some(r.session_id), None, None, now).await? {
                new.push(r);
            }
        }
        if new.is_empty() {
            group_tx.rollback().await?;
            continue;
        }
        group_tx.commit().await?;
        let older_items = older.get(target).map(Vec::as_slice).unwrap_or_default();
        for (p, key) in claimed {
            let at = digests.iter().position(|d| d.person.id == p.id).unwrap_or_else(|| {
                digests.push(Digest { person: p, keys: Vec::new(), new: Vec::new(), older: Vec::new() });
                digests.len() - 1
            });
            let d = &mut digests[at];
            d.keys.push(key);
            d.new.extend(new.iter().copied().filter(|r| hears_of(p, r)));
            d.older.extend(older_items.iter().filter(|r| hears_of(p, r)));
        }
        reported.extend(new.into_iter().map(|r| (people, r)));
    }

    // One e-mail per person, with the lists of all her groups.
    let mut mails: BTreeMap<Uuid, Uuid> = BTreeMap::new();
    for d in &digests {
        // Only her own حلقات were new: no e-mail, but her day's claim stays,
        // so the group's next e-mail is tomorrow for all of them.
        if d.new.is_empty() {
            continue;
        }
        let p = d.person;
        let locale = p.preferred_language.as_str();
        let mut lines: Vec<String> = d.new.iter().map(|r| notice_line(locale, r)).collect();
        if !d.older.is_empty() {
            lines.push(older_heading(locale).to_string());
            lines.extend(d.older.iter().map(|r| notice_line(locale, r)));
        }
        let vars = TemplateVars::new()
            .with("name", p.name.clone())
            .with("count", format_count(d.new.len(), locale))
            .with("app_url", format!("{}/attendance/open", base_url(config)))
            .with_list_lines(lines);
        let id = enqueue_in_tx_returning_id(&mut tx, config, "attendance_notice", locale, &p.email, Some(p.id), vars, None)
            .await?;
        link_claims(&mut tx, &d.keys, id).await?;
        if let Some(id) = id {
            mails.insert(p.id, id);
        }
        counts.notice_mails += 1;
    }
    // "Told" on the sheet is read from the first e-mail that lists the حلقة
    // (finding 1).
    let mut listed_in: BTreeMap<Uuid, Vec<String>> = BTreeMap::new();
    for (people, r) in reported {
        if let Some(id) = people.iter().filter(|p| hears_of(p, r)).find_map(|p| mails.get(&p.id)) {
            listed_in.entry(*id).or_default().push(format!("attendance_notice:{}", r.session_id));
        }
    }
    for (id, keys) in listed_in {
        link_claims(&mut tx, &keys, Some(id)).await?;
    }
    tx.commit().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(s: &str) -> DateTime<Utc> {
        DateTime::parse_from_rfc3339(s).unwrap().with_timezone(&Utc)
    }

    const MUSCAT: chrono_tz::Tz = chrono_tz::Asia::Muscat;

    #[test]
    fn next_year_notice_window() {
        let ends = NaiveDate::from_ymd_opt(2027, 4, 30).unwrap();
        let day = |d: i64| ends + Duration::days(d);
        assert!(!next_year_notice_due(day(-31), ends));
        assert!(next_year_notice_due(day(-30), ends));
        assert!(next_year_notice_due(day(-1), ends));
        assert!(next_year_notice_due(ends, ends));
        assert!(!next_year_notice_due(day(1), ends));
        // The zone's date decides: 20:30 UTC on the 31st day before is
        // already the 30th day before in Muscat.
        let late = utc("2027-03-30T20:30:00Z");
        assert_eq!(rules::local_date(MUSCAT, late), day(-30));
        assert!(next_year_notice_due(rules::local_date(MUSCAT, late), ends));
        assert!(!next_year_notice_due(late.date_naive(), ends));
    }

    #[test]
    fn title_stages_on_a_moving_clock() {
        // A حلقة on Sunday 2030-01-20 at 20:00 Muscat (16:00 UTC).
        let at = utc("2030-01-20T16:00:00Z");
        let mut hits = Vec::new();
        // Every day from the 10th to the 20th at 09:00 and 08:59 Muscat.
        for day in 10..=20 {
            let nine = utc(&format!("2030-01-{day:02}T05:00:00Z"));
            assert_eq!(title_stage(MUSCAT, at, nine - Duration::minutes(1)), None, "before 09:00 on the {day}");
            if let Some(s) = title_stage(MUSCAT, at, nine) {
                hits.push((day, s));
            }
        }
        assert_eq!(hits, vec![(13, 7), (16, 4), (18, 2), (19, 1), (20, 0)]);
        // Once it has started, no stage.
        assert_eq!(title_stage(MUSCAT, at, at), None);
    }

    #[test]
    fn a_saturday_title_day_before_a_sunday_halqa() {
        // Sunday 2030-01-13 18:00 Muscat; Saturday 09:00 is stage 1.
        let at = utc("2030-01-13T14:00:00Z");
        assert_eq!(title_stage(MUSCAT, at, utc("2030-01-12T05:00:00Z")), Some(1));
    }

    #[test]
    fn course_reminder_moments() {
        // Online: an hour before.
        let at = utc("2030-01-20T16:00:00Z");
        assert_eq!(course_reminder_at(false, MUSCAT, at), utc("2030-01-20T15:00:00Z"));
        // حضوري: 20:00 Muscat the evening before (16:00 UTC on the 19th).
        assert_eq!(course_reminder_at(true, MUSCAT, at), utc("2030-01-19T16:00:00Z"));
        // A حضوري حلقة at 00:30 on the 21st: the evening of the 20th.
        let early = utc("2030-01-20T20:30:00Z");
        assert_eq!(course_reminder_at(true, MUSCAT, early), utc("2030-01-20T16:00:00Z"));
    }

    #[test]
    fn notice_targets() {
        let s = Uuid::from_u128(5);
        assert_eq!(notice_target(false, Some(s)), NoticeTarget::Supervisor(s));
        assert_eq!(notice_target(false, None), NoticeTarget::Admins);
        assert_eq!(notice_target(true, Some(s)), NoticeTarget::Admins, "a مشرفة's own حلقة");
    }

    #[test]
    fn when_labels() {
        assert_eq!(when_label("ar", 0), "اليوم");
        assert_eq!(when_label("ar", 7), "بعد ٧ أيام");
        assert_eq!(when_label("en", 4), "in 4 days");
        assert_eq!(when_label("fr", 1), "demain");
    }
}
