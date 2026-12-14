// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-035 (plan 5.9.5, 5.9.7; build notes 1.4 "Attendance from Meet"): the
//! actions of the leftovers screen and the remembered Google accounts of a
//! series. Every action answers the whole sheet (as `GET …/attendance-sheet`).
//!
//! | Route | Who |
//! |---|---|
//! | `POST /api/sessions/{id}/meet-attendance/assign` `{participant_id, student_id, remember}` | the sheet's editors (AF-024 D34) |
//! | `POST …/meet-attendance/not-mine` `{participant_id}` | same |
//! | `POST …/meet-attendance/this-is-me` `{participant_id}` | the series' أميرة only |
//! | `POST …/meet-attendance/not-her` `{student_id}` | the sheet's editors |
//! | `POST …/meet-attendance/refetch` | the sheet's editors; `409 records_expired` after Google's 30 days |
//! | `GET /api/rooms/{id}/meet-identities` | whoever may see the series' sheets (a bare JSON array) |
//! | `DELETE /api/rooms/{id}/meet-identities/{google_user_id}` | whoever may write them |
//!
//! A student never: the sheet's rights (the أميرة, her مشرفة, platform staff,
//! the super admin).

use axum::{
    extract::{Path, State},
    http::StatusCode,
    routing::{delete, get, post},
    Json, Router,
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

use super::attendance::{denial, editor_of, load, relation, sheet_json};
use crate::api::coded_error::CodedError;
use crate::api::extractors::AuthenticatedUser;
use crate::api::AppState;
use crate::attendance::meet::{self, ReadMode, ReadOutcome, Refusal};
use crate::attendance::{self, rules, CourseRules};
use crate::authz::{self, Denial, Permission, RoomRelation};
use crate::google::settings as gsettings;

type ApiResult<T> = Result<T, CodedError>;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/api/sessions/{id}/meet-attendance/assign", post(assign))
        .route(
            "/api/sessions/{id}/meet-attendance/not-mine",
            post(not_mine),
        )
        .route(
            "/api/sessions/{id}/meet-attendance/this-is-me",
            post(this_is_me),
        )
        .route("/api/sessions/{id}/meet-attendance/not-her", post(not_her))
        .route("/api/sessions/{id}/meet-attendance/refetch", post(refetch))
        .route("/api/rooms/{id}/meet-identities", get(list_identities))
        .route(
            "/api/rooms/{id}/meet-identities/{google_user_id}",
            delete(forget_identity),
        )
}

fn refused((status, code): Refusal) -> CodedError {
    CodedError::new(
        StatusCode::from_u16(status).unwrap_or(StatusCode::CONFLICT),
        code,
    )
}

/// The sheet's write rights (AF-024 D34: the editor, her window, a read-only
/// مقرر), a حلقة not cancelled, and the reading from Google switched on.
async fn gate(
    state: &AppState,
    auth: &AuthenticatedUser,
    id: Uuid,
    now: DateTime<Utc>,
) -> ApiResult<()> {
    let facts = load(state, id).await?;
    let rel = relation(state, auth, &facts).await?;
    let editor = editor_of(auth, rel, facts.course_id.is_some()).map_err(denial)?;
    if facts.cancelled() {
        return Err(CodedError::new(StatusCode::CONFLICT, "session_cancelled"));
    }
    let course = attendance::course_of(&state.db, &facts).await?;
    let rules_of = course.as_ref().map(CourseRules::from_course);
    if let Some(code) = rules::edit_refusal(
        editor,
        rules_of.as_ref(),
        facts.attendance_confirmed_at,
        now,
    ) {
        let status = if code == rules::CODE_READ_ONLY {
            StatusCode::CONFLICT
        } else {
            StatusCode::FORBIDDEN
        };
        return Err(CodedError::new(status, code));
    }
    if !gsettings::load(&state.db).await?.meet_attendance_enabled {
        return Err(CodedError::new(StatusCode::CONFLICT, "meet_attendance_off"));
    }
    Ok(())
}

async fn answer(state: &AppState, auth: &AuthenticatedUser, id: Uuid) -> ApiResult<Json<Value>> {
    Ok(Json(sheet_json(state, auth, id, Utc::now()).await?))
}

#[derive(Deserialize)]
pub struct AssignBody {
    pub participant_id: Uuid,
    pub student_id: Uuid,
    #[serde(default)]
    pub remember: bool,
}

/// `POST /api/sessions/{id}/meet-attendance/assign`. `remember` is used only
/// for a signed-in account nobody in Afifa has (a guest has no account; an
/// account of another Afifa user is assigned for this حلقة only).
pub async fn assign(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(b): Json<AssignBody>,
) -> ApiResult<Json<Value>> {
    let now = Utc::now();
    gate(&state, &auth, id, now).await?;
    meet::assign(
        &state.db,
        auth.id,
        id,
        b.participant_id,
        b.student_id,
        b.remember,
        now,
    )
    .await?
    .map_err(refused)?;
    answer(&state, &auth, id).await
}

#[derive(Deserialize)]
pub struct ParticipantBody {
    pub participant_id: Uuid,
}

/// `POST /api/sessions/{id}/meet-attendance/not-mine`: «ليست من طالباتي».
pub async fn not_mine(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ParticipantBody>,
) -> ApiResult<Json<Value>> {
    let now = Utc::now();
    gate(&state, &auth, id, now).await?;
    meet::not_mine(&state.db, auth.id, id, b.participant_id, now)
        .await?
        .map_err(refused)?;
    answer(&state, &auth, id).await
}

/// `POST /api/sessions/{id}/meet-attendance/this-is-me`: «هذه أنا», the
/// series' أميرة only (403 for anyone else, her مشرفة included).
pub async fn this_is_me(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(b): Json<ParticipantBody>,
) -> ApiResult<Json<Value>> {
    let now = Utc::now();
    gate(&state, &auth, id, now).await?;
    meet::this_is_me(&state.db, auth.id, id, b.participant_id, now)
        .await?
        .map_err(refused)?;
    answer(&state, &auth, id).await
}

#[derive(Deserialize)]
pub struct StudentBody {
    pub student_id: Uuid,
}

/// `POST /api/sessions/{id}/meet-attendance/not-her`: «ليست هي» and «تراجع».
pub async fn not_her(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
    Json(b): Json<StudentBody>,
) -> ApiResult<Json<Value>> {
    let now = Utc::now();
    gate(&state, &auth, id, now).await?;
    meet::not_her(
        &state.db,
        crate::audit::Who::from(&auth),
        auth.id,
        id,
        b.student_id,
        now,
    )
    .await?
    .map_err(refused)?;
    answer(&state, &auth, id).await
}

/// `POST /api/sessions/{id}/meet-attendance/refetch`: «أعيدي الجلب من
/// Google». `409 records_expired` once Google's 30 days are over; `502
/// google_unavailable` when Google refuses or is slow.
pub async fn refetch(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(id): Path<Uuid>,
) -> ApiResult<Json<Value>> {
    let now = Utc::now();
    gate(&state, &auth, id, now).await?;
    let mut conn = state.db.acquire().await?;
    let f = meet::load_facts(&mut conn, id, false)
        .await?
        .ok_or_else(|| CodedError::new(StatusCode::NOT_FOUND, "not_found"))?;
    drop(conn);
    if !f.has_meet_block() {
        return Err(CodedError::new(StatusCode::CONFLICT, "not_a_meet_sheet"));
    }
    if f.records_expired(now) {
        return Err(CodedError::new(StatusCode::CONFLICT, "records_expired"));
    }
    if now < f.scheduled_at {
        return Err(CodedError::new(
            StatusCode::CONFLICT,
            "attendance_too_early",
        ));
    }
    if meet::read_session(&state, id, ReadMode::Refetch, now).await? == ReadOutcome::Failed {
        return Err(CodedError::new(
            StatusCode::BAD_GATEWAY,
            "google_unavailable",
        ));
    }
    answer(&state, &auth, id).await
}

/// The series' أميرة and course, and the actor's relation to it (404 for a
/// supervisor outside her scope, 403 for another teacher or a student).
async fn room_relation(
    state: &AppState,
    auth: &AuthenticatedUser,
    room: Uuid,
) -> ApiResult<(RoomRelation, bool)> {
    let row: Option<(Uuid, Option<Uuid>)> =
        sqlx::query_as("SELECT teacher_id, course_id FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_optional(&state.db)
            .await?;
    let (teacher, course) =
        row.ok_or_else(|| CodedError::new(StatusCode::NOT_FOUND, "not_found"))?;
    let rel = authz::teacher_relation(&state.db, auth.actor(), teacher)
        .await
        .map_err(CodedError::from)?;
    match rel {
        RoomRelation::Admin | RoomRelation::Owner | RoomRelation::Supervisor => {
            Ok((rel, course.is_some()))
        }
        other => Err(denial(
            other
                .check(auth.actor(), Permission::AttendanceEdit)
                .err()
                .unwrap_or(Denial::Forbidden),
        )),
    }
}

/// `GET /api/rooms/{id}/meet-identities`: `[{google_user_id, student_id,
/// name, known_as, confirmed_at}]`.
pub async fn list_identities(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path(room): Path<Uuid>,
) -> ApiResult<Json<Vec<Value>>> {
    room_relation(&state, &auth, room).await?;
    Ok(Json(meet::identities(&state.db, room).await?))
}

/// `DELETE /api/rooms/{id}/meet-identities/{google_user_id}` («إزالة»): 404
/// when there is none.
pub async fn forget_identity(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Path((room, google_user_id)): Path<(Uuid, String)>,
) -> ApiResult<Json<Value>> {
    let (rel, course_room) = room_relation(&state, &auth, room).await?;
    editor_of(&auth, rel, course_room).map_err(denial)?;
    if !meet::forget_identity(&state.db, room, &google_user_id).await? {
        return Err(CodedError::new(StatusCode::NOT_FOUND, "not_found"));
    }
    Ok(Json(serde_json::json!({ "removed": true })))
}
