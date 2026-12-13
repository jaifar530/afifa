// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::config::AppConfig;

use super::budget::{self, EmailClass, Held};
use super::provider::{EmailProvider, OutboundEmail};

#[derive(sqlx::FromRow)]
pub(crate) struct NotificationRow {
    id: Uuid,
    template_key: String,
    recipient_email: String,
    subject: String,
    body_html: String,
    body_text: String,
    retry_count: i32,
    max_retries: i32,
    attachment_filename: Option<String>,
    attachment_content: Option<Vec<u8>>,
    /// AF-024 (migration 071); NULL on rows queued before it.
    email_class: Option<String>,
    send_before: Option<DateTime<Utc>>,
    created_at: DateTime<Utc>,
}

impl NotificationRow {
    fn class(&self) -> EmailClass {
        self.email_class
            .as_deref()
            .and_then(EmailClass::parse)
            .unwrap_or_else(|| budget::class_for_template(&self.template_key))
    }
}

/// Columns read by the worker (claim and tests).
pub(crate) const ROW_COLUMNS: &str = "id, template_key, recipient_email, subject, body_html, body_text, \
     retry_count, max_retries, attachment_filename, attachment_content, email_class, send_before, created_at";

fn backoff_minutes(retry_count: i32) -> i64 {
    let minutes = 2_i64.pow(retry_count as u32);
    minutes.min(30)
}

async fn mark_sent(pool: &PgPool, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE notifications SET status = 'sent', sent_at = NOW() WHERE id = $1",
    )
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

async fn mark_failed(pool: &PgPool, id: Uuid, error: &str) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE notifications SET status = 'failed', last_error = $2 WHERE id = $1",
    )
    .bind(id)
    .bind(error)
    .execute(pool)
    .await?;
    Ok(())
}

async fn requeue(pool: &PgPool, id: Uuid, retry_count: i32, error: &str) -> Result<(), sqlx::Error> {
    let delay = backoff_minutes(retry_count);
    sqlx::query(
        "UPDATE notifications SET status = 'queued', retry_count = $2, last_error = $3, \
         scheduled_at = NOW() + ($4 || ' minutes')::interval WHERE id = $1",
    )
    .bind(id)
    .bind(retry_count)
    .bind(error)
    .bind(delay.to_string())
    .execute(pool)
    .await?;
    Ok(())
}

/// Claims up to 20 due rows, highest class first (security, change,
/// reminder, nudge), oldest first within a class.
async fn claim_batch(pool: &PgPool, now: DateTime<Utc>) -> Result<Vec<NotificationRow>, sqlx::Error> {
    let sql = format!(
        "UPDATE notifications SET status = 'sending' \
         WHERE id IN ( \
             SELECT id FROM notifications \
             WHERE status = 'queued' AND scheduled_at <= $1 \
             ORDER BY CASE email_class WHEN 'security' THEN 0 WHEN 'change' THEN 1 \
                      WHEN 'reminder' THEN 2 WHEN 'nudge' THEN 3 ELSE 1 END, created_at \
             FOR UPDATE SKIP LOCKED \
             LIMIT 20 \
         ) \
         RETURNING {ROW_COLUMNS}"
    );
    sqlx::query_as::<_, NotificationRow>(&sql).bind(now).fetch_all(pool).await
}

/// AF-024: a mail the daily budget holds back: dropped once its moment has
/// passed (reminders and nudges), otherwise queued again for later.
async fn hold(pool: &PgPool, row: &NotificationRow, class: EmailClass, now: DateTime<Utc>) -> Result<(), sqlx::Error> {
    match budget::held(class, row.send_before, row.created_at, now) {
        Held::Drop => {
            tracing::warn!(
                notification_id = %row.id,
                template_key = %row.template_key,
                class = class.as_str(),
                "e-mail dropped: held by the daily e-mail budget until its moment passed"
            );
            sqlx::query(
                "UPDATE notifications SET status = 'dropped', \
                 last_error = 'daily e-mail budget: held until its moment passed' WHERE id = $1",
            )
            .bind(row.id)
            .execute(pool)
            .await?;
        }
        Held::RetryAt(at) => {
            tracing::info!(
                notification_id = %row.id,
                template_key = %row.template_key,
                class = class.as_str(),
                retry_at = %at,
                "e-mail held by the daily e-mail budget"
            );
            sqlx::query("UPDATE notifications SET status = 'queued', scheduled_at = $2 WHERE id = $1")
                .bind(row.id)
                .bind(at)
                .execute(pool)
                .await?;
        }
    }
    Ok(())
}

/// Sends claimed rows in class order, each only if the day's budget lets its
/// class go (`budget` = `EMAIL_DAILY_BUDGET`, 0 = none).
pub(crate) async fn process_rows(
    pool: &PgPool,
    provider: &Arc<dyn EmailProvider>,
    mut rows: Vec<NotificationRow>,
    daily_budget: u32,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    rows.sort_by_key(|r| (r.class(), r.created_at));
    for row in rows {
        let class = row.class();
        match budget::admit(pool, class, daily_budget, now).await {
            Ok(Some(_)) => {}
            Ok(None) => {
                if let Err(e) = hold(pool, &row, class, now).await {
                    tracing::error!(notification_id = %row.id, error = %e, "failed to hold notification");
                }
                continue;
            }
            Err(e) => {
                // Put it back; the next poll tries again.
                tracing::error!(notification_id = %row.id, error = %e, "e-mail budget check failed");
                let _ = sqlx::query("UPDATE notifications SET status = 'queued' WHERE id = $1")
                    .bind(row.id)
                    .execute(pool)
                    .await;
                continue;
            }
        }

        let mut attachments = Vec::new();
        if let (Some(filename), Some(content)) =
            (row.attachment_filename.as_ref(), row.attachment_content.as_ref())
        {
            if !content.is_empty() {
                attachments.push(super::provider::EmailAttachment {
                    filename: filename.clone(),
                    content: content.clone(),
                    content_type: "image/png".to_string(),
                });
            }
        }
        let email = OutboundEmail {
            to: row.recipient_email.clone(),
            subject: row.subject.clone(),
            html: row.body_html.clone(),
            text: row.body_text.clone(),
            attachments,
        };

        match provider.send(&email).await {
            Ok(()) => {
                if let Err(e) = mark_sent(pool, row.id).await {
                    tracing::error!(notification_id = %row.id, error = %e, "failed to mark notification sent");
                }
            }
            Err(e) => {
                // Not taken by the provider: give the slot back.
                if let Err(db_err) = budget::refund(pool, now).await {
                    tracing::error!(error = %db_err, "failed to refund the e-mail budget");
                }
                let err_msg = e.to_string();
                let next_retry = row.retry_count + 1;
                if next_retry >= row.max_retries {
                    tracing::warn!(
                        notification_id = %row.id,
                        error = %err_msg,
                        "notification permanently failed"
                    );
                    if let Err(db_err) = mark_failed(pool, row.id, &err_msg).await {
                        tracing::error!(notification_id = %row.id, error = %db_err, "failed to mark notification failed");
                    }
                } else {
                    tracing::warn!(
                        notification_id = %row.id,
                        retry = next_retry,
                        error = %err_msg,
                        "notification send failed — requeueing"
                    );
                    if let Err(db_err) = requeue(pool, row.id, next_retry, &err_msg).await {
                        tracing::error!(notification_id = %row.id, error = %db_err, "failed to requeue notification");
                    }
                }
            }
        }
    }

    Ok(())
}

async fn process_batch(
    pool: &PgPool,
    provider: &Arc<dyn EmailProvider>,
    daily_budget: u32,
) -> Result<(), sqlx::Error> {
    let now = Utc::now();
    let rows = claim_batch(pool, now).await?;
    process_rows(pool, provider, rows, daily_budget, now).await
}

pub fn spawn_worker(pool: PgPool, provider: Arc<dyn EmailProvider>, config: AppConfig) {
    if !config.notifications_enabled {
        tracing::info!("notifications worker disabled (NOTIFICATIONS_ENABLED=false)");
        return;
    }

    let daily_budget = config.email_daily_budget;
    tracing::info!(daily_budget, "notifications worker started (poll interval 10s)");
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(10));
        loop {
            interval.tick().await;
            if let Err(e) = process_batch(&pool, &provider, daily_budget).await {
                tracing::error!(error = %e, "notification worker batch failed");
            }
        }
    });
}
