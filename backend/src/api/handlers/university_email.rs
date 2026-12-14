// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-024 phase A: the university e-mail step (study R12, D17-D19).
//!
//! - `GET  /api/me/university-email`: the step's state (`university_email::Status`).
//! - `POST /api/me/university-email/code` `{email}`: sends a code; answers the state.
//! - `POST /api/me/university-email/verify` `{code}`: checks it; answers the
//!   signed-in user (`university_email_required` false once verified).
//! - `POST /api/admin/users/{id}/university-email/verify` `{email?}`: the admin
//!   confirms a student by hand (audit row); answers the user detail.
//! - `PUT /api/admin/users/{id}/institution` `{university_code}`: the admin
//!   changes a user's institution (fix pass 1, finding 4; audit row); answers
//!   the user detail.
//!
//! Refusals: `{"error": code, "code": code}` with `retry_after` (seconds) for
//! `resend_too_soon` and `attempts_left` for `code_wrong`.

use axum::{
    extract::{Path, State},
    http::StatusCode,
    Json,
};
use chrono::Utc;
use serde::Deserialize;
use uuid::Uuid;

use crate::api::coded_error::CodedError;
use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::api::types::{UserAdminDetail, UserResponse};
use crate::api::user_response::{load_user_admin_detail, load_user_response};
use crate::api::AppState;
use crate::authz::Permission;
use crate::university_email::{self as ue, Error, Refusal, Status};

impl From<Error> for CodedError {
    fn from(e: Error) -> Self {
        match e {
            Error::Db(err) => err.into(),
            Error::Refused(r) => {
                let out = CodedError::new(r.status(), r.code());
                match r {
                    Refusal::ResendTooSoon { retry_after } => out.with("retry_after", retry_after),
                    Refusal::CodeWrong { attempts_left } => out.with("attempts_left", attempts_left),
                    _ => out,
                }
            }
        }
    }
}

#[derive(Deserialize)]
pub struct CodeRequest {
    #[serde(default)]
    pub email: String,
}

#[derive(Deserialize)]
pub struct VerifyRequest {
    #[serde(default)]
    pub code: String,
}

#[derive(Deserialize, Default)]
pub struct ManualVerifyRequest {
    #[serde(default)]
    pub email: Option<String>,
}

/// `GET /api/me/university-email`.
pub async fn my_status(State(state): State<AppState>, auth: AuthenticatedUser) -> Result<Json<Status>, CodedError> {
    Ok(Json(ue::status(&state.db, auth.id, Utc::now()).await?))
}

/// `POST /api/me/university-email/code`.
pub async fn request_code(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(req): Json<CodeRequest>,
) -> Result<Json<Status>, CodedError> {
    let status = ue::request_code(&state.db, &state.config, auth.id, &req.email, Utc::now()).await?;
    Ok(Json(status))
}

/// `POST /api/me/university-email/verify`.
pub async fn verify_code(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(req): Json<VerifyRequest>,
) -> Result<Json<UserResponse>, CodedError> {
    ue::verify_code(&state.db, &state.config, auth.id, &req.code, Utc::now()).await?;
    crate::services::product_events::track(
        &state.db,
        "university_email_verified",
        Some(auth.id),
        Some(auth.role.key()),
        serde_json::json!({}),
    )
    .await;
    Ok(Json(load_user_response(&state.db, auth.id).await?))
}

/// `POST /api/admin/users/{id}/university-email/verify` (admin only).
pub async fn admin_verify(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path(user_id): Path<Uuid>,
    body: Option<Json<ManualVerifyRequest>>,
) -> Result<Json<UserAdminDetail>, CodedError> {
    crate::authz::require(auth.actor(), Permission::UniversityEmailVerifyManual)?;
    // AF-031: the rank rule on the account (only a student is verified, so
    // this refuses nothing that was allowed; an admin or platform-staff
    // target gets `403 account_locked` before `not_student`).
    if let Some(role) = sqlx::query_scalar::<_, String>("SELECT role::text FROM users WHERE id = $1")
        .bind(user_id)
        .fetch_optional(&state.db)
        .await?
    {
        crate::api::handlers::users::require_rank(&auth, crate::authz::Role::parse(&role))?;
    }
    let req = body.map(|Json(b)| b).unwrap_or_default();
    ue::verify_manually(
        &state.db,
        crate::audit::Who::from(&auth),
        auth.id,
        user_id,
        req.email.as_deref(),
        crate::audit::known_ip(ip),
        Utc::now(),
    )
    .await?;
    tracing::info!(admin = %auth.id, user = %user_id, "university e-mail verified by hand");
    Ok(Json(load_user_admin_detail(&state.db, user_id).await?))
}

#[derive(Deserialize)]
pub struct InstitutionRequest {
    pub university_code: String,
}

/// `PUT /api/admin/users/{id}/institution` (admin only, the same right as the
/// manual verification). Fix pass 1 (finding 4): a student who has not passed
/// the e-mail check cannot move herself to an institution without domains;
/// the admin can, with an `institution_changed` audit row `{from, to}`. As on
/// the profile page, a change clears a verified university address (the step
/// comes back if the new institution has domains).
pub async fn admin_set_institution(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Path(user_id): Path<Uuid>,
    Json(req): Json<InstitutionRequest>,
) -> Result<Json<UserAdminDetail>, CodedError> {
    crate::authz::require(auth.actor(), Permission::UniversityEmailVerifyManual)?;
    // AF-031: the rank rule before the request is checked (again on the
    // locked row below).
    let role = crate::api::handlers::users::account_role(&state.db, user_id).await?;
    crate::api::handlers::users::require_rank(&auth, role)?;
    let code = req.university_code.trim().to_string();
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM institutions WHERE code = $1)")
        .bind(&code)
        .fetch_one(&state.db)
        .await?;
    if !exists {
        return Err(CodedError::new(StatusCode::BAD_REQUEST, "invalid_university"));
    }
    let mut tx = state.db.begin().await?;
    let row: Option<(Option<String>, String, String)> =
        sqlx::query_as("SELECT university_code, email, role::text FROM users WHERE id = $1 FOR UPDATE")
            .bind(user_id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some((from, email, role)) = row else {
        return Err(CodedError::new(StatusCode::NOT_FOUND, "not_found"));
    };
    // AF-031 (plan 3.3): the rank rule on the account.
    crate::api::handlers::users::require_rank(&auth, crate::authz::Role::parse(&role))?;
    if from.as_deref() != Some(code.as_str()) {
        sqlx::query(
            "UPDATE users SET university_code = $2, university_email_verified_at = NULL, \
             university_email_verified_by = NULL WHERE id = $1",
        )
        .bind(user_id)
        .bind(&code)
        .execute(&mut *tx)
        .await?;
        crate::audit::record(
            &mut tx,
            crate::audit::Who::from(&auth),
            crate::audit::Action::InstitutionChanged,
            crate::audit::Target::user(user_id, &email),
            serde_json::json!({ "from": from, "to": code }),
            crate::audit::known_ip(ip),
        )
        .await?;
    }
    tx.commit().await?;
    Ok(Json(load_user_admin_detail(&state.db, user_id).await?))
}

/// A refusal of the subscribing gate. Each handler module has its own
/// `{message, code}` body type, so the caller builds it from these fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GateRefusal {
    pub status: StatusCode,
    pub message: &'static str,
    pub code: &'static str,
}

/// `403 university_email_required`: subscribing while the check is pending.
pub const REQUIRED: GateRefusal = GateRefusal {
    status: StatusCode::FORBIDDEN,
    message: "أكملي التحقق من بريدك الجامعي أولًا",
    code: "university_email_required",
};

const SERVER_ERROR: GateRefusal = GateRefusal {
    status: StatusCode::INTERNAL_SERVER_ERROR,
    message: "Server error",
    code: "server_error",
};

/// One gate for every way a student subscribes herself to `room_id` (study
/// D18): refused while her check is pending, unless she already has an
/// enrolment there (an account from before the check keeps reaching her own
/// halaqah through its links). Later phases call this too. Only a held seat
/// (pending or approved) counts: a rejected row is no exemption (review 3).
pub async fn refuse_if_pending(state: &AppState, auth: &AuthenticatedUser, room_id: Uuid) -> Result<(), GateRefusal> {
    match ue::ensure_cleared(&state.db, auth.id).await {
        Ok(()) => refuse_if_no_institution(state, auth, room_id).await,
        Err(Error::Refused(Refusal::Required)) => {
            let enrolled: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM enrollments WHERE room_id = $1 AND student_id = $2 \
                 AND status::text IN ('pending', 'approved'))",
            )
            .bind(room_id)
            .bind(auth.id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| SERVER_ERROR)?;
            if enrolled {
                Ok(())
            } else {
                Err(REQUIRED)
            }
        }
        Err(Error::Refused(_)) | Err(Error::Db(_)) => Err(SERVER_ERROR),
    }
}

/// `403 institution_required`: a student with no institution joining a
/// course series while the check is on.
pub const INSTITUTION_REQUIRED: GateRefusal = GateRefusal {
    status: StatusCode::FORBIDDEN,
    message: "اختاري جهة دراستك في ملفك الشخصي أولًا",
    code: "institution_required",
};

/// AF-024 walk fix: the check above only applies once she has an institution
/// with domains, so a student who never chose one (an account that skipped
/// the website's profile step and called the API) would pass it. While the
/// check is on, joining a course series needs an institution. The website
/// never reaches this: its profile step asks for the institution first.
/// Free rooms and seats she already holds keep the old behaviour.
async fn refuse_if_no_institution(state: &AppState, auth: &AuthenticatedUser, room_id: Uuid) -> Result<(), GateRefusal> {
    let Some(f) = ue::facts(&state.db, auth.id).await.map_err(|_| SERVER_ERROR)? else {
        return Err(SERVER_ERROR);
    };
    if !f.institution_missing() {
        return Ok(());
    }
    let refuse: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM rooms r WHERE r.id = $1 AND r.course_id IS NOT NULL \
         AND NOT EXISTS (SELECT 1 FROM enrollments e WHERE e.room_id = r.id AND e.student_id = $2 \
         AND e.status::text IN ('pending', 'approved')))",
    )
    .bind(room_id)
    .bind(auth.id)
    .fetch_one(&state.db)
    .await
    .map_err(|_| SERVER_ERROR)?;
    if refuse {
        Err(INSTITUTION_REQUIRED)
    } else {
        Ok(())
    }
}
