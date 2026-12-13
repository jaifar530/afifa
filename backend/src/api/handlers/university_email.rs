// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-024 phase A: the university e-mail step (study R12, D17-D19).
//!
//! - `GET  /api/me/university-email`: the step's state (`university_email::Status`).
//! - `POST /api/me/university-email/code` `{email}`: sends a code; answers the state.
//! - `POST /api/me/university-email/verify` `{code}`: checks it; answers the
//!   signed-in user (`university_email_required` false once verified).
//! - `POST /api/admin/users/{id}/university-email/verify` `{email?}`: the admin
//!   confirms a student by hand (audit row); answers the user detail.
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
/// halaqah through its links). Later phases call this too.
pub async fn refuse_if_pending(state: &AppState, auth: &AuthenticatedUser, room_id: Uuid) -> Result<(), GateRefusal> {
    match ue::ensure_cleared(&state.db, auth.id).await {
        Ok(()) => Ok(()),
        Err(Error::Refused(Refusal::Required)) => {
            let enrolled: bool = sqlx::query_scalar(
                "SELECT EXISTS (SELECT 1 FROM enrollments WHERE room_id = $1 AND student_id = $2)",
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
