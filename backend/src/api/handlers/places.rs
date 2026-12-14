// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-024 phase B: places of حضوري series (R5, owner question 12).
//!
//! - `GET /api/places`: the places the caller uses or keeps, with the
//!   institutions she may keep places for. The admin: every institution; a
//!   supervisor: the institutions of her أميرات and her own; an أميرة: the
//!   enabled places of her own institution (read only). Students: 403.
//! - `POST /api/places {institution_code, name_ar}` → `201`;
//!   `PUT /api/places/{id} {name_ar?, enabled?}`; `DELETE /api/places/{id}`
//!   (only an unused place; otherwise disable it). `Permission::PlacesManage`
//!   and, for a supervisor, an institution in her set (`403
//!   institution_out_of_scope`).
//!
//! Errors: `{"error": code, "code": code}`: `invalid_name`,
//! `unknown_institution` (400), `duplicate_place`, `place_in_use` (409).

use axum::{
    extract::{Path, Query, State},
    http::StatusCode,
    Json,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::api::coded_error::CodedError;
use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::authz::{self, Permission, Role};

#[derive(Serialize, sqlx::FromRow)]
pub struct PlaceView {
    pub id: Uuid,
    pub institution_code: String,
    pub institution_name: Option<String>,
    pub name_ar: String,
    pub enabled: bool,
    /// Series and حلقات that use it (a used place can only be disabled).
    pub used_by: i64,
    pub updated_at: DateTime<Utc>,
}

#[derive(Serialize, sqlx::FromRow)]
pub struct InstitutionRef {
    pub code: String,
    pub name_ar: String,
}

#[derive(Serialize)]
pub struct PlacesResponse {
    pub places: Vec<PlaceView>,
    /// The institutions the caller keeps places for (empty for an أميرة).
    pub institutions: Vec<InstitutionRef>,
    pub can_manage: bool,
}

#[derive(Deserialize, Default)]
pub struct PlacesQuery {
    pub institution_code: Option<String>,
}

#[derive(Deserialize)]
pub struct NewPlace {
    pub institution_code: String,
    pub name_ar: String,
}

#[derive(Deserialize)]
pub struct PlacePatch {
    pub name_ar: Option<String>,
    pub enabled: Option<bool>,
}

const PLACE_SELECT: &str = "SELECT p.id, p.institution_code, i.name_ar AS institution_name, p.name_ar, p.enabled, \
     ((SELECT COUNT(*) FROM rooms r WHERE r.place_id = p.id) + \
      (SELECT COUNT(*) FROM sessions s WHERE s.place_id = p.id))::bigint AS used_by, p.updated_at \
     FROM places p LEFT JOIN institutions i ON i.code = p.institution_code";

/// The institution codes a supervisor keeps places for: those of her
/// أميرات and her own.
async fn supervisor_institutions(db: &sqlx::PgPool, supervisor: Uuid) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT u.university_code FROM users u WHERE u.university_code IS NOT NULL AND (u.id = $1 \
         OR EXISTS (SELECT 1 FROM teacher_supervision ts WHERE ts.teacher_id = u.id AND ts.supervisor_id = $1))",
    )
    .bind(supervisor)
    .fetch_all(db)
    .await
}

/// The institutions the actor keeps places for: `None` = every one (admin).
async fn managed_institutions(db: &sqlx::PgPool, auth: &AuthenticatedUser) -> Result<Option<Vec<String>>, CodedError> {
    authz::require(auth.actor(), Permission::PlacesManage)?;
    match auth.role {
        Role::Admin | Role::PlatformStaff => Ok(None),
        Role::Supervisor => Ok(Some(supervisor_institutions(db, auth.id).await?)),
        Role::Teacher | Role::Student => Err(CodedError::from(StatusCode::FORBIDDEN)),
    }
}

async fn check_institution(db: &sqlx::PgPool, auth: &AuthenticatedUser, code: &str) -> Result<(), CodedError> {
    let managed = managed_institutions(db, auth).await?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM institutions WHERE code = $1)")
        .bind(code)
        .fetch_one(db)
        .await?;
    if !exists {
        return Err(CodedError::new(StatusCode::BAD_REQUEST, "unknown_institution"));
    }
    if let Some(list) = managed {
        if !list.iter().any(|c| c == code) {
            return Err(CodedError::new(StatusCode::FORBIDDEN, "institution_out_of_scope"));
        }
    }
    Ok(())
}

fn place_name(raw: &str) -> Result<String, CodedError> {
    let t = raw.trim();
    let n = t.chars().count();
    if !(2..=120).contains(&n) {
        return Err(CodedError::new(StatusCode::BAD_REQUEST, "invalid_name"));
    }
    // Fix pass 1 (finding 5): no control or bidi characters.
    crate::text_policy::check(t).map_err(|c| CodedError::new(StatusCode::BAD_REQUEST, c))?;
    Ok(t.to_string())
}

fn unique_violation(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::Database(d) if d.code().as_deref() == Some("23505"))
}

/// `GET /api/places`.
pub async fn list_places(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Query(q): Query<PlacesQuery>,
) -> Result<Json<PlacesResponse>, CodedError> {
    let filter = q.institution_code.as_deref().map(str::trim).filter(|s| !s.is_empty());
    match auth.role {
        Role::Admin | Role::PlatformStaff | Role::Supervisor => {
            let managed = managed_institutions(&state.db, &auth).await?;
            let sql = format!(
                "{PLACE_SELECT} WHERE ($1::text[] IS NULL OR p.institution_code = ANY($1))                  AND ($2::text IS NULL OR p.institution_code = $2) ORDER BY i.name_ar NULLS LAST, p.name_ar"
            );
            let places: Vec<PlaceView> = sqlx::query_as(&sql)
                .bind(managed.clone())
                .bind(filter)
                .fetch_all(&state.db)
                .await?;
            let institutions: Vec<InstitutionRef> = match &managed {
                None => {
                    sqlx::query_as("SELECT code, name_ar FROM institutions ORDER BY name_ar")
                        .fetch_all(&state.db)
                        .await?
                }
                Some(codes) => {
                    sqlx::query_as("SELECT code, name_ar FROM institutions WHERE code = ANY($1) ORDER BY name_ar")
                        .bind(codes)
                        .fetch_all(&state.db)
                        .await?
                }
            };
            Ok(Json(PlacesResponse { places, institutions, can_manage: true }))
        }
        Role::Teacher => {
            let code: Option<String> = sqlx::query_scalar("SELECT university_code FROM users WHERE id = $1")
                .bind(auth.id)
                .fetch_one(&state.db)
                .await?;
            let places: Vec<PlaceView> = sqlx::query_as(&format!(
                "{PLACE_SELECT} WHERE p.institution_code = $1 AND p.enabled ORDER BY p.name_ar"
            ))
            .bind(code.unwrap_or_default())
            .fetch_all(&state.db)
            .await?;
            Ok(Json(PlacesResponse { places, institutions: vec![], can_manage: false }))
        }
        Role::Student => Err(CodedError::from(StatusCode::FORBIDDEN)),
    }
}

async fn fetch_place(db: &sqlx::PgPool, id: Uuid) -> Result<Option<PlaceView>, sqlx::Error> {
    sqlx::query_as(&format!("{PLACE_SELECT} WHERE p.id = $1"))
        .bind(id)
        .fetch_optional(db)
        .await
}

/// `POST /api/places`.
pub async fn create_place(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(b): Json<NewPlace>,
) -> Result<(StatusCode, Json<PlaceView>), CodedError> {
    let code = b.institution_code.trim().to_string();
    check_institution(&state.db, &auth, &code).await?;
    let name = place_name(&b.name_ar)?;
    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO places (institution_code, name_ar, created_by) VALUES ($1, $2, $3) RETURNING id",
    )
    .bind(&code)
    .bind(&name)
    .bind(auth.id)
    .fetch_one(&state.db)
    .await
    .map_err(|e| {
        if unique_violation(&e) {
            CodedError::new(StatusCode::CONFLICT, "duplicate_place")
        } else {
            CodedError::from(e)
        }
    })?;
    let place = fetch_place(&state.db, id).await?.ok_or(CodedError::server())?;
    Ok((StatusCode::CREATED, Json(place)))
}

async fn place_institution(db: &sqlx::PgPool, id: Uuid) -> Result<String, CodedError> {
    let code: Option<String> = sqlx::query_scalar("SELECT institution_code FROM places WHERE id = $1")
        .bind(id)
        .fetch_optional(db)
        .await?;
    code.ok_or_else(|| CodedError::from(StatusCode::NOT_FOUND))
}

/// `PUT /api/places/{id}`.
pub async fn update_place(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(b): Json<PlacePatch>,
) -> Result<Json<PlaceView>, CodedError> {
    let code = place_institution(&state.db, id).await?;
    check_institution(&state.db, &auth, &code).await?;
    let name = b.name_ar.as_deref().map(place_name).transpose()?;
    // Fix pass 1 (finding 18): a place used by a series or a future حلقة
    // keeps its name (its students were told that name); disabling it stays
    // allowed and changes no series. A form that sends the same name passes.
    if let Some(new_name) = name.as_deref() {
        let (current, in_use): (String, bool) = sqlx::query_as(
            "SELECT p.name_ar, (EXISTS (SELECT 1 FROM rooms r WHERE r.place_id = p.id) \
               OR EXISTS (SELECT 1 FROM sessions s WHERE s.place_id = p.id AND s.scheduled_at > NOW())) \
             FROM places p WHERE p.id = $1",
        )
        .bind(id)
        .fetch_one(&state.db)
        .await?;
        if in_use && current != new_name {
            return Err(CodedError::new(StatusCode::CONFLICT, "place_in_use"));
        }
    }
    sqlx::query(
        "UPDATE places SET name_ar = COALESCE($2, name_ar), enabled = COALESCE($3, enabled), updated_at = NOW() \
         WHERE id = $1",
    )
    .bind(id)
    .bind(name)
    .bind(b.enabled)
    .execute(&state.db)
    .await
    .map_err(|e| {
        if unique_violation(&e) {
            CodedError::new(StatusCode::CONFLICT, "duplicate_place")
        } else {
            CodedError::from(e)
        }
    })?;
    let place = fetch_place(&state.db, id).await?.ok_or(CodedError::server())?;
    Ok(Json(place))
}

/// `DELETE /api/places/{id}`: only a place no series or حلقة uses.
pub async fn delete_place(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, CodedError> {
    let code = place_institution(&state.db, id).await?;
    check_institution(&state.db, &auth, &code).await?;
    let place = fetch_place(&state.db, id).await?.ok_or(CodedError::from(StatusCode::NOT_FOUND))?;
    if place.used_by > 0 {
        return Err(CodedError::new(StatusCode::CONFLICT, "place_in_use"));
    }
    sqlx::query("DELETE FROM places WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await
        .map_err(|e| match &e {
            sqlx::Error::Database(d) if d.code().as_deref() == Some("23503") => {
                CodedError::new(StatusCode::CONFLICT, "place_in_use")
            }
            _ => CodedError::from(e),
        })?;
    Ok(StatusCode::NO_CONTENT)
}
