// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::config::AppConfig;

use super::budget::class_for_template;
use super::preferences::{apply_footer, category_for_template, settings_url, Category};
use super::templates::{render, TemplateVars, EMAIL_VERIFIED_VAR};

/// One statement: the row is inserted only if the recipient has not switched the
/// email's category off (AF-013). `category.column()` is a fixed column name,
/// never user input. AF-024: `$10` is the budget class, `$11` the moment after
/// which a held reminder or nudge is dropped.
fn insert_sql(category: Option<Category>) -> String {
    let base = "INSERT INTO notifications \
         (template_key, locale, recipient_email, recipient_user_id, subject, body_html, body_text, \
          attachment_filename, attachment_content, email_class, send_before) \
         SELECT $1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11";
    match category {
        None => base.to_string(),
        Some(c) => format!(
            "{base} WHERE NOT EXISTS (SELECT 1 FROM notification_preferences np \
             WHERE np.user_id = $4 AND np.{col} = FALSE)",
            col = c.column()
        ),
    }
}

/// Records whether the recipient's address is verified. Templates leave the
/// (unverified, user-typed) name out of emails to unverified addresses, so a
/// sign-up made with someone else's address cannot put text in their inbox.
pub fn stamp_email_verified(vars: TemplateVars, verified: bool) -> TemplateVars {
    vars.with(EMAIL_VERIFIED_VAR, if verified { "true" } else { "false" })
}

async fn recipient_verified(
    conn: &mut PgConnection,
    recipient_user_id: Option<Uuid>,
) -> Result<Option<bool>, sqlx::Error> {
    let Some(id) = recipient_user_id else {
        return Ok(None);
    };
    sqlx::query_scalar("SELECT email_verified_at IS NOT NULL FROM users WHERE id = $1")
        .bind(id)
        .fetch_optional(conn)
        .await
}

pub async fn enqueue_in_tx(
    conn: &mut PgConnection,
    config: &AppConfig,
    template_key: &str,
    locale: &str,
    recipient_email: &str,
    recipient_user_id: Option<Uuid>,
    vars: TemplateVars,
) -> Result<(), sqlx::Error> {
    enqueue_with_attachment_in_tx(
        conn,
        config,
        template_key,
        locale,
        recipient_email,
        recipient_user_id,
        vars,
        None,
        None,
    )
    .await
}

/// AF-024: like [`enqueue_in_tx`], for a reminder or nudge that is useless
/// after `send_before` (a session reminder: the session start). If the daily
/// budget holds it back until then, it is dropped.
#[allow(clippy::too_many_arguments)]
pub async fn enqueue_in_tx_until(
    conn: &mut PgConnection,
    config: &AppConfig,
    template_key: &str,
    locale: &str,
    recipient_email: &str,
    recipient_user_id: Option<Uuid>,
    vars: TemplateVars,
    send_before: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    insert_one(
        conn,
        config,
        template_key,
        locale,
        recipient_email,
        recipient_user_id,
        vars,
        None,
        None,
        Some(send_before),
    )
    .await
    .map(|_| ())
}

/// AF-024 phase D: like [`enqueue_in_tx`], answering the queued row's id
/// (`None` when e-mail is off or the recipient switched the category off),
/// so a reminder can be dropped from the queue when it is no longer needed.
#[allow(clippy::too_many_arguments)]
pub async fn enqueue_in_tx_returning_id(
    conn: &mut PgConnection,
    config: &AppConfig,
    template_key: &str,
    locale: &str,
    recipient_email: &str,
    recipient_user_id: Option<Uuid>,
    vars: TemplateVars,
    send_before: Option<DateTime<Utc>>,
) -> Result<Option<Uuid>, sqlx::Error> {
    insert_one(
        conn,
        config,
        template_key,
        locale,
        recipient_email,
        recipient_user_id,
        vars,
        None,
        None,
        send_before,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn enqueue_with_attachment_in_tx(
    conn: &mut PgConnection,
    config: &AppConfig,
    template_key: &str,
    locale: &str,
    recipient_email: &str,
    recipient_user_id: Option<Uuid>,
    vars: TemplateVars,
    attachment_filename: Option<&str>,
    attachment_content: Option<&[u8]>,
) -> Result<(), sqlx::Error> {
    insert_one(
        conn,
        config,
        template_key,
        locale,
        recipient_email,
        recipient_user_id,
        vars,
        attachment_filename,
        attachment_content,
        None,
    )
    .await
    .map(|_| ())
}

#[allow(clippy::too_many_arguments)]
async fn insert_one(
    conn: &mut PgConnection,
    config: &AppConfig,
    template_key: &str,
    locale: &str,
    recipient_email: &str,
    recipient_user_id: Option<Uuid>,
    mut vars: TemplateVars,
    attachment_filename: Option<&str>,
    attachment_content: Option<&[u8]>,
    send_before: Option<DateTime<Utc>>,
) -> Result<Option<Uuid>, sqlx::Error> {
    if !config.notifications_enabled {
        return Ok(None);
    }

    if !vars.values.contains_key(EMAIL_VERIFIED_VAR) {
        if let Some(verified) = recipient_verified(&mut *conn, recipient_user_id).await? {
            vars = stamp_email_verified(vars, verified);
        }
    }

    let rendered = render(template_key, locale, &vars);

    // AF-013: switchable emails carry a link to the notification settings and are
    // skipped when the recipient turned that category off. Security emails and
    // address-only emails (no account) are always sent, without the link.
    let category = category_for_template(template_key);
    let link = match (category, recipient_user_id) {
        (Some(_), Some(uid)) => Some(settings_url(&config.app_base_url, &config.jwt_secret, uid)),
        _ => None,
    };
    let (body_html, body_text) =
        apply_footer(&rendered.html, &rendered.text, locale, link.as_deref());

    let sql = format!("{} RETURNING id", insert_sql(category));
    let id: Option<Uuid> = sqlx::query_scalar(&sql)
        .bind(template_key)
        .bind(locale)
        .bind(recipient_email)
        .bind(recipient_user_id)
        .bind(&rendered.subject)
        .bind(&body_html)
        .bind(&body_text)
        .bind(attachment_filename)
        .bind(attachment_content)
        .bind(class_for_template(template_key).as_str())
        .bind(send_before)
        .fetch_optional(&mut *conn)
        .await?;

    if id.is_none() {
        tracing::info!(
            template_key = %template_key,
            recipient = %recipient_email,
            "notification skipped: recipient turned this category off"
        );
    } else {
        tracing::info!(
            template_key = %template_key,
            recipient = %recipient_email,
            "notification queued"
        );
    }

    Ok(id)
}

pub async fn enqueue(
    pool: &PgPool,
    config: &AppConfig,
    template_key: &str,
    locale: &str,
    recipient_email: &str,
    recipient_user_id: Option<Uuid>,
    vars: TemplateVars,
) -> Result<(), sqlx::Error> {
    enqueue_with_attachment(
        pool,
        config,
        template_key,
        locale,
        recipient_email,
        recipient_user_id,
        vars,
        None,
        None,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
pub async fn enqueue_with_attachment(
    pool: &PgPool,
    config: &AppConfig,
    template_key: &str,
    locale: &str,
    recipient_email: &str,
    recipient_user_id: Option<Uuid>,
    vars: TemplateVars,
    attachment_filename: Option<&str>,
    attachment_content: Option<&[u8]>,
) -> Result<(), sqlx::Error> {
    if !config.notifications_enabled {
        tracing::info!(
            template_key = %template_key,
            recipient = %recipient_email,
            "notifications disabled — skipping enqueue"
        );
        return Ok(());
    }

    let mut conn = pool.acquire().await?;
    enqueue_with_attachment_in_tx(
        &mut conn,
        config,
        template_key,
        locale,
        recipient_email,
        recipient_user_id,
        vars,
        attachment_filename,
        attachment_content,
    )
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn insert_sql_checks_the_right_column() {
        assert!(!insert_sql(None).contains("notification_preferences"));
        let sql = insert_sql(Some(Category::SessionReminders));
        assert!(sql.contains("np.session_reminders = FALSE"));
        assert!(sql.contains("np.user_id = $4"));
        // AF-024: the budget class and the moment are stored with every row.
        assert!(sql.contains("email_class, send_before") && sql.contains("$10, $11"));
    }

    /// Needs a throwaway database in `TEST_DATABASE_URL` (migrated here); skips without one.
    #[tokio::test]
    async fn enqueue_respects_preferences() {
        let Ok(url) = std::env::var("TEST_DATABASE_URL") else {
            eprintln!("TEST_DATABASE_URL not set: skipping enqueue_respects_preferences");
            return;
        };
        let pool = PgPool::connect(&url).await.expect("db connect");
        sqlx::migrate!("./migrations").run(&pool).await.expect("migrate");
        let mut config = AppConfig::for_tests();
        config.notifications_enabled = true;

        let uid = Uuid::new_v4();
        let email = format!("af013-{uid}@example.test");
        sqlx::query("INSERT INTO users (id, name, email, password_hash) VALUES ($1, 'اختبار', $2, '')")
            .bind(uid)
            .bind(&email)
            .execute(&pool)
            .await
            .unwrap();
        let count = |key: &'static str| {
            let pool = pool.clone();
            async move {
                sqlx::query_scalar::<_, i64>(
                    "SELECT COUNT(*) FROM notifications WHERE recipient_user_id = $1 AND template_key = $2",
                )
                .bind(uid)
                .bind(key)
                .fetch_one(&pool)
                .await
                .unwrap()
            }
        };
        let vars = || TemplateVars::new().with("name", "اختبار");

        // No preference row: everything is sent, with the settings link.
        enqueue(&pool, &config, "session_reminder", "ar", &email, Some(uid), vars()).await.unwrap();
        assert_eq!(count("session_reminder").await, 1);
        let (html, text): (String, String) = sqlx::query_as(
            "SELECT body_html, body_text FROM notifications WHERE recipient_user_id = $1 AND template_key = 'session_reminder'",
        )
        .bind(uid)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(html.contains("/settings/notifications?token="), "no settings link in html");
        assert!(text.contains("/settings/notifications?token="), "no settings link in text");
        assert!(!html.contains(super::super::preferences::FOOTER_MARKER));

        // Reminders off: reminder skipped, other categories still sent.
        let prefs = super::super::preferences::Preferences {
            session_reminders: false,
            ..Default::default()
        };
        super::super::preferences::save(&pool, uid, &prefs).await.unwrap();
        enqueue(&pool, &config, "session_reminder", "ar", &email, Some(uid), vars()).await.unwrap();
        assert_eq!(count("session_reminder").await, 1, "reminder should be skipped");
        enqueue(&pool, &config, "session_cancelled", "ar", &email, Some(uid), vars()).await.unwrap();
        assert_eq!(count("session_cancelled").await, 1);

        // Everything off: security email still sent, without the settings link.
        let all_off = super::super::preferences::Preferences {
            calendar_invites: false,
            invitation_emails: false,
            session_reminders: false,
            session_updates: false,
            other_emails: false,
        };
        super::super::preferences::save(&pool, uid, &all_off).await.unwrap();
        enqueue(&pool, &config, "password_reset", "ar", &email, Some(uid), vars().with("reset_url", "https://x"))
            .await
            .unwrap();
        assert_eq!(count("password_reset").await, 1);
        enqueue(&pool, &config, "share_nudge", "ar", &email, Some(uid), vars()).await.unwrap();
        assert_eq!(count("share_nudge").await, 0);
        let reset_html: String = sqlx::query_scalar(
            "SELECT body_html FROM notifications WHERE recipient_user_id = $1 AND template_key = 'password_reset'",
        )
        .bind(uid)
        .fetch_one(&pool)
        .await
        .unwrap();
        assert!(!reset_html.contains("/settings/notifications"));

        // Inside a transaction (scheduler path) the filter works the same.
        let mut tx = pool.begin().await.unwrap();
        enqueue_in_tx(&mut tx, &config, "session_reminder", "ar", &email, Some(uid), vars()).await.unwrap();
        tx.commit().await.unwrap();
        assert_eq!(count("session_reminder").await, 1);

        sqlx::query("DELETE FROM notifications WHERE recipient_user_id = $1").bind(uid).execute(&pool).await.unwrap();
        sqlx::query("DELETE FROM users WHERE id = $1").bind(uid).execute(&pool).await.unwrap();
    }
}
