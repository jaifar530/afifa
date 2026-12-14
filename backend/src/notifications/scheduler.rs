// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use std::time::Duration;

use chrono::{DateTime, Timelike, Utc};
use chrono_tz::Tz;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::config::AppConfig;

use super::format::{format_count, format_session_time, format_session_time_dual, role_label};
use super::job_over_cap;
use super::queue::{enqueue_in_tx, enqueue_in_tx_until};
use super::templates::TemplateVars;
use crate::timezone::default_timezone;

fn parse_display_tz(tz: &str) -> Tz {
    tz.parse().unwrap_or(chrono_tz::Asia::Muscat)
}

#[derive(sqlx::FromRow)]
struct ReminderRow {
    session_id: Uuid,
    title: Option<String>,
    scheduled_at: DateTime<Utc>,
    room_name: String,
    room_timezone: String,
    user_id: Uuid,
    email: String,
    preferred_language: String,
    user_timezone: Option<String>,
    /// AF-009: set when the session is on Google Meet and the link exists.
    #[sqlx(default)]
    meet_url: Option<String>,
}

#[derive(sqlx::FromRow)]
struct ProfileNudgeRow {
    id: Uuid,
    name: String,
    email: String,
    preferred_language: String,
}

#[derive(sqlx::FromRow)]
struct SignupRow {
    name: String,
    email: String,
    role: String,
    created_at: DateTime<Utc>,
}

#[derive(sqlx::FromRow)]
struct AdminRow {
    id: Uuid,
    email: String,
    preferred_language: String,
}

const SIGNUP_LIST_CAP: usize = 50;

const REMINDER_STUDENTS_24H: &str = "\
SELECT s.id AS session_id, s.title, s.scheduled_at, \
       r.name AS room_name, r.timezone AS room_timezone, \
       CASE WHEN COALESCE(s.venue, r.venue) = 'google_meet' THEN s.meet_url END AS meet_url, \
       u.id AS user_id, u.email, u.preferred_language, u.timezone AS user_timezone \
FROM sessions s \
JOIN rooms r ON r.id = s.room_id \
JOIN enrollments e ON e.room_id = s.room_id AND e.status = 'approved' \
JOIN users u ON u.id = e.student_id \
WHERE s.status = 'scheduled' \
  AND r.course_id IS NULL \
  AND u.email_verified_at IS NOT NULL \
  AND s.scheduled_at > $1 + interval '1 hour' \
  AND s.scheduled_at <= $1 + interval '24 hours' \
  AND NOT EXISTS ( \
      SELECT 1 FROM session_reminder_log l \
      WHERE l.session_id = s.id AND l.recipient_user_id = u.id AND l.kind = '24h' \
  )";

const REMINDER_TEACHER_24H: &str = "\
SELECT s.id AS session_id, s.title, s.scheduled_at, \
       r.name AS room_name, r.timezone AS room_timezone, \
       CASE WHEN COALESCE(s.venue, r.venue) = 'google_meet' THEN s.meet_url END AS meet_url, \
       u.id AS user_id, u.email, u.preferred_language, u.timezone AS user_timezone \
FROM sessions s \
JOIN rooms r ON r.id = s.room_id \
JOIN users u ON u.id = r.teacher_id \
WHERE s.status = 'scheduled' \
  AND u.email_verified_at IS NOT NULL \
  AND s.scheduled_at > $1 + interval '1 hour' \
  AND s.scheduled_at <= $1 + interval '24 hours' \
  AND NOT EXISTS ( \
      SELECT 1 FROM session_reminder_log l \
      WHERE l.session_id = s.id AND l.recipient_user_id = u.id AND l.kind = '24h' \
  )";

const REMINDER_STUDENTS_1H: &str = "\
SELECT s.id AS session_id, s.title, s.scheduled_at, \
       r.name AS room_name, r.timezone AS room_timezone, \
       CASE WHEN COALESCE(s.venue, r.venue) = 'google_meet' THEN s.meet_url END AS meet_url, \
       u.id AS user_id, u.email, u.preferred_language, u.timezone AS user_timezone \
FROM sessions s \
JOIN rooms r ON r.id = s.room_id \
JOIN enrollments e ON e.room_id = s.room_id AND e.status = 'approved' \
JOIN users u ON u.id = e.student_id \
WHERE s.status = 'scheduled' \
  AND r.course_id IS NULL \
  AND u.email_verified_at IS NOT NULL \
  AND s.scheduled_at > $1 \
  AND s.scheduled_at <= $1 + interval '1 hour' \
  AND NOT EXISTS ( \
      SELECT 1 FROM session_reminder_log l \
      WHERE l.session_id = s.id AND l.recipient_user_id = u.id AND l.kind = '1h' \
  )";

const REMINDER_TEACHER_1H: &str = "\
SELECT s.id AS session_id, s.title, s.scheduled_at, \
       r.name AS room_name, r.timezone AS room_timezone, \
       CASE WHEN COALESCE(s.venue, r.venue) = 'google_meet' THEN s.meet_url END AS meet_url, \
       u.id AS user_id, u.email, u.preferred_language, u.timezone AS user_timezone \
FROM sessions s \
JOIN rooms r ON r.id = s.room_id \
JOIN users u ON u.id = r.teacher_id \
WHERE s.status = 'scheduled' \
  AND u.email_verified_at IS NOT NULL \
  AND s.scheduled_at > $1 \
  AND s.scheduled_at <= $1 + interval '1 hour' \
  AND NOT EXISTS ( \
      SELECT 1 FROM session_reminder_log l \
      WHERE l.session_id = s.id AND l.recipient_user_id = u.id AND l.kind = '1h' \
  )";

/// Teacher nudge ~2h before a scheduled session that has at least one enrolled student.
const REMINDER_TEACHER_NUDGE_2H: &str = "\
SELECT s.id AS session_id, s.room_id, s.scheduled_at, \
       r.name AS room_name, r.timezone AS room_timezone, \
       CASE WHEN COALESCE(s.venue, r.venue) = 'google_meet' THEN s.meet_url END AS meet_url, \
       u.id AS user_id, u.email, u.preferred_language, u.timezone AS user_timezone \
FROM sessions s \
JOIN rooms r ON r.id = s.room_id \
JOIN users u ON u.id = r.teacher_id \
WHERE s.status = 'scheduled' \
  AND u.email_verified_at IS NOT NULL \
  AND s.scheduled_at > $1 \
  AND s.scheduled_at <= $1 + interval '2 hours' \
  AND EXISTS ( \
      SELECT 1 FROM enrollments e \
      WHERE e.room_id = s.room_id AND e.status = 'approved' \
  ) \
  AND NOT EXISTS ( \
      SELECT 1 FROM session_reminder_log l \
      WHERE l.session_id = s.id AND l.recipient_user_id = u.id AND l.kind = 'teacher_nudge_2h' \
  )";

#[derive(sqlx::FromRow)]
struct TeacherNudgeRow {
    session_id: Uuid,
    room_id: Uuid,
    scheduled_at: DateTime<Utc>,
    room_name: String,
    room_timezone: String,
    user_id: Uuid,
    email: String,
    preferred_language: String,
    user_timezone: Option<String>,
    #[sqlx(default)]
    meet_url: Option<String>,
}

pub fn spawn_scheduler(pool: PgPool, config: AppConfig) {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(600));
        loop {
            interval.tick().await;
            if let Err(e) = run_jobs(&pool, &config, Utc::now()).await {
                tracing::error!(error = %e, "notification scheduler tick failed");
            }
        }
    });
    tracing::info!("notification scheduler started (10 minute interval)");
}

/// What one run of the jobs did (`run-jobs` prints it).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct JobReport {
    pub session_reminders: usize,
    pub teacher_nudges: usize,
    pub course: super::course_jobs::CourseJobCounts,
}

/// AF-024 (B5): every scheduler job once, with the clock `now`. The e-mail
/// jobs run while e-mail is on; the course jobs also write the in-app list
/// when it is off. Each stage claims its row before it queues (B6), so a run
/// that overlaps another (the tick and `run-jobs`) sends once.
pub async fn run_jobs(pool: &PgPool, config: &AppConfig, now: DateTime<Utc>) -> Result<JobReport, sqlx::Error> {
    let mut report = JobReport::default();
    if config.notifications_enabled {
        run_email_jobs(pool, config, now, &mut report).await?;
    }
    report.course = super::course_jobs::run(pool, config, now).await?;
    Ok(report)
}

async fn run_email_jobs(
    pool: &PgPool,
    config: &AppConfig,
    now: DateTime<Utc>,
    report: &mut JobReport,
) -> Result<(), sqlx::Error> {
    for (job, sql, kind) in [
        ("session_reminder_24h_students", REMINDER_STUDENTS_24H, "24h"),
        ("session_reminder_24h_teachers", REMINDER_TEACHER_24H, "24h"),
        ("session_reminder_1h_students", REMINDER_STUDENTS_1H, "1h"),
        ("session_reminder_1h_teachers", REMINDER_TEACHER_1H, "1h"),
    ] {
        let rows = sqlx::query_as::<_, ReminderRow>(sql).bind(now).fetch_all(pool).await?;
        if job_over_cap(job, rows.len()) {
            continue;
        }
        for row in rows {
            if send_reminder(pool, config, row, kind).await? {
                report.session_reminders += 1;
            }
        }
    }

    let nudges = sqlx::query_as::<_, TeacherNudgeRow>(REMINDER_TEACHER_NUDGE_2H)
        .bind(now)
        .fetch_all(pool)
        .await?;
    if !job_over_cap("teacher_session_nudge", nudges.len()) {
        for row in nudges {
            if send_teacher_nudge(pool, config, row).await? {
                report.teacher_nudges += 1;
            }
        }
    }

    // Only verified addresses get reminders and nudges (as in production).
    let profile_nudges = sqlx::query_as::<_, ProfileNudgeRow>(
        "SELECT id, name, email, preferred_language \
         FROM users \
         WHERE profile_completion_pending = true \
           AND created_at < $1 - interval '24 hours' \
           AND profile_nudge_sent_at IS NULL \
           AND email_verified_at IS NOT NULL",
    )
    .bind(now)
    .fetch_all(pool)
    .await?;
    if !job_over_cap("profile_completion_reminder", profile_nudges.len()) {
        for row in profile_nudges {
            send_profile_nudge(pool, config, row, now).await?;
        }
    }

    run_signup_digest_sweep(pool, config, now).await?;

    Ok(())
}

async fn send_reminder(
    pool: &PgPool,
    config: &AppConfig,
    row: ReminderRow,
    kind: &str,
) -> Result<bool, sqlx::Error> {
    let mut tx: Transaction<'_, Postgres> = pool.begin().await?;

    // AF-024 (B6): the log row is claimed first; a second run sends nothing.
    let claimed: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO session_reminder_log (session_id, recipient_user_id, kind) \
         VALUES ($1, $2, $3) ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(row.session_id)
    .bind(row.user_id)
    .bind(kind)
    .fetch_optional(&mut *tx)
    .await?;
    if claimed.is_none() {
        tx.rollback().await?;
        return Ok(false);
    }

    let base = config.app_base_url.trim_end_matches('/');
    let session_title = row.title.unwrap_or_else(|| "Session".to_string());
    let room_tz = if row.room_timezone.trim().is_empty() {
        default_timezone()
    } else {
        row.room_timezone.as_str()
    };
    let session_time = format_session_time_dual(
        row.scheduled_at,
        &row.preferred_language,
        room_tz,
        row.user_timezone.as_deref(),
    );
    let session_url = format!("{base}/sessions/{}", row.session_id);

    let mut vars = TemplateVars::new()
        .with("session_title", session_title)
        .with("room_name", row.room_name)
        .with("session_time", session_time)
        .with("session_url", session_url);
    if let Some(meet) = row.meet_url.filter(|u| !u.trim().is_empty()) {
        vars = vars.with("meet_url", meet);
    }

    // AF-024: a reminder held back by the daily budget is useless once the
    // session has started.
    enqueue_in_tx_until(
        &mut tx,
        config,
        "session_reminder",
        &row.preferred_language,
        &row.email,
        Some(row.user_id),
        vars,
        row.scheduled_at,
    )
    .await?;

    tx.commit().await?;
    Ok(true)
}

async fn send_teacher_nudge(
    pool: &PgPool,
    config: &AppConfig,
    row: TeacherNudgeRow,
) -> Result<bool, sqlx::Error> {
    let mut tx: Transaction<'_, Postgres> = pool.begin().await?;

    let claimed: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO session_reminder_log (session_id, recipient_user_id, kind) \
         VALUES ($1, $2, 'teacher_nudge_2h') ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(row.session_id)
    .bind(row.user_id)
    .fetch_optional(&mut *tx)
    .await?;
    if claimed.is_none() {
        tx.rollback().await?;
        return Ok(false);
    }

    let base = config.app_base_url.trim_end_matches('/');
    let room_tz = if row.room_timezone.trim().is_empty() {
        default_timezone()
    } else {
        row.room_timezone.as_str()
    };
    let session_time = format_session_time_dual(
        row.scheduled_at,
        &row.preferred_language,
        room_tz,
        row.user_timezone.as_deref(),
    );
    let room_url = format!("{base}/rooms/{}", row.room_id);

    let mut vars = TemplateVars::new()
        .with("room_name", row.room_name)
        .with("session_time", session_time)
        .with("room_url", room_url);
    if let Some(meet) = row.meet_url.filter(|u| !u.trim().is_empty()) {
        vars = vars.with("meet_url", meet);
    }

    enqueue_in_tx_until(
        &mut tx,
        config,
        "teacher_session_nudge",
        &row.preferred_language,
        &row.email,
        Some(row.user_id),
        vars,
        row.scheduled_at,
    )
    .await?;

    tx.commit().await?;
    Ok(true)
}

async fn send_profile_nudge(
    pool: &PgPool,
    config: &AppConfig,
    row: ProfileNudgeRow,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let mut tx: Transaction<'_, Postgres> = pool.begin().await?;

    let claimed: Option<Uuid> = sqlx::query_scalar(
        "UPDATE users SET profile_nudge_sent_at = $2 WHERE id = $1 AND profile_nudge_sent_at IS NULL RETURNING id",
    )
    .bind(row.id)
    .bind(now)
    .fetch_optional(&mut *tx)
    .await?;
    if claimed.is_none() {
        tx.rollback().await?;
        return Ok(());
    }

    let base = config.app_base_url.trim_end_matches('/');
    let vars = TemplateVars::new()
        .with("name", row.name)
        .with("app_url", format!("{base}/profile/complete"));

    enqueue_in_tx(
        &mut tx,
        config,
        "profile_completion_reminder",
        &row.preferred_language,
        &row.email,
        Some(row.id),
        vars,
    )
    .await?;

    tx.commit().await?;
    Ok(())
}

async fn run_signup_digest_sweep(pool: &PgPool, config: &AppConfig, now: DateTime<Utc>) -> Result<(), sqlx::Error> {
    let tz = parse_display_tz(&config.app_display_tz);
    let local_now = now.with_timezone(&tz);
    let local_date = local_now.date_naive();

    if local_now.hour() < config.digest_send_hour {
        return Ok(());
    }

    let already_sent: bool = sqlx::query_scalar(
        "SELECT EXISTS( \
            SELECT 1 FROM digest_log \
            WHERE digest_key = 'new_signups' AND sent_for_date = $1 \
         )",
    )
    .bind(local_date)
    .fetch_one(pool)
    .await?;

    if already_sent {
        return Ok(());
    }

    let signups: Vec<SignupRow> = sqlx::query_as(
        "SELECT name, email, role::text AS role, created_at \
         FROM users \
         WHERE created_at >= $1 - interval '24 hours' \
         ORDER BY created_at DESC",
    )
    .bind(now)
    .fetch_all(pool)
    .await?;

    // AF-031 (P11): super admins and platform staff.
    let admins: Vec<AdminRow> = sqlx::query_as(&format!(
        "SELECT id, email, preferred_language \
         FROM users \
         WHERE role IN {}",
        crate::authz::ADMIN_ROLES_SQL
    ))
    .fetch_all(pool)
    .await?;

    if job_over_cap("new_signup_digest", admins.len()) {
        return Ok(());
    }

    let mut tx: Transaction<'_, Postgres> = pool.begin().await?;

    // AF-024 (B6): the day is claimed first; a second run sends nothing.
    let claimed: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO digest_log (digest_key, sent_for_date) VALUES ('new_signups', $1) \
         ON CONFLICT DO NOTHING RETURNING id",
    )
    .bind(local_date)
    .fetch_optional(&mut *tx)
    .await?;
    if claimed.is_none() {
        tx.rollback().await?;
        return Ok(());
    }

    if !signups.is_empty() {
        let base = config.app_base_url.trim_end_matches('/');
        let total = signups.len();
        for admin in &admins {
            let locale = admin.preferred_language.as_str();
            let list_lines = build_signup_list_lines(&signups, locale, &config.app_display_tz);
            let vars = TemplateVars::new()
                .with("count", format_count(total, locale))
                .with("app_url", format!("{base}/users"))
                .with_list_lines(list_lines);
            enqueue_in_tx(
                &mut tx,
                config,
                "new_signup_digest",
                locale,
                &admin.email,
                Some(admin.id),
                vars,
            )
            .await?;
        }
    }

    tx.commit().await?;
    Ok(())
}

fn build_signup_list_lines(
    signups: &[SignupRow],
    locale: &str,
    display_tz: &str,
) -> Vec<String> {
    let mut lines: Vec<String> = signups
        .iter()
        .take(SIGNUP_LIST_CAP)
        .map(|s| {
            let role = role_label(&s.role, locale);
            let signed_at = format_session_time(s.created_at, locale, display_tz);
            format!("{} — {} — {} — {}", s.name, s.email, role, signed_at)
        })
        .collect();

    if signups.len() > SIGNUP_LIST_CAP {
        let extra = signups.len() - SIGNUP_LIST_CAP;
        let overflow = match locale {
            "ar" => format!("+ {} أكثر", format_count(extra, locale)),
            "fr" => format!("+ {extra} de plus"),
            _ => format!("+ {extra} more"),
        };
        lines.push(overflow);
    }

    lines
}

// If a session is rescheduled out of the reminder window and later back in, the existing
// session_reminder_log row prevents a duplicate reminder — session_rescheduled email covers that.
