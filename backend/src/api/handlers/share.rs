// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use rand::Rng;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::authz::{self, Permission, Refused};
use crate::models::share_link::ShareLink;
use crate::notifications::{enqueue, TemplateVars};
use crate::services::ics::{build_session_ics, ics_calendar_response, SessionIcsInput};

use super::enrollments::{enroll_student, notify_pending_enrollment_request, EnrollOutcome, EnrollStudentError};

#[path = "share_html.rs"]
mod share_html;

pub use share_html::share_landing;

const TOKEN_ALPHABET: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789_-";
const TOKEN_LEN: usize = 24;

const INSTANCE_APP_NAME: &str = "عفيفة";
const INSTANCE_TAGLINE: &str = "منصة تعليم القرآن الكريم";

#[derive(Serialize)]
pub struct ApiMessage {
    pub message: &'static str,
    pub code: &'static str,
}

#[derive(Deserialize)]
pub struct CreateShareLinkRequest {
    pub target_type: String,
    pub target_id: Option<Uuid>,
    pub expires_at: Option<DateTime<Utc>>,
    pub max_uses: Option<i32>,
    pub auto_approve: Option<bool>,
    pub email_bound: Option<String>,
}

#[derive(Serialize)]
pub struct ShareLinkResponse {
    pub id: Uuid,
    pub token: String,
    pub share_url: String,
    pub target_type: String,
    pub target_id: Option<Uuid>,
    pub expires_at: Option<DateTime<Utc>>,
    pub max_uses: Option<i32>,
    pub use_count: i32,
    pub created_at: DateTime<Utc>,
}

#[derive(Serialize)]
pub struct ShareLinkListItem {
    pub id: Uuid,
    pub token: String,
    pub share_url: String,
    pub target_type: String,
    pub target_id: Option<Uuid>,
    pub use_count: i32,
    pub join_count: i32,
    pub revoked_at: Option<DateTime<Utc>>,
    pub expires_at: Option<DateTime<Utc>>,
    pub max_uses: Option<i32>,
    pub email_bound: Option<String>,
    pub auto_approve: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Deserialize)]
pub struct ListShareLinksQuery {
    pub target_type: Option<String>,
    pub target_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize)]
pub struct HalaqahTeaser {
    pub name: String,
    pub teacher_name: String,
    pub riwaya: String,
    pub halaqah_type: String,
    pub is_public: bool,
    pub enrollment_open: bool,
    pub requires_approval: bool,
    pub max_students: i32,
    pub enrolled_count: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct InviteTeaser {
    pub name: String,
    pub teacher_name: String,
    pub riwaya: String,
    pub halaqah_type: String,
    pub is_public: bool,
    pub enrollment_open: bool,
    pub requires_approval: bool,
    pub max_students: i32,
    pub enrolled_count: i64,
    pub auto_approve: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct SessionTeaser {
    pub title: Option<String>,
    pub scheduled_at: DateTime<Utc>,
    pub duration_minutes: i32,
    pub status: String,
    pub room_name: String,
    pub teacher_name: String,
    pub timezone: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct InstanceTeaser {
    pub app_name: &'static str,
    pub tagline: &'static str,
}

pub enum TeaserPayload {
    Halaqah {
        teaser: HalaqahTeaser,
        description: Option<String>,
    },
    Invite {
        teaser: InviteTeaser,
        description: Option<String>,
    },
    Session {
        teaser: SessionTeaser,
    },
    Instance {
        teaser: InstanceTeaser,
    },
}

pub enum ShareError {
    InvalidLink,
    Db(sqlx::Error),
}

#[derive(Serialize)]
pub struct AcceptShareResponse {
    pub target_type: String,
    pub target_id: Option<Uuid>,
    pub route: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enrollment_status: Option<String>,
    pub joined: bool,
    /// When the target room has a live session the student can enter.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session_id: Option<Uuid>,
}

const LINK_COLS: &str = "id, token, target_type, target_id, created_by, auto_approve, \
     email_bound, expires_at, max_uses, use_count, join_count, revoked_at, created_at";

#[derive(Serialize)]
#[serde(tag = "target_type", rename_all = "snake_case")]
pub enum PublicShareResponse {
    Halaqah(HalaqahTeaser),
    Invite(InviteTeaser),
    Session(SessionTeaser),
    Instance(InstanceTeaser),
}

#[derive(FromRow)]
struct HalaqahTeaserRow {
    name: String,
    teacher_name: String,
    riwaya: String,
    halaqah_type: String,
    is_public: bool,
    enrollment_open: bool,
    requires_approval: bool,
    max_students: i32,
    description: Option<String>,
    enrolled_count: i64,
}

#[derive(FromRow)]
struct SessionTeaserRow {
    title: Option<String>,
    scheduled_at: DateTime<Utc>,
    duration_minutes: i32,
    status: String,
    room_name: String,
    teacher_name: String,
    timezone: String,
}

fn generate_share_token() -> String {
    let mut rng = rand::thread_rng();
    (0..TOKEN_LEN)
        .map(|_| {
            let idx = rng.gen_range(0..TOKEN_ALPHABET.len());
            TOKEN_ALPHABET[idx] as char
        })
        .collect()
}

/// Ensure an active halaqah share link exists. Returns `(token, newly_created)`.
pub async fn ensure_halaqah_share_link(
    pool: &sqlx::PgPool,
    room_id: Uuid,
    created_by: Uuid,
) -> Result<(String, bool), sqlx::Error> {
    let existing: Option<String> = sqlx::query_scalar(
        "SELECT token FROM share_links \
         WHERE target_type = 'halaqah' AND target_id = $1 \
           AND revoked_at IS NULL \
           AND (expires_at IS NULL OR expires_at > NOW()) \
           AND (max_uses IS NULL OR use_count < max_uses) \
         ORDER BY created_at ASC \
         LIMIT 1",
    )
    .bind(room_id)
    .fetch_optional(pool)
    .await?;

    if let Some(token) = existing {
        return Ok((token, false));
    }

    for _ in 0..5 {
        let token = generate_share_token();
        let result = sqlx::query(
            "INSERT INTO share_links \
             (token, target_type, target_id, created_by, auto_approve, email_bound, expires_at, max_uses) \
             VALUES ($1, 'halaqah', $2, $3, false, NULL, NULL, NULL)",
        )
        .bind(&token)
        .bind(room_id)
        .bind(created_by)
        .execute(pool)
        .await;

        match result {
            Ok(_) => return Ok((token, true)),
            Err(e) if is_unique_violation(&e) => continue,
            Err(e) => return Err(e),
        }
    }

    Err(sqlx::Error::Protocol(
        "failed to allocate unique share token".into(),
    ))
}

fn share_url(config: &crate::config::AppConfig, token: &str) -> String {
    format!(
        "{}/s/{}",
        config.public_base_url.trim_end_matches('/'),
        token
    )
}

fn is_unique_violation(err: &sqlx::Error) -> bool {
    matches!(
        err,
        sqlx::Error::Database(db) if db.code().as_deref() == Some("23505")
    )
}

fn is_valid_target_type(target_type: &str) -> bool {
    matches!(
        target_type,
        "halaqah" | "session" | "invite" | "instance"
    )
}

/// A refused link or invitation: the unchanged `not_owner` answer,
/// `permission_disabled` when the teacher's `teacher_invite_students` switch
/// is off (AF-019 phase 2), `not_found` outside a supervisor's scope (phase 4).
fn not_owner_or_disabled(r: authz::Refused) -> (StatusCode, Json<ApiMessage>) {
    let (message, code) = match r {
        authz::Refused::Disabled => (authz::PERMISSION_DISABLED_MESSAGE, authz::PERMISSION_DISABLED),
        authz::Refused::Status(StatusCode::FORBIDDEN) => ("غير مصرح", "not_owner"),
        authz::Refused::Status(StatusCode::NOT_FOUND) => ("غير موجود", "not_found"),
        authz::Refused::Status(_) => return server_error(),
    };
    (r.status(), Json(ApiMessage { message, code }))
}

fn server_error() -> (StatusCode, Json<ApiMessage>) {
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(ApiMessage {
            message: "خطأ في الخادم",
            code: "server_error",
        }),
    )
}

async fn room_teacher_id(
    db: &sqlx::PgPool,
    room_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT teacher_id FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_optional(db)
        .await
}

async fn session_room_teacher_id(
    db: &sqlx::PgPool,
    session_id: Uuid,
) -> Result<Option<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT r.teacher_id FROM sessions s \
         INNER JOIN rooms r ON r.id = s.room_id \
         WHERE s.id = $1",
    )
    .bind(session_id)
    .fetch_optional(db)
    .await
}

/// The teacher of the halaqah a link points to (its halaqah, or its session's
/// halaqah); None for an instance link or a target that is gone.
async fn link_teacher_id(
    db: &sqlx::PgPool,
    target_type: &str,
    target_id: Option<Uuid>,
) -> Result<Option<Uuid>, sqlx::Error> {
    let Some(target_id) = target_id else {
        return Ok(None);
    };
    match target_type {
        "halaqah" | "invite" => room_teacher_id(db, target_id).await,
        "session" => session_room_teacher_id(db, target_id).await,
        _ => Ok(None),
    }
}

/// AF-019 phase 5: links of a halaqah the actor organises as its teacher's
/// supervisor are hers to list and revoke, under `supervisor_manage` (not
/// the teacher switches). `None` when the link's halaqah is not one of her
/// teachers' (the older rules apply); else whether she may.
async fn supervisor_link_right(
    db: &sqlx::PgPool,
    auth: &AuthenticatedUser,
    target_type: &str,
    target_id: Option<Uuid>,
) -> Result<Option<Result<(), authz::Denial>>, StatusCode> {
    let Some(teacher) = link_teacher_id(db, target_type, target_id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    else {
        return Ok(None);
    };
    let relation = authz::teacher_relation(db, auth.actor(), teacher).await?;
    Ok(match relation {
        authz::RoomRelation::Supervisor => Some(relation.check(auth.actor(), Permission::Invite)),
        authz::RoomRelation::None => match authz::hidden_or_forbidden(auth.role) {
            // Outside a supervisor's scope: she cannot learn the link exists.
            authz::Denial::Hidden => Some(Err(authz::Denial::Hidden)),
            authz::Denial::Forbidden | authz::Denial::Disabled => None,
        },
        authz::RoomRelation::Admin
        | authz::RoomRelation::Owner
        | authz::RoomRelation::Student(_)
        | authz::RoomRelation::PublicVisitor => None,
    })
}

async fn target_exists(
    db: &sqlx::PgPool,
    target_type: &str,
    target_id: Uuid,
) -> Result<bool, sqlx::Error> {
    let exists = match target_type {
        "halaqah" | "invite" => {
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM rooms WHERE id = $1)")
                .bind(target_id)
                .fetch_one(db)
                .await?
        }
        "session" => {
            sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM sessions WHERE id = $1)")
                .bind(target_id)
                .fetch_one(db)
                .await?
        }
        _ => false,
    };
    Ok(exists)
}

async fn authorize_create(
    db: &sqlx::PgPool,
    auth: &AuthenticatedUser,
    target_type: &str,
    target_id: Option<Uuid>,
) -> Result<(), (StatusCode, Json<ApiMessage>)> {
    if target_type == "instance" {
        if !auth.can(Permission::InstanceLinks) {
            return Err((
                StatusCode::FORBIDDEN,
                Json(ApiMessage {
                    message: "غير مصرح",
                    code: "not_owner",
                }),
            ));
        }
        if target_id.is_some() {
            return Err((
                StatusCode::BAD_REQUEST,
                Json(ApiMessage {
                    message: "معرف الهدف غير صالح",
                    code: "invalid_target",
                }),
            ));
        }
        return Ok(());
    }

    let Some(target_id) = target_id else {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "معرف الهدف مطلوب",
                code: "invalid_target",
            }),
        ));
    };

    let teacher_id = match target_type {
        "halaqah" | "invite" => room_teacher_id(db, target_id).await.map_err(|_| server_error())?,
        "session" => {
            session_room_teacher_id(db, target_id)
                .await
                .map_err(|_| server_error())?
        }
        _ => None,
    };

    let Some(teacher_id) = teacher_id else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ApiMessage {
                message: "غير موجود",
                code: "not_found",
            }),
        ));
    };

    authz::check_room(db, auth.actor(), Permission::Invite, teacher_id)
        .await
        .map_err(not_owner_or_disabled)?;

    Ok(())
}

fn share_link_response(link: &ShareLink, config: &crate::config::AppConfig) -> ShareLinkResponse {
    ShareLinkResponse {
        id: link.id,
        token: link.token.clone(),
        share_url: share_url(config, &link.token),
        target_type: link.target_type.clone(),
        target_id: link.target_id,
        expires_at: link.expires_at,
        max_uses: link.max_uses,
        use_count: link.use_count,
        created_at: link.created_at,
    }
}

pub async fn create_link(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(req): Json<CreateShareLinkRequest>,
) -> Result<(StatusCode, Json<ShareLinkResponse>), (StatusCode, Json<ApiMessage>)> {
    let target_type = req.target_type.trim();
    if !is_valid_target_type(target_type) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "نوع الهدف غير صالح",
                code: "invalid_target_type",
            }),
        ));
    }

    authorize_create(&state.db, &auth, target_type, req.target_id).await?;

    if target_type != "instance" {
        let target_id = req.target_id.unwrap();
        let exists = target_exists(&state.db, target_type, target_id)
            .await
            .map_err(|_| server_error())?;
        if !exists {
            return Err((
                StatusCode::NOT_FOUND,
                Json(ApiMessage {
                    message: "غير موجود",
                    code: "not_found",
                }),
            ));
        }
    }

    let auto_approve = req.auto_approve.unwrap_or(false);

    for _ in 0..5 {
        let token = generate_share_token();
        let result = sqlx::query_as::<_, ShareLink>(
            "INSERT INTO share_links \
             (token, target_type, target_id, created_by, auto_approve, email_bound, expires_at, max_uses) \
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) \
             RETURNING id, token, target_type, target_id, created_by, auto_approve, email_bound, \
                       expires_at, max_uses, use_count, join_count, revoked_at, created_at",
        )
        .bind(&token)
        .bind(target_type)
        .bind(req.target_id)
        .bind(auth.id)
        .bind(auto_approve)
        .bind(req.email_bound.as_deref())
        .bind(req.expires_at)
        .bind(req.max_uses)
        .fetch_one(&state.db)
        .await;

        match result {
            Ok(link) => {
                let room_id = match target_type {
                    "halaqah" | "invite" => req.target_id,
                    "session" => {
                        if let Some(session_id) = req.target_id {
                            sqlx::query_scalar::<_, Uuid>(
                                "SELECT room_id FROM sessions WHERE id = $1",
                            )
                            .bind(session_id)
                            .fetch_optional(&state.db)
                            .await
                            .ok()
                            .flatten()
                        } else {
                            None
                        }
                    }
                    _ => None,
                };

                if let Some(room_id) = room_id {
                    crate::services::product_events::track(
                        &state.db,
                        "invite_link_created",
                        Some(auth.id),
                        Some(auth.role.key()),
                        serde_json::json!({ "room_id": room_id }),
                    )
                    .await;
                }

                return Ok((
                    StatusCode::CREATED,
                    Json(share_link_response(&link, &state.config)),
                ));
            }
            Err(e) if is_unique_violation(&e) => continue,
            Err(_) => return Err(server_error()),
        }
    }

    Err(server_error())
}

/// Best-effort: increment join_count for a valid instance share link. Never errors outward.
pub async fn try_attribute_instance_registration(db: &sqlx::PgPool, share_token: Option<&str>) {
    let Some(token) = share_token.map(str::trim).filter(|s| !s.is_empty()) else {
        return;
    };

    if let Err(e) = sqlx::query(
        "UPDATE share_links SET join_count = join_count + 1 \
         WHERE token = $1 AND target_type = 'instance' \
         AND revoked_at IS NULL \
         AND (expires_at IS NULL OR expires_at > NOW()) \
         AND (max_uses IS NULL OR use_count < max_uses)",
    )
    .bind(token)
    .execute(db)
    .await
    {
        tracing::debug!(
            error = %e,
            token,
            "instance share registration attribution skipped"
        );
    }
}

pub async fn list_links(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(params): Query<ListShareLinksQuery>,
) -> Result<Json<Vec<ShareLinkListItem>>, Refused> {
    if params.target_type.as_deref() == Some("instance") && !auth.can(Permission::InstanceLinks) {
        return Err(StatusCode::FORBIDDEN.into());
    }
    // AF-019 phase 2: the list shows her links' tokens; with her
    // `teacher_invite_students` switch off she does not see them. Phase 5:
    // for one of her teachers' halaqat a supervisor follows
    // `supervisor_manage` instead.
    let target_right = match (params.target_type.as_deref(), params.target_id) {
        (Some(t), Some(id)) => supervisor_link_right(&state.db, &auth, t.trim(), Some(id)).await?,
        _ => None,
    };
    match target_right {
        Some(right) => right?,
        None => {
            if authz::check(auth.actor(), Permission::Invite) == Err(authz::Denial::Disabled) {
                return Err(Refused::Disabled);
            }
        }
    }

    let mut qb = sqlx::QueryBuilder::new(
        "SELECT id, token, target_type, target_id, created_by, auto_approve, email_bound, \
         expires_at, max_uses, use_count, join_count, revoked_at, created_at \
         FROM share_links WHERE created_by = ",
    );
    qb.push_bind(auth.id);

    if let Some(target_type) = params.target_type.as_deref() {
        let t = target_type.trim();
        if is_valid_target_type(t) {
            qb.push(" AND target_type = ");
            qb.push_bind(t);
        }
    }
    if let Some(target_id) = params.target_id {
        qb.push(" AND target_id = ");
        qb.push_bind(target_id);
    }

    qb.push(" ORDER BY created_at DESC");

    let rows = qb
        .build_query_as::<ShareLink>()
        .fetch_all(&state.db)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;

    let items = rows
        .into_iter()
        .map(|link| ShareLinkListItem {
            id: link.id,
            token: link.token.clone(),
            share_url: share_url(&state.config, &link.token),
            target_type: link.target_type,
            target_id: link.target_id,
            use_count: link.use_count,
            join_count: link.join_count,
            revoked_at: link.revoked_at,
            expires_at: link.expires_at,
            max_uses: link.max_uses,
            email_bound: link.email_bound,
            auto_approve: link.auto_approve,
            created_at: link.created_at,
        })
        .collect();

    Ok(Json(items))
}

pub async fn revoke_link(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(link_id): Path<Uuid>,
) -> Result<Json<ApiMessage>, (StatusCode, Json<ApiMessage>)> {
    let row: Option<(Uuid, String, Option<Uuid>)> =
        sqlx::query_as("SELECT created_by, target_type, target_id FROM share_links WHERE id = $1")
            .bind(link_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|_| server_error())?;

    let Some((created_by, target_type, target_id)) = row else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ApiMessage {
                message: "غير موجود",
                code: "not_found",
            }),
        ));
    };

    if !auth.can(Permission::ShareLinksAll) {
        let right = supervisor_link_right(&state.db, &auth, &target_type, target_id)
            .await
            .map_err(|_| server_error())?;
        match right {
            // AF-019 phase 5: a link of one of her teachers' halaqat, whoever
            // made it: `supervisor_manage` (404 outside her scope).
            Some(right) => right.map_err(|d| not_owner_or_disabled(d.into()))?,
            None => {
                if auth.id != created_by {
                    return Err((
                        StatusCode::FORBIDDEN,
                        Json(ApiMessage {
                            message: "غير مصرح",
                            code: "not_owner",
                        }),
                    ));
                }
                // AF-019 phase 2: with her `teacher_invite_students` switch
                // off a teacher no longer manages links; the admin rotates or
                // removes them.
                if authz::check(auth.actor(), Permission::Invite) == Err(authz::Denial::Disabled) {
                    return Err(not_owner_or_disabled(authz::Refused::Disabled));
                }
            }
        }
    }

    sqlx::query(
        "UPDATE share_links SET revoked_at = COALESCE(revoked_at, NOW()) WHERE id = $1",
    )
    .bind(link_id)
    .execute(&state.db)
    .await
    .map_err(|_| server_error())?;

    Ok(Json(ApiMessage {
        message: "تم إلغاء الرابط",
        code: "revoked",
    }))
}

#[derive(Deserialize)]
pub struct SendRoomInvitesRequest {
    pub emails: Vec<String>,
    #[serde(default = "default_auto_approve")]
    pub auto_approve: bool,
    pub locale: Option<String>,
}

fn default_auto_approve() -> bool {
    true
}

#[derive(Serialize)]
pub struct InviteResultItem {
    pub id: Uuid,
    pub email: String,
    pub share_url: String,
    pub status: &'static str,
}

fn is_valid_email(email: &str) -> bool {
    let parts: Vec<&str> = email.split('@').collect();
    if parts.len() != 2 {
        return false;
    }
    let local = parts[0];
    let domain = parts[1];
    !local.is_empty()
        && !domain.is_empty()
        && domain.contains('.')
        && !domain.starts_with('.')
        && !domain.ends_with('.')
}

fn normalize_invite_locale(request_locale: Option<&str>, teacher_locale: &str) -> String {
    if let Some(loc) = request_locale.map(str::trim).filter(|s| !s.is_empty()) {
        if matches!(loc, "ar" | "en" | "fr") {
            return loc.to_string();
        }
    }
    let tl = teacher_locale.trim();
    if matches!(tl, "ar" | "en" | "fr") {
        return tl.to_string();
    }
    "ar".to_string()
}

async fn authorize_room_invites(
    db: &sqlx::PgPool,
    auth: &AuthenticatedUser,
    room_id: Uuid,
) -> Result<(String, String, String), (StatusCode, Json<ApiMessage>)> {
    let row: Option<(Uuid, String, String)> = sqlx::query_as(
        "SELECT r.teacher_id, r.name, u.preferred_language \
         FROM rooms r \
         INNER JOIN users u ON u.id = r.teacher_id \
         WHERE r.id = $1",
    )
    .bind(room_id)
    .fetch_optional(db)
    .await
    .map_err(|_| server_error())?;

    let Some((teacher_id, halaqah_name, teacher_locale)) = row else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ApiMessage {
                message: "غير موجود",
                code: "not_found",
            }),
        ));
    };

    authz::check_room(db, auth.actor(), Permission::Invite, teacher_id)
        .await
        .map_err(not_owner_or_disabled)?;

    let teacher_name: String = sqlx::query_scalar("SELECT name FROM users WHERE id = $1")
        .bind(teacher_id)
        .fetch_one(db)
        .await
        .map_err(|_| server_error())?;

    Ok((teacher_name, halaqah_name, teacher_locale))
}

async fn revoke_active_invites_for_email(
    db: &sqlx::PgPool,
    room_id: Uuid,
    email: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "UPDATE share_links SET revoked_at = COALESCE(revoked_at, NOW()) \
         WHERE target_type = 'invite' \
         AND target_id = $1 \
         AND email_bound = $2 \
         AND revoked_at IS NULL \
         AND (expires_at IS NULL OR expires_at > NOW()) \
         AND (max_uses IS NULL OR use_count < max_uses)",
    )
    .bind(room_id)
    .bind(email)
    .execute(db)
    .await?;
    Ok(())
}

async fn insert_invite_link(
    db: &sqlx::PgPool,
    room_id: Uuid,
    created_by: Uuid,
    email: &str,
    auto_approve: bool,
) -> Result<ShareLink, sqlx::Error> {
    for _ in 0..5 {
        let token = generate_share_token();
        let result = sqlx::query_as::<_, ShareLink>(
            "INSERT INTO share_links \
             (token, target_type, target_id, created_by, auto_approve, email_bound, max_uses) \
             VALUES ($1, 'invite', $2, $3, $4, $5, 1) \
             RETURNING id, token, target_type, target_id, created_by, auto_approve, email_bound, \
                       expires_at, max_uses, use_count, join_count, revoked_at, created_at",
        )
        .bind(&token)
        .bind(room_id)
        .bind(created_by)
        .bind(auto_approve)
        .bind(email)
        .fetch_one(db)
        .await;

        match result {
            Ok(link) => return Ok(link),
            Err(e) if is_unique_violation(&e) => continue,
            Err(e) => return Err(e),
        }
    }

    Err(sqlx::Error::RowNotFound)
}

/// Queues the invitation e-mail; `true` when it was queued (mail is
/// configured and the row was written), which is what the caps count.
async fn enqueue_halaqah_invite_email(
    state: &AppState,
    to_email: &str,
    locale: &str,
    teacher_name: &str,
    halaqah_name: &str,
    share_url: &str,
) -> bool {
    if !state.config.notifications_enabled {
        return false;
    }
    let vars = TemplateVars::new()
        .with("teacher_name", teacher_name)
        .with("halaqah_name", halaqah_name)
        .with("share_url", share_url);
    match enqueue(
        &state.db,
        &state.config,
        "halaqah_invite",
        locale,
        to_email,
        None,
        vars,
    )
    .await
    {
        Ok(()) => true,
        Err(e) => {
            tracing::error!(error = %e, "halaqah invitation e-mail not queued");
            false
        }
    }
}

/// AF-019 (S6 and the e-mail addendum): `429 invite_quota` (the sender's
/// daily cap) or `429 invite_quota_site` (the platform's) when `wanted` more
/// invitation e-mails would pass it. Checked before anything is sent.
async fn check_invite_quota(
    state: &AppState,
    sender: Uuid,
    wanted: i64,
) -> Result<(), (StatusCode, Json<ApiMessage>)> {
    let refused = crate::invite_quota::check(
        &state.db,
        &state.invite_mail,
        state.config.notifications_enabled,
        sender,
        wanted,
    )
    .await
    .map_err(|_| server_error())?;
    match refused {
        Some(cap) => Err((
            StatusCode::TOO_MANY_REQUESTS,
            Json(ApiMessage {
                message: cap.message(),
                code: cap.code(),
            }),
        )),
        None => Ok(()),
    }
}

pub async fn send_room_invites(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room_id): Path<Uuid>,
    Json(req): Json<SendRoomInvitesRequest>,
) -> Result<Json<Vec<InviteResultItem>>, (StatusCode, Json<ApiMessage>)> {
    let (teacher_name, halaqah_name, teacher_locale) =
        authorize_room_invites(&state.db, &auth, room_id).await?;

    let locale = normalize_invite_locale(req.locale.as_deref(), &teacher_locale);
    let auto_approve = req.auto_approve;

    // AF-019 (S6): the distinct valid addresses, checked against both caps
    // before anything is sent.
    let mut seen = std::collections::HashSet::new();
    let mut emails = Vec::new();
    for raw in &req.emails {
        let email = raw.trim().to_lowercase();
        if email.is_empty() || !is_valid_email(&email) {
            continue;
        }
        if seen.insert(email.clone()) {
            emails.push(email);
        }
    }
    if emails.len() > crate::invite_quota::INVITES_PER_REQUEST {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "يمكن دعوة ٣٠ بريدًا في المرة الواحدة على الأكثر",
                code: "too_many_invites",
            }),
        ));
    }
    check_invite_quota(&state, auth.id, emails.len() as i64).await?;

    let mut results = Vec::new();

    for email in emails {

        revoke_active_invites_for_email(&state.db, room_id, &email)
            .await
            .map_err(|_| server_error())?;

        let link = insert_invite_link(&state.db, room_id, auth.id, &email, auto_approve)
            .await
            .map_err(|_| server_error())?;

        let url = share_url(&state.config, &link.token);
        if enqueue_halaqah_invite_email(&state, &email, &locale, &teacher_name, &halaqah_name, &url)
            .await
        {
            state.invite_mail.record_sent();
        }

        results.push(InviteResultItem {
            id: link.id,
            email,
            share_url: url,
            status: "created",
        });
    }

    Ok(Json(results))
}

pub async fn resend_invite(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(link_id): Path<Uuid>,
) -> Result<Json<ApiMessage>, (StatusCode, Json<ApiMessage>)> {
    let link: Option<ShareLink> = sqlx::query_as(&format!(
        "SELECT {LINK_COLS} FROM share_links WHERE id = $1 AND target_type = 'invite'"
    ))
    .bind(link_id)
    .fetch_optional(&state.db)
    .await
    .map_err(|_| server_error())?;

    let Some(link) = link else {
        return Err((
            StatusCode::NOT_FOUND,
            Json(ApiMessage {
                message: "غير موجود",
                code: "not_found",
            }),
        ));
    };

    let Some(room_id) = link.target_id else {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "الرابط غير صالح",
                code: "invalid_link",
            }),
        ));
    };

    let (teacher_name, halaqah_name, teacher_locale) =
        authorize_room_invites(&state.db, &auth, room_id).await?;

    let email = link
        .email_bound
        .as_deref()
        .map(str::trim)
        .filter(|e| !e.is_empty());

    let Some(email) = email else {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "الرابط غير صالح",
                code: "invalid_link",
            }),
        ));
    };

    if link.revoked_at.is_some() {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "الرابط غير صالح",
                code: "invalid_link",
            }),
        ));
    }

    if link.expires_at.is_some_and(|exp| exp <= Utc::now()) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "الرابط غير صالح",
                code: "invalid_link",
            }),
        ));
    }

    if link.max_uses.is_some_and(|max| link.use_count >= max) {
        return Err((
            StatusCode::BAD_REQUEST,
            Json(ApiMessage {
                message: "الرابط غير صالح",
                code: "invalid_link",
            }),
        ));
    }

    check_invite_quota(&state, auth.id, 1).await?;

    let locale = normalize_invite_locale(None, &teacher_locale);
    let url = share_url(&state.config, &link.token);
    if enqueue_halaqah_invite_email(&state, email, &locale, &teacher_name, &halaqah_name, &url)
        .await
    {
        state.invite_mail.record_resend(auth.id);
    }

    Ok(Json(ApiMessage {
        message: "تم إعادة الإرسال",
        code: "resent",
    }))
}

async fn fetch_halaqah_teaser(
    db: &sqlx::PgPool,
    room_id: Uuid,
) -> Result<Option<HalaqahTeaserRow>, sqlx::Error> {
    sqlx::query_as::<_, HalaqahTeaserRow>(
        "SELECT r.name, u.name AS teacher_name, r.riwaya, r.halaqah_type::text AS halaqah_type, r.is_public, \
         r.enrollment_open, r.requires_approval, r.max_students, r.description, \
         (SELECT COUNT(*)::bigint FROM enrollments e \
          WHERE e.room_id = r.id AND e.status = 'approved') AS enrolled_count \
         FROM rooms r \
         INNER JOIN users u ON u.id = r.teacher_id \
         WHERE r.id = $1",
    )
    .bind(room_id)
    .fetch_optional(db)
    .await
}

async fn fetch_session_teaser(
    db: &sqlx::PgPool,
    session_id: Uuid,
) -> Result<Option<SessionTeaserRow>, sqlx::Error> {
    sqlx::query_as::<_, SessionTeaserRow>(
        "SELECT s.title, s.scheduled_at, s.duration_minutes, s.status::text AS status, \
         r.name AS room_name, u.name AS teacher_name, r.timezone \
         FROM sessions s \
         INNER JOIN rooms r ON r.id = s.room_id \
         INNER JOIN users u ON u.id = r.teacher_id \
         WHERE s.id = $1",
    )
    .bind(session_id)
    .fetch_optional(db)
    .await
}

fn halaqah_teaser_from_row(row: HalaqahTeaserRow) -> (HalaqahTeaser, Option<String>) {
    let teaser = HalaqahTeaser {
        name: row.name,
        teacher_name: row.teacher_name,
        riwaya: row.riwaya,
        halaqah_type: row.halaqah_type,
        is_public: row.is_public,
        enrollment_open: row.enrollment_open,
        requires_approval: row.requires_approval,
        max_students: row.max_students,
        enrolled_count: row.enrolled_count,
    };
    (teaser, row.description)
}

fn teaser_to_public(payload: &TeaserPayload) -> PublicShareResponse {
    match payload {
        TeaserPayload::Halaqah { teaser, .. } => PublicShareResponse::Halaqah(teaser.clone()),
        TeaserPayload::Invite { teaser, .. } => PublicShareResponse::Invite(teaser.clone()),
        TeaserPayload::Session { teaser } => PublicShareResponse::Session(teaser.clone()),
        TeaserPayload::Instance { teaser } => PublicShareResponse::Instance(InstanceTeaser {
            app_name: teaser.app_name,
            tagline: teaser.tagline,
        }),
    }
}

async fn load_teaser_for_link(
    state: &AppState,
    link: &ShareLink,
) -> Result<TeaserPayload, ShareError> {
    match link.target_type.as_str() {
        "halaqah" => {
            let Some(room_id) = link.target_id else {
                return Err(ShareError::InvalidLink);
            };
            let Some(row) = fetch_halaqah_teaser(&state.db, room_id)
                .await
                .map_err(ShareError::Db)?
            else {
                return Err(ShareError::InvalidLink);
            };
            let (teaser, description) = halaqah_teaser_from_row(row);
            Ok(TeaserPayload::Halaqah {
                teaser,
                description,
            })
        }
        "invite" => {
            let Some(room_id) = link.target_id else {
                return Err(ShareError::InvalidLink);
            };
            let Some(row) = fetch_halaqah_teaser(&state.db, room_id)
                .await
                .map_err(ShareError::Db)?
            else {
                return Err(ShareError::InvalidLink);
            };
            let (base, description) = halaqah_teaser_from_row(row);
            Ok(TeaserPayload::Invite {
                teaser: InviteTeaser {
                    name: base.name,
                    teacher_name: base.teacher_name,
                    riwaya: base.riwaya,
                    halaqah_type: base.halaqah_type,
                    is_public: base.is_public,
                    enrollment_open: base.enrollment_open,
                    requires_approval: base.requires_approval,
                    max_students: base.max_students,
                    enrolled_count: base.enrolled_count,
                    auto_approve: link.auto_approve,
                },
                description,
            })
        }
        "session" => {
            let Some(session_id) = link.target_id else {
                return Err(ShareError::InvalidLink);
            };
            let Some(row) = fetch_session_teaser(&state.db, session_id)
                .await
                .map_err(ShareError::Db)?
            else {
                return Err(ShareError::InvalidLink);
            };
            Ok(TeaserPayload::Session {
                teaser: SessionTeaser {
                    title: row.title,
                    scheduled_at: row.scheduled_at,
                    duration_minutes: row.duration_minutes,
                    status: row.status,
                    room_name: row.room_name,
                    teacher_name: row.teacher_name,
                    timezone: row.timezone,
                },
            })
        }
        "instance" => Ok(TeaserPayload::Instance {
            teaser: InstanceTeaser {
                app_name: INSTANCE_APP_NAME,
                tagline: INSTANCE_TAGLINE,
            },
        }),
        _ => Err(ShareError::InvalidLink),
    }
}

async fn fetch_valid_share_link(
    state: &AppState,
    token: &str,
) -> Result<ShareLink, ShareError> {
    let token = token.trim();
    sqlx::query_as(&format!(
        "SELECT {LINK_COLS} FROM share_links \
         WHERE token = $1 \
         AND revoked_at IS NULL \
         AND (expires_at IS NULL OR expires_at > NOW()) \
         AND (max_uses IS NULL OR use_count < max_uses)"
    ))
    .bind(token)
    .fetch_optional(&state.db)
    .await
    .map_err(ShareError::Db)?
    .ok_or(ShareError::InvalidLink)
}

async fn enrollment_status_for_student(
    db: &sqlx::PgPool,
    room_id: Uuid,
    student_id: Uuid,
) -> Result<Option<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT status FROM enrollments WHERE room_id = $1 AND student_id = $2",
    )
    .bind(room_id)
    .bind(student_id)
    .fetch_optional(db)
    .await
}

pub async fn accept_share(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(token): Path<String>,
) -> Result<Json<AcceptShareResponse>, (StatusCode, Json<ApiMessage>)> {
    let invalid = || {
        (
            StatusCode::NOT_FOUND,
            Json(ApiMessage {
                message: "الرابط غير صالح",
                code: "invalid_link",
            }),
        )
    };

    let link = fetch_valid_share_link(&state, &token)
        .await
        .map_err(|e| match e {
            ShareError::InvalidLink => invalid(),
            ShareError::Db(_) => server_error(),
        })?;

    if let Some(bound) = link.email_bound.as_deref() {
        let bound = bound.trim().to_lowercase();
        let caller = auth.email.trim().to_lowercase();
        if !bound.is_empty() && bound != caller {
            return Err((
                StatusCode::FORBIDDEN,
                Json(ApiMessage {
                    message: "هذا الرابط مخصّص لحساب آخر",
                    code: "wrong_account",
                }),
            ));
        }
    }

    let mut enrollment_status: Option<String> = None;
    let mut joined = false;

    match link.target_type.as_str() {
        "halaqah" | "invite" => {
            let Some(room_id) = link.target_id else {
                return Err(invalid());
            };

            let room_teacher: Option<Uuid> = sqlx::query_scalar("SELECT teacher_id FROM rooms WHERE id = $1")
                .bind(room_id)
                .fetch_optional(&state.db)
                .await
                .map_err(|_| server_error())?;
            let Some(room_teacher) = room_teacher else {
                return Err(invalid());
            };

            if auth.can(Permission::RoomJoin) {
                // AF-024: no subscribing while the university e-mail check is pending.
                crate::api::handlers::university_email::refuse_if_pending(&state, &auth, room_id)
                    .await
                    .map_err(|g| (g.status, Json(ApiMessage { message: g.message, code: g.code })))?;
                let enrollment_open: Option<bool> = sqlx::query_scalar(
                    "SELECT enrollment_open FROM rooms WHERE id = $1",
                )
                .bind(room_id)
                .fetch_optional(&state.db)
                .await
                .map_err(|_| server_error())?;

                if enrollment_open == Some(true) {
                    let force_approved =
                        link.target_type == "invite" && link.auto_approve;
                    let mut tx = state.db.begin().await.map_err(|_| server_error())?;
                    match enroll_student(&mut tx, &state.config, room_id, auth.id, force_approved, "share_link").await {
                        Ok(EnrollOutcome::Created { status }) => {
                            tx.commit().await.map_err(|_| server_error())?;
                            joined = true;
                            enrollment_status = Some(status.clone());
                            if status == "pending" {
                                notify_pending_enrollment_request(&state, room_id, auth.id).await;
                            }
                            crate::services::product_events::track(
                                &state.db,
                                "student_joined_via_link",
                                Some(auth.id),
                                Some(auth.role.key()),
                                serde_json::json!({ "room_id": room_id }),
                            )
                            .await;
                            if status == "approved" {
                                crate::services::product_events::track(
                                    &state.db,
                                    "student_enrolled",
                                    Some(auth.id),
                                    Some(auth.role.key()),
                                    serde_json::json!({
                                        "room_id": room_id,
                                        "via": "share_link",
                                    }),
                                )
                                .await;
                            }
                        }
                        Ok(EnrollOutcome::AlreadyEnrolled { status }) => {
                            let _ = tx.rollback().await;
                            enrollment_status = Some(status);
                        }
                        Err(e) => {
                            let _ = tx.rollback().await;
                            return Err(match e {
                                EnrollStudentError::NotFound => invalid(),
                                EnrollStudentError::RoomNotAvailable => (
                                    StatusCode::FORBIDDEN,
                                    Json(ApiMessage {
                                        message: "الغرفة غير متاحة",
                                        code: "room_not_available",
                                    }),
                                ),
                                EnrollStudentError::EnrollmentClosed => (
                                    StatusCode::BAD_REQUEST,
                                    Json(ApiMessage {
                                        message: "التسجيل مغلق",
                                        code: "enrollment_closed",
                                    }),
                                ),
                                EnrollStudentError::RoomFull => (
                                    StatusCode::BAD_REQUEST,
                                    Json(ApiMessage {
                                        message: "الغرفة ممتلئة",
                                        code: "room_full",
                                    }),
                                ),
                                EnrollStudentError::Course(r) => {
                                    let (status, Json(m)) = super::enrollments::seat_message(&r);
                                    (status, Json(ApiMessage { message: m.message, code: m.code }))
                                }
                                EnrollStudentError::Db(_) => server_error(),
                            });
                        }
                    }
                } else {
                    enrollment_status = enrollment_status_for_student(&state.db, room_id, auth.id)
                        .await
                        .map_err(|_| server_error())?;
                }
            }

            if joined {
                sqlx::query(
                    "UPDATE share_links SET join_count = join_count + 1 WHERE token = $1",
                )
                .bind(&link.token)
                .execute(&state.db)
                .await
                .map_err(|_| server_error())?;
            }

            let live_session_id: Option<Uuid> = sqlx::query_scalar(
                "SELECT id FROM sessions \
                 WHERE room_id = $1 AND status::text = 'in_progress' \
                 ORDER BY scheduled_at DESC \
                 LIMIT 1",
            )
            .bind(room_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|_| server_error())?;

            // AF-019 phase 5: who listens (the admin; a supervisor in her
            // teacher's halaqah) goes to the live page, like an approved
            // student.
            let can_enter_live = live_session_id.is_some()
                && (enrollment_status.as_deref() == Some("approved")
                    || authz::observes(&state.db, auth.actor(), room_teacher)
                        .await
                        .map_err(|_| server_error())?);

            let (route, session_id) = if can_enter_live {
                let sid = live_session_id.unwrap();
                (format!("/sessions/{sid}/live"), Some(sid))
            } else {
                (format!("/rooms/{room_id}"), None)
            };

            Ok(Json(AcceptShareResponse {
                target_type: link.target_type,
                target_id: Some(room_id),
                route,
                enrollment_status,
                joined,
                session_id,
            }))
        }
        "session" => {
            let Some(session_id) = link.target_id else {
                return Err(invalid());
            };

            #[derive(FromRow)]
            struct SessionAcceptRow {
                room_id: Uuid,
                status: String,
                teacher_id: Uuid,
            }

            let Some(row) = sqlx::query_as::<_, SessionAcceptRow>(
                "SELECT s.room_id, s.status::text AS status, r.teacher_id \
                 FROM sessions s \
                 INNER JOIN rooms r ON r.id = s.room_id \
                 WHERE s.id = $1",
            )
            .bind(session_id)
            .fetch_optional(&state.db)
            .await
            .map_err(|_| server_error())?
            else {
                return Err(invalid());
            };

            if auth.can(Permission::RoomJoin) {
                // AF-024: no subscribing while the university e-mail check is pending.
                crate::api::handlers::university_email::refuse_if_pending(&state, &auth, row.room_id)
                    .await
                    .map_err(|g| (g.status, Json(ApiMessage { message: g.message, code: g.code })))?;
                let enrollment_open: Option<bool> = sqlx::query_scalar(
                    "SELECT enrollment_open FROM rooms WHERE id = $1",
                )
                .bind(row.room_id)
                .fetch_optional(&state.db)
                .await
                .map_err(|_| server_error())?;

                if enrollment_open == Some(true) {
                    let mut tx = state.db.begin().await.map_err(|_| server_error())?;
                    match enroll_student(&mut tx, &state.config, row.room_id, auth.id, false, "share_link").await {
                        Ok(EnrollOutcome::Created { status }) => {
                            tx.commit().await.map_err(|_| server_error())?;
                            joined = true;
                            enrollment_status = Some(status.clone());
                            if status == "pending" {
                                notify_pending_enrollment_request(&state, row.room_id, auth.id).await;
                            }
                            crate::services::product_events::track(
                                &state.db,
                                "student_joined_via_link",
                                Some(auth.id),
                                Some(auth.role.key()),
                                serde_json::json!({ "room_id": row.room_id }),
                            )
                            .await;
                            if status == "approved" {
                                crate::services::product_events::track(
                                    &state.db,
                                    "student_enrolled",
                                    Some(auth.id),
                                    Some(auth.role.key()),
                                    serde_json::json!({
                                        "room_id": row.room_id,
                                        "via": "share_link",
                                    }),
                                )
                                .await;
                            }
                        }
                        Ok(EnrollOutcome::AlreadyEnrolled { status }) => {
                            let _ = tx.rollback().await;
                            enrollment_status = Some(status);
                        }
                        Err(e) => {
                            let _ = tx.rollback().await;
                            return Err(match e {
                                EnrollStudentError::NotFound => invalid(),
                                EnrollStudentError::RoomNotAvailable => (
                                    StatusCode::FORBIDDEN,
                                    Json(ApiMessage {
                                        message: "الغرفة غير متاحة",
                                        code: "room_not_available",
                                    }),
                                ),
                                EnrollStudentError::EnrollmentClosed => (
                                    StatusCode::BAD_REQUEST,
                                    Json(ApiMessage {
                                        message: "التسجيل مغلق",
                                        code: "enrollment_closed",
                                    }),
                                ),
                                EnrollStudentError::RoomFull => (
                                    StatusCode::BAD_REQUEST,
                                    Json(ApiMessage {
                                        message: "الغرفة ممتلئة",
                                        code: "room_full",
                                    }),
                                ),
                                EnrollStudentError::Course(r) => {
                                    let (status, Json(m)) = super::enrollments::seat_message(&r);
                                    (status, Json(ApiMessage { message: m.message, code: m.code }))
                                }
                                EnrollStudentError::Db(_) => server_error(),
                            });
                        }
                    }
                } else {
                    enrollment_status = enrollment_status_for_student(&state.db, row.room_id, auth.id)
                        .await
                        .map_err(|_| server_error())?;
                }
            }

            if joined {
                sqlx::query(
                    "UPDATE share_links SET join_count = join_count + 1 WHERE token = $1",
                )
                .bind(&link.token)
                .execute(&state.db)
                .await
                .map_err(|_| server_error())?;
            }

            let can_enter_live = row.status == "in_progress"
                && (auth.id == row.teacher_id
                    || enrollment_status.as_deref() == Some("approved")
                    || authz::observes(&state.db, auth.actor(), row.teacher_id)
                        .await
                        .map_err(|_| server_error())?);

            let route = if can_enter_live {
                format!("/sessions/{session_id}/live")
            } else {
                format!("/sessions/{session_id}")
            };

            Ok(Json(AcceptShareResponse {
                target_type: link.target_type,
                target_id: Some(session_id),
                route,
                enrollment_status,
                joined,
                session_id: if can_enter_live { Some(session_id) } else { None },
            }))
        }
        "instance" => Ok(Json(AcceptShareResponse {
            target_type: link.target_type,
            target_id: None,
            route: "/".to_string(),
            enrollment_status: None,
            joined: false,
            session_id: None,
        })),
        _ => Err(invalid()),
    }
}

pub async fn resolve_share(
    state: &AppState,
    token: &str,
    count_open: bool,
) -> Result<TeaserPayload, ShareError> {
    let token = token.trim();

    let link: Option<ShareLink> = if count_open {
        sqlx::query_as(&format!(
            "UPDATE share_links SET use_count = use_count + 1 \
             WHERE token = $1 \
             AND revoked_at IS NULL \
             AND (expires_at IS NULL OR expires_at > NOW()) \
             AND (max_uses IS NULL OR use_count < max_uses) \
             RETURNING {LINK_COLS}"
        ))
        .bind(token)
        .fetch_optional(&state.db)
        .await
        .map_err(ShareError::Db)?
    } else {
        sqlx::query_as(&format!(
            "SELECT {LINK_COLS} FROM share_links \
             WHERE token = $1 \
             AND revoked_at IS NULL \
             AND (expires_at IS NULL OR expires_at > NOW()) \
             AND (max_uses IS NULL OR use_count < max_uses)"
        ))
        .bind(token)
        .fetch_optional(&state.db)
        .await
        .map_err(ShareError::Db)?
    };

    let Some(link) = link else {
        return Err(ShareError::InvalidLink);
    };

    load_teaser_for_link(state, &link).await
}

pub async fn share_ics(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<axum::response::Response, StatusCode> {
    let link = fetch_valid_share_link(&state, &token)
        .await
        .map_err(|_| StatusCode::NOT_FOUND)?;

    if link.target_type != "session" {
        return Err(StatusCode::NOT_FOUND);
    }

    let session_id = link.target_id.ok_or(StatusCode::NOT_FOUND)?;

    let Some(row) = fetch_session_teaser(&state.db, session_id)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?
    else {
        return Err(StatusCode::NOT_FOUND);
    };

    let base = state.config.public_base_url.trim_end_matches('/');
    let token_trimmed = token.trim();
    let join_url = format!("{base}/s/{token_trimmed}");

    let body = build_session_ics(&SessionIcsInput {
        session_id,
        title: row.title,
        room_name: row.room_name,
        teacher_name: row.teacher_name,
        scheduled_at: row.scheduled_at,
        duration_minutes: row.duration_minutes,
        join_url,
        // Public share link (plan 7.2 row 10): the share page only; never a
        // Meet address, nor the join link.
        note: None,
    });

    Ok(ics_calendar_response(body))
}

pub async fn resolve_public(
    State(state): State<AppState>,
    Path(token): Path<String>,
) -> Result<Json<PublicShareResponse>, (StatusCode, Json<ApiMessage>)> {
    let payload = resolve_share(&state, &token, true)
        .await
        .map_err(|e| match e {
            ShareError::InvalidLink => (
                StatusCode::NOT_FOUND,
                Json(ApiMessage {
                    message: "الرابط غير صالح",
                    code: "invalid_link",
                }),
            ),
            ShareError::Db(_) => server_error(),
        })?;

    Ok(Json(teaser_to_public(&payload)))
}

#[cfg(test)]
mod share_teaser_tests {
    use super::HalaqahTeaserRow;
    use sqlx::PgPool;
    use uuid::Uuid;

    async fn test_pool() -> PgPool {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".env");
        dotenvy::from_path_override(&path).ok();
        let url = std::env::var("DATABASE_URL").expect("DATABASE_URL");
        PgPool::connect(&url).await.expect("db connect")
    }

    #[tokio::test]
    #[ignore = "needs the upstream author's local database fixtures (room 3b711707-…)"]
    async fn halaqah_teaser_row_decodes_from_db() {
        let pool = test_pool().await;
        let room_id = Uuid::parse_str("3b711707-58fa-4617-9690-bcc06baf37b9").unwrap();

        let row = sqlx::query_as::<_, HalaqahTeaserRow>(
            "SELECT r.name, u.name AS teacher_name, r.riwaya, r.halaqah_type::text AS halaqah_type, r.is_public, \
             r.enrollment_open, r.requires_approval, r.max_students, r.description, \
             (SELECT COUNT(*)::bigint FROM enrollments e \
              WHERE e.room_id = r.id AND e.status = 'approved') AS enrolled_count \
             FROM rooms r \
             INNER JOIN users u ON u.id = r.teacher_id \
             WHERE r.id = $1",
        )
        .bind(room_id)
        .fetch_optional(&pool)
        .await
        .expect("query should succeed");

        assert!(row.is_some(), "expected halaqah teaser row for test room");
        let row = row.unwrap();
        assert_eq!(row.name, "3rd");
        assert_eq!(row.halaqah_type, "hifz");
    }

    #[tokio::test]
    #[ignore = "needs the upstream author's local database fixtures (share token uMy3o36…)"]
    async fn share_link_returning_decodes_for_halaqah_token() {
        use crate::models::share_link::ShareLink;

        let pool = test_pool().await;
        const LINK_COLS: &str = "id, token, target_type, target_id, created_by, auto_approve, \
             email_bound, expires_at, max_uses, use_count, join_count, revoked_at, created_at";

        let link = sqlx::query_as::<_, ShareLink>(&format!(
            "SELECT {LINK_COLS} FROM share_links WHERE token = $1"
        ))
        .bind("uMy3o36izzcztl9kU3Ugj56J")
        .fetch_optional(&pool)
        .await
        .expect("share link query should succeed");

        assert!(link.is_some(), "expected share link row");
        assert_eq!(link.unwrap().target_type, "halaqah");
    }
}
