// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase D: the reminder jobs of the مقرر (build notes B5, B6, B8;
//! study D8, D32, D33, D37). Every job takes `now`; `run-jobs --now` moves it.
//!
//! - **Course student reminder (B8):** one per حلقة and student in a course
//!   series: online 1 hour before; حضوري at 20:00 (course zone) the evening
//!   before, with the place. Rooms outside a مقرر keep their two reminders
//!   (`scheduler.rs`).
//! - **Title reminders (R7, D8):** an untitled حلقة hits a stage 7, 4, 2, 1
//!   and 0 days before its date (course zone); at 09:00 each أميرة gets one
//!   e-mail listing the حلقات that hit a stage that day, and an in-app entry.
//!   Each (حلقة, stage) once; a missed day is not caught up.
//! - **Attendance due (D32):** at the scheduled end an in-app entry for the
//!   أميرة (the banners read the same open state).
//! - **Attendance reminder (D32, C4):** `attendance_reminder_after_minutes`
//!   after the end, if still open, one e-mail to the أميرة. Never a second.
//! - **Notice to the مشرفة (D33, C4):** from `attendance_notice_hour` on the
//!   day after the حلقة's date, if still open, the حلقة is reported once: one
//!   e-mail a day per مشرفة listing every newly reported حلقة of her أميرات
//!   with the older open ones beneath, and an in-app entry per حلقة. No
//!   مشرفة, or a مشرفة's own حلقة: the admins.
//!
//! E-mail stages claim their `reminder_claims` row first (B6) in the
//! transaction that queues, so a job that runs twice sends once; they run
//! only while e-mail is on (a stage is not burnt while it is off). In-app
//! entries are written either way (deduplicated by their own key).

use std::collections::BTreeMap;

use chrono::{DateTime, Duration, NaiveDate, Timelike, Utc};
use serde_json::json;
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::attendance::{self, rules};
use crate::config::AppConfig;
use crate::courses::schedule::local_instant;
use crate::in_app;
use crate::timezone::parse_tz;

use super::format::{format_count, format_session_time};
use super::job_over_cap;
use super::queue::{enqueue_in_tx_returning_id, enqueue_in_tx_until};
use super::templates::TemplateVars;

/// R7: days before the حلقة's date.
pub const TITLE_STAGES: [i64; 5] = [7, 4, 2, 1, 0];
/// D8: the title e-mail goes at 09:00 in the course zone.
pub const TITLE_HOUR: u32 = 9;
/// B8: the حضوري reminder goes at 20:00 the evening before (course zone).
pub const IN_PERSON_EVENING_MINUTE: i16 = 20 * 60;
/// B8: the online reminder goes 1 hour before.
pub const ONLINE_BEFORE_MINUTES: i64 = 60;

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
}

pub async fn run(pool: &PgPool, config: &AppConfig, now: DateTime<Utc>) -> Result<CourseJobCounts, sqlx::Error> {
    let mut c = CourseJobCounts::default();
    if config.notifications_enabled {
        c.course_reminders = course_student_reminders(pool, config, now).await?;
    }
    title_reminders(pool, config, now, &mut c).await?;
    attendance_due(pool, now, &mut c).await?;
    if config.notifications_enabled {
        c.attendance_reminders = attendance_teacher_reminders(pool, config, now).await?;
    }
    supervisor_notices(pool, config, now, &mut c).await?;
    Ok(c)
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
    if let Some(id) = notification_id {
        sqlx::query("UPDATE reminder_claims SET notification_id = $2 WHERE claim_key = $1")
            .bind(key)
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
    meet_url: Option<String>,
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

async fn course_student_reminders(pool: &PgPool, config: &AppConfig, now: DateTime<Utc>) -> Result<usize, sqlx::Error> {
    let rows: Vec<CourseReminderRow> = sqlx::query_as(
        "SELECT s.id AS session_id, s.title, s.sequence_no, s.scheduled_at, r.name AS room_name, \
         c.timezone AS course_tz, r.delivery_mode, \
         CASE WHEN COALESCE(s.venue, r.venue) = 'google_meet' THEN s.meet_url END AS meet_url, \
         (SELECT p.name_ar FROM places p WHERE p.id = COALESCE(s.place_id, r.place_id)) AS place_name, \
         u.id AS user_id, u.email, u.preferred_language, u.timezone AS user_timezone \
         FROM sessions s JOIN rooms r ON r.id = s.room_id JOIN courses c ON c.id = r.course_id \
         JOIN enrollments e ON e.room_id = r.id AND e.status = 'approved' \
         JOIN users u ON u.id = e.student_id \
         WHERE s.status = 'scheduled' AND r.series_state = 'confirmed' AND r.is_active \
         AND c.published_at IS NOT NULL AND c.archived_at IS NULL \
         AND u.email_verified_at IS NOT NULL \
         AND s.scheduled_at > $1 AND s.scheduled_at <= $1 + interval '36 hours' \
         AND NOT EXISTS (SELECT 1 FROM reminder_claims rc \
             WHERE rc.claim_key = 'course_reminder:' || s.id::text || ':' || u.id::text)",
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
    if job_over_cap("course_session_reminder", due.len()) {
        return Ok(0);
    }
    let mut sent = 0;
    for row in due {
        let mut tx = pool.begin().await?;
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
            .with("session_url", format!("{}/sessions/{}", base_url(config), row.session_id));
        if row.delivery_mode == crate::courses::DELIVERY_IN_PERSON {
            vars = vars.with("place_name", row.place_name.unwrap_or_default());
        } else if let Some(meet) = row.meet_url.filter(|u| !u.trim().is_empty()) {
            vars = vars.with("meet_url", meet);
        }
        enqueue_in_tx_until(
            &mut tx,
            config,
            "session_reminder",
            locale,
            &row.email,
            Some(row.user_id),
            vars,
            row.scheduled_at,
        )
        .await?;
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
         ORDER BY s.scheduled_at",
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
    if job_over_cap("title_reminder", by_teacher.len()) {
        return Ok(());
    }
    for (teacher_id, items) in by_teacher {
        let today = items[0].2;
        // In-app: one entry a day.
        let payload = json!({
            "date": today,
            "sessions": items.iter().map(|(r, days, _)| json!({
                "session_id": r.session_id, "room_id": r.room_id, "room_name": r.room_name,
                "sequence_no": r.sequence_no, "scheduled_at": r.scheduled_at, "days_left": days,
                "timezone": r.timezone,
            })).collect::<Vec<_>>(),
        });
        let mut conn = pool.acquire().await?;
        if in_app::notify(&mut conn, teacher_id, in_app::KIND_TITLE_REMINDER, payload, Some(&format!("title:{today}")), now).await? {
            counts.title_in_app += 1;
        }
        drop(conn);

        let first = &items[0].0;
        if !config.notifications_enabled || !first.verified {
            continue;
        }
        let mut tx = pool.begin().await?;
        let digest_key = format!("title_digest:{teacher_id}:{today}");
        if !claim(&mut tx, &digest_key, "title_digest", None, Some(teacher_id), Some(today), now).await? {
            tx.rollback().await?;
            continue;
        }
        let mut claimed = Vec::new();
        for (row, days, _) in &items {
            let key = format!("title:{}:{}", row.session_id, days);
            if claim(&mut tx, &key, "title", Some(row.session_id), Some(teacher_id), Some(today), now).await? {
                claimed.push((row, *days));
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
        link_claim(&mut tx, &digest_key, id).await?;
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

async fn open_rows(pool: &PgPool, now: DateTime<Utc>) -> Result<Vec<OpenRow>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT s.id AS session_id, s.room_id, r.name AS room_name, s.title, s.sequence_no, s.scheduled_at, \
         s.duration_minutes, c.timezone, c.attendance_reminder_after_minutes AS reminder_after, \
         c.attendance_notice_hour AS notice_hour, r.teacher_id, {full} AS teacher_name, tu.email AS teacher_email, \
         tu.preferred_language AS teacher_language, (tu.email_verified_at IS NOT NULL) AS teacher_verified, \
         (tu.role::text = 'supervisor') AS teacher_is_supervisor, \
         (SELECT ts.supervisor_id FROM teacher_supervision ts WHERE ts.teacher_id = r.teacher_id) AS supervisor_id \
         FROM sessions s JOIN rooms r ON r.id = s.room_id JOIN courses c ON c.id = r.course_id \
         JOIN users tu ON tu.id = r.teacher_id \
         WHERE {open} ORDER BY s.scheduled_at",
        full = crate::name_parts::sql_full_name("tu."),
        open = attendance::open_where("$1"),
    ))
    .bind(now)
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

async fn attendance_due(pool: &PgPool, now: DateTime<Utc>, counts: &mut CourseJobCounts) -> Result<(), sqlx::Error> {
    let rows = open_rows(pool, now).await?;
    if job_over_cap("attendance_due_in_app", rows.len()) {
        return Ok(());
    }
    let mut conn = pool.acquire().await?;
    for r in &rows {
        let key = format!("attendance_due:{}", r.session_id);
        if in_app::notify(&mut conn, r.teacher_id, in_app::KIND_ATTENDANCE_DUE, session_payload(r), Some(&key), now).await? {
            counts.attendance_due_in_app += 1;
        }
    }
    Ok(())
}

async fn attendance_teacher_reminders(pool: &PgPool, config: &AppConfig, now: DateTime<Utc>) -> Result<usize, sqlx::Error> {
    let rows: Vec<OpenRow> = open_rows(pool, now)
        .await?
        .into_iter()
        .filter(|r| r.teacher_verified && now >= rules::reminder_at(r.scheduled_at, r.duration_minutes, r.reminder_after))
        .collect();
    if job_over_cap("attendance_reminder", rows.len()) {
        return Ok(0);
    }
    let mut sent = 0;
    for r in rows {
        let mut tx = pool.begin().await?;
        let key = format!("attendance_teacher:{}", r.session_id);
        if !claim(&mut tx, &key, "attendance_teacher", Some(r.session_id), Some(r.teacher_id), None, now).await? {
            tx.rollback().await?;
            continue;
        }
        let locale = r.teacher_language.as_str();
        let vars = TemplateVars::new()
            .with("name", r.teacher_name.clone())
            .with("room_name", r.room_name.clone())
            .with("session_label", attendance::session_label(locale, r.title.as_deref(), r.sequence_no))
            .with("session_time", format_session_time(r.scheduled_at, locale, &r.timezone))
            .with("sheet_url", format!("{}/sessions/{}/attendance", base_url(config), r.session_id));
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
        NoticeTarget::Admins => {
            sqlx::query_as(
                "SELECT id, email, preferred_language, name, (email_verified_at IS NOT NULL) AS verified \
                 FROM users WHERE role = 'admin' ORDER BY created_at",
            )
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

async fn supervisor_notices(
    pool: &PgPool,
    config: &AppConfig,
    now: DateTime<Utc>,
    counts: &mut CourseJobCounts,
) -> Result<(), sqlx::Error> {
    let rows: Vec<OpenRow> = open_rows(pool, now)
        .await?
        .into_iter()
        .filter(|r| now >= rules::notice_at(parse_tz(&r.timezone), r.scheduled_at, r.notice_hour))
        .collect();
    if job_over_cap("attendance_notice", rows.len()) {
        return Ok(());
    }
    let mut by_target: BTreeMap<NoticeTarget, Vec<OpenRow>> = BTreeMap::new();
    for r in rows {
        by_target
            .entry(notice_target(r.teacher_is_supervisor, r.supervisor_id))
            .or_default()
            .push(r);
    }
    for (target, items) in by_target {
        let people = recipients(pool, target).await?;
        // In-app: one entry per حلقة and recipient, whatever e-mail does.
        let mut conn = pool.acquire().await?;
        for r in &items {
            let key = format!("attendance_notice:{}", r.session_id);
            for p in &people {
                if in_app::notify(&mut conn, p.id, in_app::KIND_ATTENDANCE_NOTICE, session_payload(r), Some(&key), now).await? {
                    counts.notice_in_app += 1;
                }
            }
        }
        drop(conn);
        if !config.notifications_enabled {
            continue;
        }
        let tz = parse_tz(&items[0].timezone);
        let today = now.with_timezone(&tz).date_naive();
        let mut tx = pool.begin().await?;
        let mut mailed = Vec::new();
        for p in people.iter().filter(|p| p.verified) {
            let key = format!("attendance_notice_digest:{}:{today}", p.id);
            if claim(&mut tx, &key, "attendance_notice_digest", None, Some(p.id), Some(today), now).await? {
                mailed.push((p, key));
            }
        }
        if mailed.is_empty() {
            tx.rollback().await?;
            continue;
        }
        let mut new = Vec::new();
        let mut older = Vec::new();
        for r in &items {
            let key = format!("attendance_notice:{}", r.session_id);
            if claim(&mut tx, &key, "attendance_notice", Some(r.session_id), None, None, now).await? {
                new.push(r);
            } else {
                older.push(r);
            }
        }
        if new.is_empty() {
            tx.rollback().await?;
            continue;
        }
        for (p, key) in &mailed {
            let locale = p.preferred_language.as_str();
            let mut lines: Vec<String> = new.iter().map(|r| notice_line(locale, r)).collect();
            if !older.is_empty() {
                lines.push(older_heading(locale).to_string());
                lines.extend(older.iter().map(|r| notice_line(locale, r)));
            }
            let vars = TemplateVars::new()
                .with("name", p.name.clone())
                .with("count", format_count(new.len(), locale))
                .with("app_url", format!("{}/attendance/open", base_url(config)))
                .with_list_lines(lines);
            let id = enqueue_in_tx_returning_id(&mut tx, config, "attendance_notice", locale, &p.email, Some(p.id), vars, None)
                .await?;
            link_claim(&mut tx, key, id).await?;
            counts.notice_mails += 1;
        }
        tx.commit().await?;
    }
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
