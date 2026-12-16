// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-047 (plan 3.2 to 3.4): «التسليم», handing certificates over to their students.
//!
//! A certificate is issued held (`released_at` NULL): it has its number, can be printed and
//! checked by QR, but its student sees nothing of it. Handing over sets `released_at` and
//! `released_by`, writes one in-app notice per certificate and, when asked, the
//! `certificate_issued` e-mail. Both paths (issuing with `release: true` and
//! `POST /api/certificates/release`) go through [`hand_over`], so they cannot drift apart.
//!
//! The e-mail rule (plan 3.4): at most [`CERTIFICATE_EMAIL_LIMIT`] certificate e-mails may wait
//! in the queue at once. A hand-over with e-mail that would pass it is refused whole (`400
//! certificate_release_too_many_emails`); the in-app notices cost nothing and are always
//! written. The check and the queueing run under one advisory lock, so two hand-overs at the
//! same moment cannot both pass it.

use std::collections::BTreeSet;

use axum::{extract::State, http::StatusCode, Json};
use chrono::Utc;
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::{PgConnection, Postgres, QueryBuilder};
use uuid::Uuid;

use super::issue::queue_email;
use super::{bad_request, forbidden, not_found, require, ApiResult};
use crate::api::coded_error::CodedError;
use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::authz::{self, Permission};
use crate::certificates::kind::Kind;

/// At most this many certificate e-mails may wait (queued, not sent) at once.
pub const CERTIFICATE_EMAIL_LIMIT: i64 = 40;
/// At most this many ids in one hand-over by selection (as many as one issue).
pub const MAX_RELEASE_IDS: usize = super::issue::MAX_STUDENTS;

/// The e-mail template of a certificate (issued or handed over).
const TEMPLATE_KEY: &str = "certificate_issued";

/// Certificate e-mails queued and not sent yet (the worker's `queued` and `sending`).
pub(crate) async fn emails_waiting<'e, E>(db: E) -> Result<i64, sqlx::Error>
where
    E: sqlx::PgExecutor<'e>,
{
    sqlx::query_scalar(
        "SELECT COUNT(*) FROM notifications WHERE template_key = $1 AND status IN ('queued', 'sending')",
    )
    .bind(TEMPLATE_KEY)
    .fetch_one(db)
    .await
}

/// Refuses (`400 certificate_release_too_many_emails {max, waiting, requested}`) when `adding`
/// more certificate e-mails would pass the limit. Takes the advisory lock that serialises
/// hand-overs with e-mail until the transaction ends. Nothing to check while mail is off (no
/// e-mail is queued then).
pub(crate) async fn check_email_room(conn: &mut PgConnection, state: &AppState, adding: usize) -> ApiResult<()> {
    if adding == 0 || !state.config.notifications_enabled {
        return Ok(());
    }
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('af047_certificate_release_mail'))")
        .execute(&mut *conn)
        .await?;
    let waiting = emails_waiting(&mut *conn).await?;
    if waiting + adding as i64 > CERTIFICATE_EMAIL_LIMIT {
        return Err(bad_request("certificate_release_too_many_emails")
            .with("max", CERTIFICATE_EMAIL_LIMIT)
            .with("waiting", waiting)
            .with("requested", adding));
    }
    Ok(())
}

/// What the notice and the e-mail of one handed-over certificate need.
#[derive(sqlx::FromRow)]
struct Recipient {
    id: Uuid,
    student_id: Uuid,
    kind: String,
    template_name: Option<String>,
    achievement: Option<String>,
    short_name: String,
    email: String,
    locale: String,
}

/// After `ids` were handed over in this transaction: one in-app notice each (kind
/// `certificate_released`, deduplicated per certificate) and, with `send_email`, the
/// `certificate_issued` e-mail (it follows the student's "other e-mails" switch). Answers how
/// many e-mails were really queued.
pub(crate) async fn hand_over(
    conn: &mut PgConnection,
    state: &AppState,
    ids: &[Uuid],
    send_email: bool,
) -> ApiResult<u32> {
    if ids.is_empty() {
        return Ok(0);
    }
    let rows: Vec<Recipient> = sqlx::query_as(
        "SELECT c.id, c.student_id, c.kind, COALESCE(t.name, c.snapshot->>'template_name') AS template_name, \
         c.achievement, u.name AS short_name, u.email, u.preferred_language AS locale \
         FROM certificates c JOIN users u ON u.id = c.student_id \
         LEFT JOIN certificate_templates t ON t.id = c.template_id \
         WHERE c.id = ANY($1) ORDER BY array_position($1, c.id)",
    )
    .bind(ids)
    .fetch_all(&mut *conn)
    .await?;
    let now = Utc::now();
    let mut queued = 0u32;
    for r in &rows {
        crate::in_app::notify(
            &mut *conn,
            r.student_id,
            crate::in_app::KIND_CERTIFICATE_RELEASED,
            json!({ "certificate_id": r.id, "kind": r.kind, "template_name": r.template_name }),
            Some(&format!("{}:{}", crate::in_app::KIND_CERTIFICATE_RELEASED, r.id)),
            now,
        )
        .await?;
        if send_email {
            let kind = Kind::parse(&r.kind).ok_or_else(CodedError::server)?;
            if queue_email(
                &mut *conn,
                state,
                kind,
                r.student_id,
                &r.short_name,
                &r.email,
                &r.locale,
                r.achievement.as_deref(),
            )
            .await?
            {
                queued += 1;
            }
        }
    }
    Ok(queued)
}

fn yes() -> bool {
    true
}

#[derive(Debug, Deserialize)]
pub struct ReleaseBody {
    #[serde(default)]
    pub ids: Option<Vec<Uuid>>,
    #[serde(default)]
    pub room_id: Option<Uuid>,
    #[serde(default)]
    pub course_id: Option<Uuid>,
    /// Queue the `certificate_issued` e-mail too (default true; the 40 rule applies).
    #[serde(default = "yes")]
    pub send_email: bool,
}

fn selector_error() -> CodedError {
    bad_request("certificate_release_selector")
}

/// The held, in-force certificates the body selects, locked for this transaction, and how
/// many selected ids are skipped (already handed over, revoked or replaced). Refusals: an id
/// she does not see (the whole call, `404`), a halaqah outside her scope (`404`) or one she may
/// not hand over in (`403`), a مقرر without `certificates_all` (`403`) or unknown (`404`).
async fn select_held(
    conn: &mut PgConnection,
    state: &AppState,
    user: &AuthenticatedUser,
    body: &ReleaseBody,
) -> ApiResult<(Vec<Uuid>, usize)> {
    match (&body.ids, body.room_id, body.course_id) {
        (Some(ids), None, None) => {
            if ids.is_empty() {
                return Err(selector_error());
            }
            if ids.len() > MAX_RELEASE_IDS {
                return Err(bad_request("certificate_release_ids_limit").with("max", MAX_RELEASE_IDS));
            }
            let unique: Vec<Uuid> = ids.iter().copied().collect::<BTreeSet<_>>().into_iter().collect();
            // Her list's scope is exactly what she may hand over: every certificate for the
            // platform team; for a supervisor the ones she issued and those of her scope's
            // halaqat (`authz::releases_certificate`, same switch, same scope).
            let mut qb: QueryBuilder<Postgres> = QueryBuilder::new(
                "SELECT c.id, (c.status = 'issued' AND c.released_at IS NULL) AS held FROM certificates c \
                 JOIN users u ON u.id = c.student_id WHERE c.id = ANY(",
            );
            qb.push_bind(&unique).push(")");
            authz::push_certificate_scope(&mut qb, user.actor(), "c");
            qb.push(" FOR UPDATE OF c");
            let rows: Vec<(Uuid, bool)> = qb.build_query_as().fetch_all(&mut *conn).await?;
            if rows.len() != unique.len() {
                return Err(not_found());
            }
            let held: Vec<Uuid> = rows.iter().filter(|r| r.1).map(|r| r.0).collect();
            let skipped = unique.len() - held.len();
            Ok((held, skipped))
        }
        (None, Some(room_id), None) => {
            authz::require_room(&state.db, user.actor(), room_id, Permission::CertificatesRelease)
                .await
                .map_err(CodedError::from)?;
            let held: Vec<Uuid> = sqlx::query_scalar(
                "SELECT c.id FROM certificates c WHERE c.room_id = $1 AND c.status = 'issued' \
                 AND c.released_at IS NULL ORDER BY c.created_at, c.id FOR UPDATE",
            )
            .bind(room_id)
            .fetch_all(&mut *conn)
            .await?;
            Ok((held, 0))
        }
        (None, None, Some(course_id)) => {
            if !user.can(Permission::CertificatesAll) {
                return Err(forbidden());
            }
            let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM courses WHERE id = $1)")
                .bind(course_id)
                .fetch_one(&mut *conn)
                .await?;
            if !exists {
                return Err(not_found());
            }
            let held: Vec<Uuid> = sqlx::query_scalar(
                "SELECT c.id FROM certificates c JOIN rooms r ON r.id = c.room_id \
                 WHERE r.course_id = $1 AND c.status = 'issued' AND c.released_at IS NULL \
                 ORDER BY c.created_at, c.id FOR UPDATE OF c",
            )
            .bind(course_id)
            .fetch_all(&mut *conn)
            .await?;
            Ok((held, 0))
        }
        _ => Err(selector_error()),
    }
}

/// `POST /api/certificates/release` `{ids | room_id | course_id, send_email?}`: hands over
/// every selected certificate that is in force and held, in one transaction, and answers
/// `{released, skipped, emails_queued}`. Safe to repeat: handed-over, revoked and replaced
/// certificates are skipped. Needs `certificates_release` (`permission_disabled` when only a
/// switch refuses it); the selectors and refusals are in [`select_held`]; the e-mail rule in
/// [`check_email_room`].
pub async fn release_certificates(
    State(state): State<AppState>,
    user: AuthenticatedUser,
    Json(body): Json<ReleaseBody>,
) -> ApiResult<(StatusCode, Json<Value>)> {
    require(&user, Permission::CertificatesRelease)?;
    let mut tx = state.db.begin().await?;
    let (held, skipped) = select_held(&mut tx, &state, &user, &body).await?;
    if body.send_email {
        check_email_room(&mut tx, &state, held.len()).await?;
    }
    let released: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE certificates SET released_at = now(), released_by = $2 \
         WHERE id = ANY($1) AND status = 'issued' AND released_at IS NULL RETURNING id",
    )
    .bind(&held)
    .bind(user.id)
    .fetch_all(&mut *tx)
    .await?;
    let emails_queued = hand_over(&mut tx, &state, &released, body.send_email).await?;
    tx.commit().await?;
    let skipped = skipped + (held.len() - released.len());
    Ok((
        StatusCode::OK,
        Json(json!({ "released": released.len(), "skipped": skipped, "emails_queued": emails_queued })),
    ))
}
