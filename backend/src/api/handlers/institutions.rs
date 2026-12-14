// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-023: universities, colleges and schools.
//!
//! - `GET /api/institutions` (public): the enabled ones; `?include=<code>` adds
//!   that one even when disabled (a user's own stored value).
//! - `GET/POST /api/admin/institutions`, `PUT/DELETE /api/admin/institutions/{code}`
//!   (`operations_settings`: AF-031, super admins and platform staff; `403`
//!   otherwise). Errors: `{"error": code}`. Each write leaves one
//!   `institution_changed` audit row (target type `institution`).
//! - AF-024: `email_domains` (array) on the admin rows, create and update.

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::api::handlers::auth::StatusError;
use crate::api::AppState;
use crate::institutions::{
    self, AdminInstitution, Institution, InstitutionError, InstitutionPatch, NewInstitution,
    ERR_INVALID_KIND, ERR_INVALID_NAME,
};
use crate::university_email::ERR_INVALID_DOMAIN;

// Managing institutions is an operations setting (AF-031, plan 3.2).
fn require_admin(auth: &AuthenticatedUser) -> Result<(), StatusError> {
    Ok(crate::authz::require(auth.actor(), crate::authz::Permission::OperationsSettings)?)
}

fn audited(auth: &AuthenticatedUser, ip: std::net::IpAddr) -> institutions::Audited<'_> {
    institutions::Audited {
        who: crate::audit::Who::from(auth),
        ip: crate::audit::known_ip(ip),
    }
}

fn bad_request(code: &'static str) -> StatusError {
    StatusError::new(StatusCode::BAD_REQUEST, code)
}

fn server_error() -> StatusError {
    StatusCode::INTERNAL_SERVER_ERROR.into()
}

impl From<InstitutionError> for StatusError {
    fn from(e: InstitutionError) -> Self {
        match e {
            InstitutionError::NotFound => StatusCode::NOT_FOUND.into(),
            InstitutionError::Conflict(code) => StatusError::new(StatusCode::CONFLICT, code),
            InstitutionError::Db(err) => {
                tracing::error!(error = %err, "institutions query failed");
                server_error()
            }
        }
    }
}

/// A text field: absent → `None`, a string → `Some`, anything else → `err`.
fn text_field<'a>(body: &'a Map<String, Value>, key: &str, err: &'static str) -> Result<Option<Option<&'a str>>, StatusError> {
    match body.get(key) {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(None)),
        Some(Value::String(s)) => Ok(Some(Some(s.as_str()))),
        Some(_) => Err(bad_request(err)),
    }
}

fn bool_field(body: &Map<String, Value>, key: &str) -> Result<Option<bool>, StatusError> {
    match body.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(StatusCode::BAD_REQUEST.into()),
    }
}

fn parse_new(body: &Map<String, Value>) -> Result<NewInstitution, StatusError> {
    let name_ar = text_field(body, "name_ar", ERR_INVALID_NAME)?.flatten().unwrap_or("");
    let name_ar = institutions::validate_name_ar(name_ar).map_err(bad_request)?;
    let name_en = text_field(body, "name_en", ERR_INVALID_NAME)?.flatten();
    let name_en = institutions::validate_name_en(name_en).map_err(bad_request)?;
    let kind = text_field(body, "kind", ERR_INVALID_KIND)?.flatten().unwrap_or("");
    let kind = institutions::validate_kind(kind).map_err(bad_request)?;
    let enabled = bool_field(body, "enabled")?.unwrap_or(true);
    let email_domains = domains_field(body)?.unwrap_or_default();
    Ok(NewInstitution { name_ar, name_en, kind, enabled, email_domains })
}

/// Only the keys present change; `name_en` null or "" clears it.
fn parse_patch(body: &Map<String, Value>) -> Result<InstitutionPatch, StatusError> {
    let name_ar = match text_field(body, "name_ar", ERR_INVALID_NAME)? {
        None => None,
        Some(raw) => Some(institutions::validate_name_ar(raw.unwrap_or("")).map_err(bad_request)?),
    };
    let name_en = match text_field(body, "name_en", ERR_INVALID_NAME)? {
        None => None,
        Some(raw) => Some(institutions::validate_name_en(raw).map_err(bad_request)?),
    };
    let kind = match text_field(body, "kind", ERR_INVALID_KIND)? {
        None => None,
        Some(raw) => Some(institutions::validate_kind(raw.unwrap_or("")).map_err(bad_request)?),
    };
    let enabled = bool_field(body, "enabled")?;
    let email_domains = domains_field(body)?;
    Ok(InstitutionPatch { name_ar, name_en, kind, enabled, email_domains })
}

/// AF-024 `email_domains`: absent → `None`; null → empty; an array of
/// strings, each a lowercase domain name without `@` or wildcard
/// (`invalid_domain`), at most ten (`too_many_domains`).
fn domains_field(body: &Map<String, Value>) -> Result<Option<Vec<String>>, StatusError> {
    let raw: Vec<&str> = match body.get("email_domains") {
        None => return Ok(None),
        Some(Value::Null) => Vec::new(),
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| v.as_str().ok_or_else(|| bad_request(ERR_INVALID_DOMAIN)))
            .collect::<Result<_, _>>()?,
        Some(_) => return Err(bad_request(ERR_INVALID_DOMAIN)),
    };
    crate::university_email::validate_domains(&raw).map(Some).map_err(bad_request)
}

#[derive(Deserialize)]
pub struct PublicListQuery {
    #[serde(default)]
    pub include: Option<String>,
}

/// `GET /api/institutions` (no sign-in).
pub async fn list_public(
    State(state): State<AppState>,
    Query(q): Query<PublicListQuery>,
) -> Result<Json<Vec<Institution>>, StatusError> {
    let include = q.include.as_deref().map(str::trim).filter(|s| !s.is_empty());
    institutions::list_public(&state.db, include)
        .await
        .map(Json)
        .map_err(|e| InstitutionError::Db(e).into())
}

/// `GET /api/admin/institutions`: all, with `users_count`.
pub async fn list_admin(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<Vec<AdminInstitution>>, StatusError> {
    require_admin(&auth)?;
    institutions::list_admin(&state.db)
        .await
        .map(Json)
        .map_err(|e| InstitutionError::Db(e).into())
}

/// `POST /api/admin/institutions` `{name_ar, name_en?, kind, enabled?}` → `201`.
pub async fn create(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Json(body): Json<Map<String, Value>>,
) -> Result<(StatusCode, Json<AdminInstitution>), StatusError> {
    require_admin(&auth)?;
    let input = parse_new(&body)?;
    let row = institutions::create(&state.db, &input, auth.id, audited(&auth, ip)).await?;
    tracing::info!(admin = %auth.id, code = %row.code, "institution added");
    Ok((StatusCode::CREATED, Json(row)))
}

/// `PUT /api/admin/institutions/{code}`.
pub async fn update(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path(code): Path<String>,
    Json(body): Json<Map<String, Value>>,
) -> Result<Json<AdminInstitution>, StatusError> {
    require_admin(&auth)?;
    let patch = parse_patch(&body)?;
    let row = institutions::update(&state.db, &code, &patch, auth.id, audited(&auth, ip)).await?;
    tracing::info!(admin = %auth.id, code = %row.code, enabled = row.enabled, "institution changed");
    Ok(Json(row))
}

/// `DELETE /api/admin/institutions/{code}` → `204`.
pub async fn delete(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path(code): Path<String>,
) -> Result<StatusCode, StatusError> {
    require_admin(&auth)?;
    institutions::delete(&state.db, &code, audited(&auth, ip)).await?;
    tracing::info!(admin = %auth.id, code = %code, "institution deleted");
    Ok(StatusCode::NO_CONTENT)
}
