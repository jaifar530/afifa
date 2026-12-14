// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use std::time::Duration;

use chrono::{DateTime, Timelike, Utc};
use chrono_tz::Tz;
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

use crate::config::AppConfig;

use super::format::{format_count, format_session_time, role_label};
use super::job_over_cap;
use super::queue::enqueue_in_tx;
use super::templates::TemplateVars;

fn parse_display_tz(tz: &str) -> Tz {
    tz.parse().unwrap_or(chrono_tz::Asia::Muscat)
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

pub fn spawn_scheduler(pool: PgPool, config: AppConfig) {
    let (b_pool, b_config) = (pool.clone(), config.clone());
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(600));
        loop {
            interval.tick().await;
            if let Err(e) = run_jobs(&pool, &config, Utc::now()).await {
                tracing::error!(error = %e, "notification scheduler tick failed");
            }
        }
    });
    // AF-036 (13.4): stage B ("15 minutes before") has its own loop, so it
    // leaves 15 to 13 minutes before the start, not up to 10 minutes late.
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60));
        loop {
            interval.tick().await;
            if let Err(e) = super::reminders::run_stage_b(&b_pool, &b_config, Utc::now()).await {
                tracing::error!(error = %e, "reminder stage B tick failed");
            }
        }
    });
    tracing::info!("notification scheduler started (10 minute interval; reminder stage B every minute)");
}

/// What one run of the jobs did (`run-jobs` prints it).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct JobReport {
    /// AF-036: the reminder stages, the forecast and the month's notice.
    pub reminders: super::reminders::ReminderCounts,
    pub course: super::course_jobs::CourseJobCounts,
}

/// AF-024 (B5): every scheduler job once, with the clock `now`. The e-mail
/// jobs run while e-mail is on; the course jobs also write the in-app list
/// when it is off. Each stage claims its row before it queues (B6), so a run
/// that overlaps another (the tick and `run-jobs`) sends once.
pub async fn run_jobs(pool: &PgPool, config: &AppConfig, now: DateTime<Utc>) -> Result<JobReport, sqlx::Error> {
    let mut report = JobReport::default();
    if config.notifications_enabled {
        run_email_jobs(pool, config, now).await?;
    }
    // AF-036: the reminders write the in-app list also while e-mail is off.
    report.reminders = super::reminders::run_all(pool, config, now).await?;
    report.course = super::course_jobs::run(pool, config, now).await?;
    Ok(report)
}

async fn run_email_jobs(pool: &PgPool, config: &AppConfig, now: DateTime<Utc>) -> Result<(), sqlx::Error> {
    // AF-036: the `24h`/`1h` session reminders and the أميرة's 2-hour nudge
    // are replaced by the two stages of `reminders.rs`.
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

