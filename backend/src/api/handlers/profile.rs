// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

use axum::{extract::State, http::StatusCode, Json};
use chrono::{NaiveDate, Datelike};
use serde::Deserialize;

use crate::api::extractors::AuthenticatedUser;
use crate::api::handlers::auth::ApiMessage;
use crate::api::profile_constants::is_valid_qiraat_slug;
use crate::api::types::UserResponse;
use crate::api::handlers::auth::StatusError;
use crate::api::user_response::{load_user_response, qiraat_required, save_name_parts};
use crate::name_parts::{validate_parts, NamePartsInput};
use crate::profile_policy;
use crate::api::AppState;
use crate::timezone::validate_iana_timezone;

#[derive(Deserialize)]
pub struct CompleteProfileRequest {
    pub gender: String,
    /// Preferred: year of birth only.
    #[serde(default)]
    pub birth_year: Option<i16>,
    /// Legacy full date — year is extracted when `birth_year` is absent.
    #[serde(default)]
    pub date_of_birth: Option<String>,
    pub country: String,
    pub phone: String,
    /// AF-020: optional (an empty or absent list is accepted).
    #[serde(default)]
    pub spoken_languages: Vec<String>,
    /// AF-023: an institution code (see `profile_policy::resolve_university`).
    #[serde(default)]
    pub university_code: Option<String>,
    #[serde(default)]
    pub qiraat_taught: Vec<String>,
    #[serde(default)]
    pub timezone: Option<String>,
}

fn profile_err(code: &'static str, message: &'static str) -> (StatusCode, Json<ApiMessage>) {
    (
        StatusCode::BAD_REQUEST,
        Json(ApiMessage { message, code }),
    )
}

fn validate_phone(phone: &str) -> bool {
    if !phone.starts_with('+') {
        return false;
    }
    let digits: usize = phone.chars().filter(|c| c.is_ascii_digit()).count();
    (8..=16).contains(&digits)
}

fn parse_birth_year(year: i16) -> Result<i16, (StatusCode, Json<ApiMessage>)> {
    let current_year = chrono::Utc::now().year() as i16;
    if year < 1920 || year > current_year {
        return Err(profile_err("invalid_birth_year", "Invalid year of birth"));
    }
    Ok(year)
}

fn resolve_birth_year(req: &CompleteProfileRequest) -> Result<i16, (StatusCode, Json<ApiMessage>)> {
    if let Some(y) = req.birth_year {
        return parse_birth_year(y);
    }
    if let Some(raw) = req.date_of_birth.as_deref() {
        let dob = NaiveDate::parse_from_str(raw.trim(), "%Y-%m-%d")
            .map_err(|_| profile_err("invalid_birth_year", "Invalid year of birth"))?;
        return parse_birth_year(dob.year() as i16);
    }
    Err(profile_err("invalid_birth_year", "Year of birth is required"))
}

/// `PUT /api/profile/name` (AF-017): the four name parts. Any signed-in user.
/// Stores the parts and sets `name` to the short name (first + tribe).
/// A refused part answers `400 {"error": code, "field": "first_name" | ...}`.
pub async fn update_name_parts(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(req): Json<NamePartsInput>,
) -> Result<Json<UserResponse>, StatusError> {
    let parts = validate_parts(&req).map_err(StatusError::name_part)?;
    save_name_parts(&state.db, auth.id, &parts)
        .await
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    load_user_response(&state.db, auth.id)
        .await
        .map(Json)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR.into())
}

/// `PUT /api/profile`: the profile step and the details section of the profile page.
///
/// AF-020 rules (see `profile_policy`): country Oman and an Omani mobile number
/// for non-admins, spoken languages optional and from the offered list, an
/// offered institution (AF-023: the only enabled one when absent), and no `male` while the
/// switch is off unless the writer is an admin or the account already has `male`.
pub async fn complete_profile(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    Json(req): Json<CompleteProfileRequest>,
) -> Result<Json<UserResponse>, (StatusCode, Json<ApiMessage>)> {
    // AF-020 rules apply to everyone but admins.
    let is_admin = !crate::authz::profile_rules_apply(auth.role);
    let server_error = || {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(ApiMessage {
                message: "Server error",
                code: "server_error",
            }),
        )
    };

    let gender = req.gender.trim();
    if gender != "male" && gender != "female" {
        return Err(profile_err("invalid_gender", "Invalid gender"));
    }
    if gender == "male" && !is_admin {
        let stored: Option<String> = sqlx::query_scalar("SELECT gender FROM users WHERE id = $1")
            .bind(auth.id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| server_error())?;
        crate::app_settings::check_gender_write(&state.db, Some(gender), stored.as_deref(), false)
            .await
            .map_err(|_| server_error())?
            .map_err(|_| profile_err(profile_policy::ERR_MALE_CLOSED, "Registration is open to women only"))?;
    }

    let birth_year = resolve_birth_year(&req)?;

    let country = req.country.trim().to_uppercase();
    if country.len() != 2 || !country.chars().all(|c| c.is_ascii_alphabetic()) {
        return Err(profile_err("invalid_country", "Invalid country"));
    }
    profile_policy::check_country(Some(&country), is_admin)
        .map_err(|_| profile_err(profile_policy::ERR_COUNTRY, "Only Oman is available"))?;

    // Oman: a mobile number (+968 and 8 digits from 7 or 9), stored normalized.
    // An admin with another country keeps the general check.
    let phone = if country == profile_policy::ALLOWED_COUNTRY {
        profile_policy::normalize_oman_phone(req.phone.trim())
            .ok_or_else(|| profile_err(profile_policy::ERR_PHONE, "Invalid phone"))?
    } else {
        let phone = req.phone.trim();
        if phone.is_empty() || !validate_phone(phone) {
            return Err(profile_err("invalid_phone", "Invalid phone"));
        }
        phone.to_string()
    };

    let spoken_languages = profile_policy::validate_spoken_languages(&req.spoken_languages)
        .map_err(|_| profile_err(profile_policy::ERR_LANGUAGE, "Invalid language"))?;

    // AF-023: an enabled institution, the user's own stored one, or (absent)
    // the only enabled one.
    let stored_university: Option<String> =
        sqlx::query_scalar("SELECT university_code FROM users WHERE id = $1")
            .bind(auth.id)
            .fetch_one(&state.db)
            .await
            .map_err(|_| server_error())?;
    let enabled_institutions = crate::institutions::enabled_codes(&state.db)
        .await
        .map_err(|_| server_error())?;
    let university_code = profile_policy::resolve_university(
        req.university_code.as_deref(),
        stored_university.as_deref(),
        &enabled_institutions,
    )
    .map_err(|e| match e {
        profile_policy::ERR_UNIVERSITY_REQUIRED => {
            profile_err(profile_policy::ERR_UNIVERSITY_REQUIRED, "Choose a place of study")
        }
        _ => profile_err(profile_policy::ERR_UNIVERSITY, "Invalid university"),
    })?;

    // AF-024 fix pass 1 (finding 4): while her university e-mail check is
    // pending (switch on, her institution has domains, not verified), a
    // student may not leave the step by choosing an institution without
    // domains herself; moving between institutions with domains stays open
    // (the step asks again). The admin can change it (audited).
    if stored_university.as_deref() != Some(university_code.as_str()) {
        let pending = crate::university_email::facts(&state.db, auth.id)
            .await
            .map_err(|_| server_error())?
            .is_some_and(|f| f.required());
        if pending {
            let has_domains: bool = sqlx::query_scalar(
                "SELECT COALESCE((SELECT cardinality(email_domains) > 0 FROM institutions WHERE code = $1), false)",
            )
            .bind(&university_code)
            .fetch_one(&state.db)
            .await
            .map_err(|_| server_error())?;
            if !has_domains {
                return Err((
                    StatusCode::CONFLICT,
                    Json(ApiMessage {
                        message: "لا يمكن تغيير جهة الدراسة إلى جهة لا تتحقق من البريد الجامعي قبل إكمال التحقق؛ تواصلي مع الإدارة لتغييرها",
                        code: "institution_change_needs_admin",
                    }),
                ));
            }
        }
    }

    let qiraat_taught = if crate::authz::is_teaching_role(auth.role) {
        // AF-065: optional for a مشرفة المنصة until she teaches a group.
        if req.qiraat_taught.is_empty()
            && qiraat_required(&state.db, Some(auth.role), auth.id)
                .await
                .map_err(|_| server_error())?
        {
            return Err(profile_err("qiraat_required", "Select at least one qira'a"));
        }
        for slug in &req.qiraat_taught {
            if !is_valid_qiraat_slug(slug) {
                return Err(profile_err("invalid_qiraat", "Invalid qira'a"));
            }
        }
        req.qiraat_taught.clone()
    } else {
        Vec::new()
    };

    let timezone = match req.timezone.as_deref() {
        None => None,
        Some(s) if s.trim().is_empty() => None,
        Some(s) => Some(
            validate_iana_timezone(s.trim())
                .ok_or_else(|| profile_err("invalid_timezone", "Invalid timezone"))?
                .to_string(),
        ),
    };

    // AF-024: a verified university e-mail proves the institution it was
    // checked against; choosing another institution clears it (the step
    // comes back if the new one has domains). The right-hand sides read the
    // row as it was before the update.
    sqlx::query(
        "UPDATE users SET gender = $1, birth_year = $2, date_of_birth = NULL, country = $3, phone = $4, \
         spoken_languages = $5, qiraat_taught = $6, profile_completion_pending = false, \
         country_code = $3, university_code = $9, \
         university_email_verified_at = CASE WHEN university_code IS DISTINCT FROM $9 \
             THEN NULL ELSE university_email_verified_at END, \
         university_email_verified_by = CASE WHEN university_code IS DISTINCT FROM $9 \
             THEN NULL ELSE university_email_verified_by END, \
         timezone = CASE WHEN $8::text IS NOT NULL THEN $8 ELSE timezone END \
         WHERE id = $7",
    )
    .bind(gender)
    .bind(birth_year)
    .bind(&country)
    .bind(&phone)
    .bind(&spoken_languages)
    .bind(&qiraat_taught)
    .bind(auth.id)
    .bind(&timezone)
    .bind(university_code)
    .execute(&state.db)
    .await
    .map_err(|_| server_error())?;

    crate::services::product_events::track(
        &state.db,
        "profile_completed",
        Some(auth.id),
        Some(auth.role.key()),
        serde_json::json!({}),
    )
    .await;

    load_user_response(&state.db, auth.id)
        .await
        .map(Json)
        .map_err(|_| server_error())
}
