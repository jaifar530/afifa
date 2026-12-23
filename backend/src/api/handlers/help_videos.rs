// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-042: help videos («فيديوهات الشرح»).
//!
//! - `GET /api/help/videos` (signed in, also before the profile steps are
//!   done): the published videos at or below her role's rank, each with
//!   `watched` and `screens`. Rows above her rank are never sent.
//! - `GET /api/help/videos/public` (no sign-in): published `public` rows.
//! - `PUT` / `DELETE /api/help/videos/{id}/watched` (signed in): her own mark;
//!   `404` for a row she may not see (above her rank, hidden, no file or
//!   unknown alike), so the answer says nothing about rows she cannot see.
//! - `GET /api/help/videos/{id}/media` (signed in) and
//!   `GET /api/help/videos/public/{id}/media` (no sign-in, `public` rows):
//!   short-lived signed links to the video and its Arabic subtitles
//!   (`{video, captions, expires_at}`; `captions` null without a `.vtt`);
//!   `404` as above, also when the video file is not on the server.
//! - `GET /api/help/media/{id}/{video|captions}?u=&e=&s=`: the file itself,
//!   with HTTP range requests (seeking on phones). The video element cannot
//!   send the session header, so the signed link stands in for it: `403`
//!   for a missing, wrong or expired signature, `404` when the user named
//!   in the link may not see the video now (role changed, row hidden) or
//!   the file is gone.
//! - `GET /api/admin/help-videos/{id}/media` (`operations_settings`): the
//!   same links for any row with a file, hidden ones too (the editors'
//!   preview); an editor's link reaches hidden rows while she is one.
//! - `GET` / `POST /api/admin/help-videos`, `PUT` / `DELETE
//!   /api/admin/help-videos/{id}`, `POST /api/admin/help-videos/import`
//!   (`operations_settings`; `403` otherwise). A row that is or becomes
//!   `public` also needs `app_settings` (`403 public_requires_admin`).
//!   Errors: `{"error": code}`; the import adds `"code"` and `"index"` of the
//!   refused entry. Each write leaves one `help_video_changed` audit row.
//! - AF-066: `GET /api/admin/help-videos/watchers` (`operations_settings`):
//!   who watched which video, per account that teaches, supervises or runs
//!   the platform (never a طالبة), counting only the published videos she may
//!   see. `{videos, people}`; no e-mail.

use axum::{
    body::Body,
    extract::{Path, Query, Request, State},
    http::{header, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use tower::ServiceExt;
use tower_http::services::ServeFile;
use uuid::Uuid;

use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::api::handlers::auth::StatusError;
use crate::api::AppState;
use crate::authz::{Permission, Role, RoleSettings};
use crate::help_videos::{self as hv, media, AdminVideo, HelpVideoError, ImportReport, MediaDir, UserVideo, VideoInput};

fn require_editor(auth: &AuthenticatedUser) -> Result<(), StatusError> {
    Ok(crate::authz::require(auth.actor(), Permission::OperationsSettings)?)
}

/// `public` rows are the super admin's (`app_settings`): setting a row
/// `public`, or changing or deleting one that is.
fn require_public_editor(auth: &AuthenticatedUser) -> Result<(), StatusError> {
    if auth.can(Permission::AppSettings) {
        Ok(())
    } else {
        Err(StatusError::new(StatusCode::FORBIDDEN, hv::ERR_PUBLIC_REQUIRES_ADMIN))
    }
}

fn audited(auth: &AuthenticatedUser, ip: std::net::IpAddr) -> hv::Audited<'_> {
    hv::Audited {
        who: crate::audit::Who::from(auth),
        ip: crate::audit::known_ip(ip),
    }
}

fn db_error(e: sqlx::Error) -> StatusError {
    tracing::error!(error = %e, "help videos query failed");
    StatusCode::INTERNAL_SERVER_ERROR.into()
}

impl From<HelpVideoError> for StatusError {
    fn from(e: HelpVideoError) -> Self {
        match e {
            HelpVideoError::NotFound => StatusCode::NOT_FOUND.into(),
            HelpVideoError::Conflict(code) => StatusError::new(StatusCode::CONFLICT, code),
            HelpVideoError::Db(err) => db_error(err),
        }
    }
}

fn rank(auth: &AuthenticatedUser) -> i32 {
    crate::authz::help_video_rank(auth.role)
}

/// `GET /api/help/videos`.
pub async fn list_mine(State(state): State<AppState>, auth: AuthenticatedUser) -> Result<Json<Vec<UserVideo>>, StatusError> {
    hv::list_for_rank(&state.db, &MediaDir::from_config(&state.config), rank(&auth), Some(auth.id), false)
        .await
        .map(Json)
        .map_err(db_error)
}

/// `GET /api/help/videos/public` (no sign-in).
pub async fn list_public(State(state): State<AppState>) -> Result<Json<Vec<UserVideo>>, StatusError> {
    hv::list_for_rank(&state.db, &MediaDir::from_config(&state.config), 0, None, true)
        .await
        .map(Json)
        .map_err(db_error)
}

async fn mark(state: &AppState, auth: &AuthenticatedUser, id: Uuid, watched: bool) -> Result<StatusCode, StatusError> {
    if hv::visible_to(&state.db, id, rank(auth)).await.map_err(db_error)?.is_none() {
        return Err(StatusCode::NOT_FOUND.into());
    }
    hv::set_watched(&state.db, auth.id, id, watched).await.map_err(db_error)?;
    Ok(StatusCode::NO_CONTENT)
}

/// `PUT /api/help/videos/{id}/watched` → `204`.
pub async fn set_watched(State(state): State<AppState>, auth: AuthenticatedUser, Path(id): Path<Uuid>) -> Result<StatusCode, StatusError> {
    mark(&state, &auth, id, true).await
}

/// `DELETE /api/help/videos/{id}/watched` → `204`.
pub async fn clear_watched(State(state): State<AppState>, auth: AuthenticatedUser, Path(id): Path<Uuid>) -> Result<StatusCode, StatusError> {
    mark(&state, &auth, id, false).await
}

/// Signed links for the video file `key` (None: answered as not found).
async fn links(state: &AppState, id: Uuid, key: Option<String>, user: Option<Uuid>) -> Result<Json<Value>, StatusError> {
    let key = key.ok_or(StatusError::from(StatusCode::NOT_FOUND))?;
    let dir = MediaDir::from_config(&state.config);
    if !dir.has_video(&key).await {
        return Err(StatusCode::NOT_FOUND.into());
    }
    let expires = chrono::Utc::now().timestamp() + media::TTL_SECONDS;
    let secret = &state.config.jwt_secret;
    let captions = dir
        .has_captions(&key)
        .await
        .then(|| media::link(secret, id, media::Kind::Captions, user, expires));
    Ok(Json(json!({
        "video": media::link(secret, id, media::Kind::Video, user, expires),
        "captions": captions,
        "expires_at": chrono::DateTime::from_timestamp(expires, 0),
    })))
}

/// `GET /api/help/videos/{id}/media`.
pub async fn media_links(State(state): State<AppState>, auth: AuthenticatedUser, Path(id): Path<Uuid>) -> Result<Json<Value>, StatusError> {
    let key = hv::visible_to(&state.db, id, rank(&auth)).await.map_err(db_error)?;
    links(&state, id, key, Some(auth.id)).await
}

/// `GET /api/admin/help-videos/{id}/media`: the editors' preview, hidden
/// rows included.
pub async fn admin_media_links(State(state): State<AppState>, auth: AuthenticatedUser, Path(id): Path<Uuid>) -> Result<Json<Value>, StatusError> {
    require_editor(&auth)?;
    let key = hv::file_key_of(&state.db, id).await.map_err(db_error)?;
    links(&state, id, key, Some(auth.id)).await
}

/// `GET /api/help/videos/public/{id}/media` (no sign-in; `public` rows only).
pub async fn public_media_links(State(state): State<AppState>, Path(id): Path<Uuid>) -> Result<Json<Value>, StatusError> {
    let key = hv::visible_to(&state.db, id, 0).await.map_err(db_error)?;
    links(&state, id, key, None).await
}

#[derive(Debug, Deserialize)]
pub struct MediaQuery {
    u: Option<Uuid>,
    e: Option<i64>,
    s: Option<String>,
}

/// `GET /api/help/media/{id}/{kind}`: the file, after the signature, the
/// expiry and the user's current right to the video are checked.
pub async fn stream(
    State(state): State<AppState>,
    Path((id, kind)): Path<(Uuid, String)>,
    Query(q): Query<MediaQuery>,
    req: Request,
) -> Result<Response, StatusError> {
    let kind = media::Kind::parse(&kind).ok_or(StatusError::from(StatusCode::NOT_FOUND))?;
    let (Some(expires), Some(sig)) = (q.e, q.s.as_deref()) else {
        return Err(StatusCode::FORBIDDEN.into());
    };
    if !media::verify(&state.config.jwt_secret, id, kind, q.u, expires, sig, chrono::Utc::now().timestamp()) {
        return Err(StatusCode::FORBIDDEN.into());
    }
    // Her role now, as the session extractor reads it (not the link's): her
    // rank, or for a catalogue editor any row (the preview of hidden ones).
    let key = match q.u {
        None => hv::visible_to(&state.db, id, 0).await.map_err(db_error)?,
        Some(user) => {
            let role: Option<String> = sqlx::query_scalar("SELECT role::text FROM users WHERE id = $1")
                .bind(user)
                .fetch_optional(&state.db)
                .await
                .map_err(db_error)?;
            let Some(role) = role.as_deref().and_then(Role::parse) else {
                return Err(StatusCode::NOT_FOUND.into());
            };
            let settings = RoleSettings::for_role(&state.db, role).await.map_err(db_error)?;
            if crate::authz::allows(role, Permission::OperationsSettings, &settings) {
                hv::file_key_of(&state.db, id).await.map_err(db_error)?
            } else {
                hv::visible_to(&state.db, id, crate::authz::help_video_rank(role)).await.map_err(db_error)?
            }
        }
    };
    let key = key.ok_or(StatusError::from(StatusCode::NOT_FOUND))?;
    let dir = MediaDir::from_config(&state.config);
    let path = match kind {
        media::Kind::Video => dir.video_path(&key),
        media::Kind::Captions => dir.captions_path(&key),
    }
    .ok_or(StatusError::from(StatusCode::NOT_FOUND))?;
    if !tokio::fs::metadata(&path).await.map(|m| m.is_file()).unwrap_or(false) {
        return Err(StatusCode::NOT_FOUND.into());
    }
    // ServeFile answers Range / If-Range / HEAD (206 with Content-Range).
    let res = ServeFile::new(&path).oneshot(req).await.unwrap_or_else(|never| match never {});
    let mut res = res.map(Body::new);
    let headers = res.headers_mut();
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, max-age=7200"));
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    if kind == media::Kind::Captions && res.status().is_success() {
        res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("text/vtt; charset=utf-8"));
    }
    Ok(res)
}

/// AF-066: `GET /api/admin/help-videos/watchers` (`operations_settings`):
/// «من شاهدت ماذا», see [`hv::watchers`].
pub async fn watchers(State(state): State<AppState>, auth: AuthenticatedUser) -> Result<Json<hv::Watchers>, StatusError> {
    require_editor(&auth)?;
    hv::watchers(&state.db, &MediaDir::from_config(&state.config)).await.map(Json).map_err(db_error)
}

/// `GET /api/admin/help-videos`: every row with its screens and watched count.
pub async fn list_admin(State(state): State<AppState>, auth: AuthenticatedUser) -> Result<Json<Vec<AdminVideo>>, StatusError> {
    require_editor(&auth)?;
    let mut rows = hv::list_admin(&state.db).await.map_err(db_error)?;
    MediaDir::from_config(&state.config).mark(&mut rows).await;
    Ok(Json(rows))
}

fn parse(body: &Map<String, Value>) -> Result<VideoInput, StatusError> {
    hv::validate(body, false).map_err(|hv::Invalid(code)| StatusError::new(StatusCode::BAD_REQUEST, code))
}

/// `POST /api/admin/help-videos` → `201`.
pub async fn create(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Json(body): Json<Map<String, Value>>,
) -> Result<(StatusCode, Json<AdminVideo>), StatusError> {
    require_editor(&auth)?;
    let input = parse(&body)?;
    if input.audience == "public" {
        require_public_editor(&auth)?;
    }
    let mut row = hv::create(&state.db, &input, auth.id, audited(&auth, ip)).await?;
    MediaDir::from_config(&state.config).mark(std::slice::from_mut(&mut row)).await;
    tracing::info!(by = %auth.id, code = %row.code, "help video added");
    Ok((StatusCode::CREATED, Json(row)))
}

/// `PUT /api/admin/help-videos/{id}`: the whole row, screens included.
pub async fn update(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<Uuid>,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<AdminVideo>, StatusError> {
    require_editor(&auth)?;
    let input = parse(&body)?;
    let stored = hv::stored_audience(&state.db, id).await.map_err(db_error)?.ok_or(StatusError::from(StatusCode::NOT_FOUND))?;
    if stored == "public" || input.audience == "public" {
        require_public_editor(&auth)?;
    }
    let mut row = hv::update(&state.db, id, &input, auth.id, audited(&auth, ip)).await?;
    MediaDir::from_config(&state.config).mark(std::slice::from_mut(&mut row)).await;
    tracing::info!(by = %auth.id, code = %row.code, status = %row.status, "help video changed");
    Ok(Json(row))
}

/// `DELETE /api/admin/help-videos/{id}` → `204`.
pub async fn delete(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, StatusError> {
    require_editor(&auth)?;
    let stored = hv::stored_audience(&state.db, id).await.map_err(db_error)?.ok_or(StatusError::from(StatusCode::NOT_FOUND))?;
    if stored == "public" {
        require_public_editor(&auth)?;
    }
    hv::delete(&state.db, id, audited(&auth, ip)).await?;
    tracing::info!(by = %auth.id, id = %id, "help video deleted");
    Ok(StatusCode::NO_CONTENT)
}

fn import_refused(status: StatusCode, error: &str, index: Option<usize>, code: Option<&str>) -> Response {
    (status, Json(json!({ "error": error, "index": index, "code": code }))).into_response()
}

/// `POST /api/admin/help-videos/import`: `{"videos": [...]}` or a bare
/// array, each entry the admin form's shape. Insert or update by code; an
/// entry without a file key is imported hidden, and the report lists the
/// codes whose video file is not on the server. All or nothing: the first
/// refused entry answers `400 {error, index, code}` and nothing is written.
pub async fn import(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Json(body): Json<Value>,
) -> Response {
    if let Err(e) = require_editor(&auth) {
        return e.into_response();
    }
    let items = match &body {
        Value::Array(items) => items,
        Value::Object(obj) => match obj.get("videos") {
            Some(Value::Array(items)) => items,
            _ => return import_refused(StatusCode::BAD_REQUEST, hv::ERR_INVALID_IMPORT, None, None),
        },
        _ => return import_refused(StatusCode::BAD_REQUEST, hv::ERR_INVALID_IMPORT, None, None),
    };
    if items.is_empty() || items.len() > hv::MAX_IMPORT {
        return import_refused(StatusCode::BAD_REQUEST, hv::ERR_INVALID_IMPORT, None, None);
    }
    let mut videos: Vec<VideoInput> = Vec::with_capacity(items.len());
    for (i, item) in items.iter().enumerate() {
        let code = item.get("code").and_then(Value::as_str);
        let Some(obj) = item.as_object() else {
            return import_refused(StatusCode::BAD_REQUEST, hv::ERR_INVALID_IMPORT, Some(i), code);
        };
        match hv::validate(obj, true) {
            Ok(v) => {
                if videos.iter().any(|o| o.code == v.code) {
                    return import_refused(StatusCode::BAD_REQUEST, hv::ERR_DUPLICATE_CODE, Some(i), code);
                }
                videos.push(v);
            }
            Err(hv::Invalid(err)) => return import_refused(StatusCode::BAD_REQUEST, err, Some(i), code),
        }
    }
    // The `public` rule, for new values and for rows stored public.
    if !auth.can(Permission::AppSettings) {
        if let Some((i, v)) = videos.iter().enumerate().find(|(_, v)| v.audience == "public") {
            return import_refused(StatusCode::FORBIDDEN, hv::ERR_PUBLIC_REQUIRES_ADMIN, Some(i), Some(&v.code));
        }
        let codes: Vec<String> = videos.iter().map(|v| v.code.clone()).collect();
        match hv::public_codes(&state.db, &codes).await {
            Ok(public) if !public.is_empty() => {
                let i = videos.iter().position(|v| public.contains(&v.code));
                return import_refused(StatusCode::FORBIDDEN, hv::ERR_PUBLIC_REQUIRES_ADMIN, i, Some(&public[0]));
            }
            Ok(_) => {}
            Err(e) => return db_error(e).into_response(),
        }
    }
    let report: Result<ImportReport, HelpVideoError> = hv::import(&state.db, &videos, auth.id, audited(&auth, ip)).await;
    match report {
        Ok(mut report) => {
            let dir = MediaDir::from_config(&state.config);
            for v in &videos {
                if let Some(key) = &v.file_key {
                    if !dir.has_video(key).await {
                        report.file_missing.push(v.code.clone());
                    }
                }
            }
            tracing::info!(
                by = %auth.id,
                created = report.created.len(),
                updated = report.updated.len(),
                unchanged = report.unchanged.len(),
                "help videos imported"
            );
            Json(report).into_response()
        }
        Err(e) => StatusError::from(e).into_response(),
    }
}
