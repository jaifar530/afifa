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
    /// When the budget first held it back (NULL: never).
    held_at: Option<DateTime<Utc>>,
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
     retry_count, max_retries, attachment_filename, attachment_content, email_class, send_before, held_at, created_at";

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

async fn drop_row(pool: &PgPool, row: &NotificationRow, class: EmailClass) -> Result<(), sqlx::Error> {
    tracing::warn!(
        notification_id = %row.id,
        template_key = %row.template_key,
        class = class.as_str(),
        "e-mail dropped: held by the daily e-mail budget until its moment passed"
    );
    let mut tx = pool.begin().await?;
    sqlx::query(
        "UPDATE notifications SET status = 'dropped', \
         last_error = 'daily e-mail budget: held until its moment passed' WHERE id = $1",
    )
    .bind(row.id)
    .execute(&mut *tx)
    .await?;
    // Fix pass 1 (finding 1): the stage this mail was for is released, so a
    // later run of the job can claim it again (and the sheet does not say it
    // was sent).
    sqlx::query("DELETE FROM reminder_claims WHERE notification_id = $1")
        .bind(row.id)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

/// AF-024: a mail the daily budget holds back: dropped once its moment has
/// passed (reminders and nudges), otherwise queued again for later.
async fn hold(pool: &PgPool, row: &NotificationRow, class: EmailClass, now: DateTime<Utc>) -> Result<(), sqlx::Error> {
    match budget::held(class, row.send_before, row.created_at, now) {
        Held::Drop => drop_row(pool, row, class).await?,
        Held::RetryAt(at) => {
            tracing::info!(
                notification_id = %row.id,
                template_key = %row.template_key,
                class = class.as_str(),
                retry_at = %at,
                "e-mail held by the daily e-mail budget"
            );
            sqlx::query(
                "UPDATE notifications SET status = 'queued', scheduled_at = $2, \
                 held_at = COALESCE(held_at, $3) WHERE id = $1",
            )
            .bind(row.id)
            .bind(at)
            .bind(now)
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
        // A reminder or nudge the budget held back is useless once its
        // moment has passed, even if a new day's budget would let it go.
        if row.held_at.is_some()
            && matches!(class, EmailClass::Reminder | EmailClass::Nudge)
            && now >= budget::moment(row.send_before, row.created_at)
        {
            if let Err(e) = drop_row(pool, &row, class).await {
                tracing::error!(notification_id = %row.id, error = %e, "failed to drop notification");
            }
            continue;
        }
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

#[cfg(test)]
mod tests {
    //! AF-024: the daily budget in the worker. Needs a throwaway database in
    //! `TEST_DATABASE_URL` (migrated here); skips without one. Each test uses
    //! its own far-future Asia/Muscat day, so the counter rows never meet.
    use super::*;
    use chrono::TimeZone;
    use std::sync::Mutex;

    struct Recorder(Mutex<Vec<String>>);

    #[async_trait::async_trait]
    impl EmailProvider for Recorder {
        async fn send(&self, email: &OutboundEmail) -> Result<(), super::super::provider::EmailError> {
            self.0.lock().unwrap().push(email.to.clone());
            Ok(())
        }
    }

    async fn pool() -> Option<PgPool> {
        let url = std::env::var("TEST_DATABASE_URL").ok()?;
        let pool = PgPool::connect(&url).await.expect("db connect");
        sqlx::migrate!("./migrations").run(&pool).await.expect("migrate");
        Some(pool)
    }

    async fn insert(
        pool: &PgPool,
        key: &str,
        class: &str,
        send_before: Option<DateTime<Utc>>,
        created_at: DateTime<Utc>,
    ) -> (Uuid, String) {
        let id = Uuid::new_v4();
        let to = format!("af024-budget-{}@example.test", id.simple());
        sqlx::query(
            "INSERT INTO notifications (id, template_key, locale, recipient_email, subject, body_html, body_text, \
             email_class, send_before, created_at, scheduled_at) \
             VALUES ($1, $2, 'ar', $3, 's', '<p>b</p>', 'b', $4, $5, $6, $6)",
        )
        .bind(id)
        .bind(key)
        .bind(&to)
        .bind(class)
        .bind(send_before)
        .bind(created_at)
        .execute(pool)
        .await
        .unwrap();
        (id, to)
    }

    /// Claims exactly these rows (other tests' rows stay untouched).
    async fn claim(pool: &PgPool, ids: &[Uuid]) -> Vec<NotificationRow> {
        let sql = format!(
            "UPDATE notifications SET status = 'sending' WHERE id = ANY($1) AND status = 'queued' RETURNING {ROW_COLUMNS}"
        );
        sqlx::query_as::<_, NotificationRow>(&sql).bind(ids).fetch_all(pool).await.unwrap()
    }

    async fn set_count(pool: &PgPool, now: DateTime<Utc>, sent: i32) {
        sqlx::query(
            "INSERT INTO email_daily_counts (day, sent) VALUES ($1, $2) \
             ON CONFLICT (day) DO UPDATE SET sent = EXCLUDED.sent, warned_at = NULL",
        )
        .bind(crate::timezone::muscat_day(now))
        .bind(sent)
        .execute(pool)
        .await
        .unwrap();
    }

    async fn state(pool: &PgPool, id: Uuid) -> (String, DateTime<Utc>) {
        sqlx::query_as("SELECT status, scheduled_at FROM notifications WHERE id = $1")
            .bind(id)
            .fetch_one(pool)
            .await
            .unwrap()
    }

    #[tokio::test]
    async fn held_reminder_is_not_sent_and_security_still_is() {
        let Some(pool) = pool().await else {
            eprintln!("TEST_DATABASE_URL not set: skipping");
            return;
        };
        // 2099-03-01 12:00 Muscat.
        let now = Utc.with_ymd_and_hms(2099, 3, 1, 8, 0, 0).unwrap();
        let session = now + chrono::Duration::hours(2);
        set_count(&pool, now, 80).await;
        let (reminder, reminder_to) = insert(&pool, "session_reminder", "reminder", Some(session), now).await;
        let (otp, otp_to) = insert(&pool, "university_email_code", "security", None, now).await;
        let recorder = Arc::new(Recorder(Mutex::new(Vec::new())));
        let provider: Arc<dyn EmailProvider> = recorder.clone();

        let rows = claim(&pool, &[reminder, otp]).await;
        process_rows(&pool, &provider, rows, 100, now).await.unwrap();

        let sent = recorder.0.lock().unwrap().clone();
        assert_eq!(sent, vec![otp_to.clone()], "only the security mail goes out at 80% (reminders stop at 70%)");
        assert!(!sent.contains(&reminder_to));
        assert_eq!(state(&pool, otp).await.0, "sent");
        // The reminder waits until the session start…
        assert_eq!(state(&pool, reminder).await, ("queued".to_string(), session));
        assert_eq!(super::budget::sent_on_day(&pool, now).await.unwrap(), 81, "security still counts");

        // …and is dropped then, never sent.
        let rows = claim(&pool, &[reminder]).await;
        process_rows(&pool, &provider, rows, 100, session).await.unwrap();
        assert_eq!(state(&pool, reminder).await.0, "dropped");
        assert_eq!(recorder.0.lock().unwrap().len(), 1);
        // The 80% warning was recorded once for the day.
        let warned: Option<DateTime<Utc>> = sqlx::query_scalar("SELECT warned_at FROM email_daily_counts WHERE day = $1")
            .bind(crate::timezone::muscat_day(now))
            .fetch_one(&pool)
            .await
            .unwrap();
        assert!(warned.is_some());
    }

    #[tokio::test]
    async fn nudges_stop_at_50_change_mail_at_85_and_waits_for_the_next_day() {
        let Some(pool) = pool().await else {
            eprintln!("TEST_DATABASE_URL not set: skipping");
            return;
        };
        // 2099-04-01 12:00 Muscat; the next Muscat midnight is 20:00 UTC.
        let now = Utc.with_ymd_and_hms(2099, 4, 1, 8, 0, 0).unwrap();
        let midnight = Utc.with_ymd_and_hms(2099, 4, 1, 20, 0, 0).unwrap();
        set_count(&pool, now, 50).await;
        set_count(&pool, midnight, 0).await;
        let (nudge, _) = insert(&pool, "share_nudge", "nudge", None, now).await;
        let (change, change_to) = insert(&pool, "session_cancelled", "change", None, now).await;
        let recorder = Arc::new(Recorder(Mutex::new(Vec::new())));
        let provider: Arc<dyn EmailProvider> = recorder.clone();

        let rows = claim(&pool, &[nudge, change]).await;
        process_rows(&pool, &provider, rows, 100, now).await.unwrap();
        assert_eq!(recorder.0.lock().unwrap().clone(), vec![change_to]);
        // A nudge with no moment waits for the end of its day, then drops.
        assert_eq!(state(&pool, nudge).await, ("queued".to_string(), midnight));
        let rows = claim(&pool, &[nudge]).await;
        process_rows(&pool, &provider, rows, 100, midnight).await.unwrap();
        assert_eq!(state(&pool, nudge).await.0, "dropped");

        // At 85% a change mail is held until the next day, not dropped.
        set_count(&pool, now, 85).await;
        let (late_change, _) = insert(&pool, "session_rescheduled", "change", None, now).await;
        let rows = claim(&pool, &[late_change]).await;
        process_rows(&pool, &provider, rows, 100, now).await.unwrap();
        assert_eq!(state(&pool, late_change).await, ("queued".to_string(), midnight));
        // Next day: a fresh count, and it goes.
        let rows = claim(&pool, &[late_change]).await;
        process_rows(&pool, &provider, rows, 100, midnight).await.unwrap();
        assert_eq!(state(&pool, late_change).await.0, "sent");

        // Budget 0: nothing is held.
        set_count(&pool, now, 10_000).await;
        let (free_nudge, _) = insert(&pool, "share_nudge", "nudge", None, now).await;
        let rows = claim(&pool, &[free_nudge]).await;
        process_rows(&pool, &provider, rows, 0, now).await.unwrap();
        assert_eq!(state(&pool, free_nudge).await.0, "sent");
    }

    /// Fix pass 1 (finding 1): a claimed mail the budget drops gives its
    /// stage back (the claim is deleted), so the next run claims it again.
    #[tokio::test]
    async fn f01_dropped_mail_releases_its_claim() {
        let Some(pool) = pool().await else {
            eprintln!("TEST_DATABASE_URL not set: skipping");
            return;
        };
        // 2099-06-01 12:00 Muscat; the next Muscat midnight is 20:00 UTC.
        let now = Utc.with_ymd_and_hms(2099, 6, 1, 8, 0, 0).unwrap();
        let midnight = Utc.with_ymd_and_hms(2099, 6, 1, 20, 0, 0).unwrap();
        set_count(&pool, now, 60).await;
        let (nudge, _) = insert(&pool, "title_reminder", "nudge", None, now).await;
        let key = format!("title:{}:7", Uuid::new_v4());
        sqlx::query("INSERT INTO reminder_claims (claim_key, kind, notification_id) VALUES ($1, 'title', $2)")
            .bind(&key)
            .bind(nudge)
            .execute(&pool)
            .await
            .unwrap();
        let recorder = Arc::new(Recorder(Mutex::new(Vec::new())));
        let provider: Arc<dyn EmailProvider> = recorder.clone();
        let rows = claim(&pool, &[nudge]).await;
        process_rows(&pool, &provider, rows, 100, now).await.unwrap();
        assert_eq!(state(&pool, nudge).await.0, "queued", "held at 60%");
        let rows = claim(&pool, &[nudge]).await;
        process_rows(&pool, &provider, rows, 100, midnight).await.unwrap();
        assert_eq!(state(&pool, nudge).await.0, "dropped");
        let left: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM reminder_claims WHERE claim_key = $1")
            .bind(&key)
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(left, 0, "the claim is released");
    }

    /// Fix pass 1 (finding 1): the attendance reminder (and the notice) are
    /// change mail: over 60% of the day they still go; over 85% they wait
    /// for the next day and are never dropped.
    #[tokio::test]
    async fn f01_attendance_mails_wait_and_are_never_dropped() {
        let Some(pool) = pool().await else {
            eprintln!("TEST_DATABASE_URL not set: skipping");
            return;
        };
        let now = Utc.with_ymd_and_hms(2099, 7, 1, 8, 0, 0).unwrap();
        let midnight = Utc.with_ymd_and_hms(2099, 7, 1, 20, 0, 0).unwrap();
        set_count(&pool, midnight, 0).await;
        let recorder = Arc::new(Recorder(Mutex::new(Vec::new())));
        let provider: Arc<dyn EmailProvider> = recorder.clone();
        for key in ["attendance_reminder", "attendance_notice"] {
            let class = budget::class_for_template(key).as_str();
            assert_eq!(class, "change", "{key}");
            set_count(&pool, now, 61).await;
            let (id, _) = insert(&pool, key, class, None, now).await;
            let rows = claim(&pool, &[id]).await;
            process_rows(&pool, &provider, rows, 100, now).await.unwrap();
            assert_eq!(state(&pool, id).await.0, "sent", "{key} at 61%");

            set_count(&pool, now, 90).await;
            let (late, _) = insert(&pool, key, class, None, now).await;
            let rows = claim(&pool, &[late]).await;
            process_rows(&pool, &provider, rows, 100, now).await.unwrap();
            assert_eq!(state(&pool, late).await, ("queued".to_string(), midnight), "{key} waits at 90%");
            let rows = claim(&pool, &[late]).await;
            process_rows(&pool, &provider, rows, 100, midnight).await.unwrap();
            assert_eq!(state(&pool, late).await.0, "sent", "{key} goes the next day");
        }
    }

    #[tokio::test]
    async fn rows_queued_before_071_are_classified_by_template() {
        let Some(pool) = pool().await else {
            eprintln!("TEST_DATABASE_URL not set: skipping");
            return;
        };
        let now = Utc.with_ymd_and_hms(2099, 5, 1, 8, 0, 0).unwrap();
        set_count(&pool, now, 99).await;
        let (old_reset, to) = insert(&pool, "password_reset", "security", None, now).await;
        sqlx::query("UPDATE notifications SET email_class = NULL WHERE id = $1")
            .bind(old_reset)
            .execute(&pool)
            .await
            .unwrap();
        let recorder = Arc::new(Recorder(Mutex::new(Vec::new())));
        let provider: Arc<dyn EmailProvider> = recorder.clone();
        let rows = claim(&pool, &[old_reset]).await;
        process_rows(&pool, &provider, rows, 100, now).await.unwrap();
        assert_eq!(recorder.0.lock().unwrap().clone(), vec![to]);
    }
}
