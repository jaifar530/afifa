// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::config::AppConfig;

use super::templates::{render, TemplateVars, EMAIL_VERIFIED_VAR};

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

#[allow(clippy::too_many_arguments)]
pub async fn enqueue_with_attachment_in_tx(
    conn: &mut PgConnection,
    config: &AppConfig,
    template_key: &str,
    locale: &str,
    recipient_email: &str,
    recipient_user_id: Option<Uuid>,
    mut vars: TemplateVars,
    attachment_filename: Option<&str>,
    attachment_content: Option<&[u8]>,
) -> Result<(), sqlx::Error> {
    if !config.notifications_enabled {
        return Ok(());
    }

    if !vars.values.contains_key(EMAIL_VERIFIED_VAR) {
        if let Some(verified) = recipient_verified(&mut *conn, recipient_user_id).await? {
            vars = stamp_email_verified(vars, verified);
        }
    }

    let rendered = render(template_key, locale, &vars);

    sqlx::query(
        "INSERT INTO notifications \
         (template_key, locale, recipient_email, recipient_user_id, subject, body_html, body_text, \
          attachment_filename, attachment_content) \
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(template_key)
    .bind(locale)
    .bind(recipient_email)
    .bind(recipient_user_id)
    .bind(&rendered.subject)
    .bind(&rendered.html)
    .bind(&rendered.text)
    .bind(attachment_filename)
    .bind(attachment_content)
    .execute(&mut *conn)
    .await?;

    tracing::info!(
        template_key = %template_key,
        recipient = %recipient_email,
        "notification queued"
    );

    Ok(())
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
