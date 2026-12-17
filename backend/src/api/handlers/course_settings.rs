// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-046 (build notes 1.2): the course settings, on the «إعدادات المقررات»
//! card of «المقررات». Its own handler, apart from `/api/admin/settings` and
//! the role permissions (D7).
//!
//! - `GET /api/admin/course-settings` (`CoursesManage`) →
//!   `{parallel_courses, teacher_course_limit, series_approval,
//!   can_change_parallel}`.
//! - `PUT /api/admin/course-settings {parallel_courses?, teacher_course_limit?,
//!   series_approval?}` (`OperationsSettings`): a body touching
//!   `parallel_courses` without `AppSettings` is refused whole (`403
//!   app_settings_required`, nothing written); a wrong type or a value out of
//!   range → `400 invalid_setting` with `field`. Each changed key writes one
//!   `setting_changed` audit row `{key, from, to}`. The answer is the GET's
//!   plus `approved_now` (the series approved because `series_approval` was
//!   turned off: every pending or returned one, with one
//!   `series_approved_all` audit row `{count}`).
//!
//! `courses.parallel` acts at once (`course_overlap` and, AF-049,
//! `year_has_course` are skipped while on); the limit and the approval are
//! enforced in `courses::teaching` and `courses::approval` (phase B2).
//!
//! AF-049 (D19): turning `parallel_courses` off while a year holds two or
//! more non-archived مقررات → `409 several_courses_in_year` with `years:
//! [{id, name, courses: [name_ar, ...]}]`; nothing written. Checked under the
//! courses' lock, so no مقرر is made in between.

use axum::{extract::State, http::StatusCode, Json};
use serde::Serialize;
use serde_json::Value;

use crate::api::coded_error::CodedError;
use crate::api::extractors::{AuthenticatedUser, ClientIp};
use crate::api::AppState;
use crate::app_settings;
use crate::audit;
use crate::authz::{self, Permission};
use crate::courses::one_course;
use crate::courses::settings::{
    self as cs, CourseSettings, PARALLEL_KEY, SERIES_APPROVAL_KEY, TEACHER_COURSE_LIMIT_KEY,
    TEACHER_COURSE_LIMIT_MAX, TEACHER_COURSE_LIMIT_MIN,
};

/// `400 invalid_setting` (as `/api/admin/settings`).
pub const INVALID_SETTING: &str = "invalid_setting";
/// `403` for a body changing `parallel_courses` without `AppSettings`.
pub const APP_SETTINGS_REQUIRED: &str = "app_settings_required";

#[derive(Serialize)]
pub struct CourseSettingsView {
    pub parallel_courses: bool,
    pub teacher_course_limit: i64,
    pub series_approval: bool,
    /// The caller may change `parallel_courses` (the super admin).
    pub can_change_parallel: bool,
    /// PUT only: series approved at once because `series_approval` was
    /// turned off (phase B2).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub approved_now: Option<i64>,
}

fn view(
    s: CourseSettings,
    auth: &AuthenticatedUser,
    approved_now: Option<i64>,
) -> CourseSettingsView {
    CourseSettingsView {
        parallel_courses: s.parallel_courses,
        teacher_course_limit: s.teacher_course_limit,
        series_approval: s.series_approval,
        can_change_parallel: auth.can(Permission::AppSettings),
        approved_now,
    }
}

fn invalid(field: &'static str) -> CodedError {
    CodedError::new(StatusCode::BAD_REQUEST, INVALID_SETTING).with("field", field)
}

/// `GET /api/admin/course-settings`.
pub async fn get_course_settings(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
) -> Result<Json<CourseSettingsView>, CodedError> {
    authz::require(auth.actor(), Permission::CoursesManage)?;
    let mut conn = state.db.acquire().await?;
    let s = cs::load(&mut conn).await?;
    Ok(Json(view(s, &auth, None)))
}

/// The checked body: each key absent, or a valid value.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub parallel_courses: Option<bool>,
    pub teacher_course_limit: Option<i64>,
    pub series_approval: Option<bool>,
}

/// Checks the JSON body (an object; unknown keys are ignored; `null` is
/// "not given"). `Err(field)` for a wrong type or a value out of range.
pub fn parse(body: &Value) -> Result<Changes, &'static str> {
    let obj = body.as_object().ok_or("body")?;
    let flag = |key: &'static str| -> Result<Option<bool>, &'static str> {
        match obj.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Bool(b)) => Ok(Some(*b)),
            Some(_) => Err(key),
        }
    };
    let limit = match obj.get("teacher_course_limit") {
        None | Some(Value::Null) => None,
        Some(v) => {
            let n = v.as_i64().ok_or("teacher_course_limit")?;
            if !(TEACHER_COURSE_LIMIT_MIN..=TEACHER_COURSE_LIMIT_MAX).contains(&n) {
                return Err("teacher_course_limit");
            }
            Some(n)
        }
    };
    Ok(Changes {
        parallel_courses: flag("parallel_courses")?,
        teacher_course_limit: limit,
        series_approval: flag("series_approval")?,
    })
}

async fn audit_change(
    tx: &mut sqlx::PgConnection,
    auth: &AuthenticatedUser,
    ip: std::net::IpAddr,
    key: &'static str,
    from: Value,
    to: Value,
) -> Result<(), sqlx::Error> {
    audit::record(
        tx,
        audit::Who::from(auth),
        audit::Action::SettingChanged,
        audit::Target::setting(key),
        serde_json::json!({ "key": key, "from": from, "to": to }),
        audit::known_ip(ip),
    )
    .await
}

/// `PUT /api/admin/course-settings`.
pub async fn put_course_settings(
    State(state): State<AppState>,
    auth: AuthenticatedUser,
    ClientIp(ip): ClientIp,
    Json(body): Json<Value>,
) -> Result<Json<CourseSettingsView>, CodedError> {
    authz::require(auth.actor(), Permission::OperationsSettings)?;
    let changes = parse(&body).map_err(invalid)?;
    if changes.parallel_courses.is_some() && !auth.can(Permission::AppSettings) {
        return Err(CodedError::new(
            StatusCode::FORBIDDEN,
            APP_SETTINGS_REQUIRED,
        ));
    }
    let mut tx = state.db.begin().await?;
    if changes.parallel_courses.is_some() {
        // AF-049: the courses' lock first (as every course write takes it),
        // so the check below and the course writes see one state.
        sqlx::query("SELECT pg_advisory_xact_lock($1)")
            .bind(crate::courses::COURSE_WRITE_LOCK)
            .execute(&mut *tx)
            .await?;
    }
    // Serialises concurrent changes, so `from` is exact.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('courses.settings'))")
        .execute(&mut *tx)
        .await?;
    let before = cs::load(&mut tx).await?;
    if let Some(on) = changes
        .parallel_courses
        .filter(|v| *v != before.parallel_courses)
    {
        if !on {
            // AF-049 (D19): not to "one" while a year holds several.
            let years = one_course::years_with_several(&mut tx).await?;
            if !years.is_empty() {
                return Err(one_course::several_courses_in_year(&years));
            }
        }
        app_settings::set_bool(&mut *tx, PARALLEL_KEY, on, auth.id).await?;
        audit_change(
            &mut tx,
            &auth,
            ip,
            PARALLEL_KEY,
            before.parallel_courses.into(),
            on.into(),
        )
        .await?;
    }
    if let Some(n) = changes
        .teacher_course_limit
        .filter(|v| *v != before.teacher_course_limit)
    {
        app_settings::set_i64(&mut *tx, TEACHER_COURSE_LIMIT_KEY, n, auth.id).await?;
        audit_change(
            &mut tx,
            &auth,
            ip,
            TEACHER_COURSE_LIMIT_KEY,
            before.teacher_course_limit.into(),
            n.into(),
        )
        .await?;
    }
    // AF-046 (1.6): turning approval off approves every pending or returned
    // series here, in this transaction, with one audit row and its count.
    let mut approved_now = 0;
    if let Some(on) = changes
        .series_approval
        .filter(|v| *v != before.series_approval)
    {
        app_settings::set_bool(&mut *tx, SERIES_APPROVAL_KEY, on, auth.id).await?;
        audit_change(
            &mut tx,
            &auth,
            ip,
            SERIES_APPROVAL_KEY,
            before.series_approval.into(),
            on.into(),
        )
        .await?;
        if !on {
            approved_now =
                crate::courses::approval::approve_all_waiting(&mut tx, auth.id, chrono::Utc::now())
                    .await?;
            audit::record(
                &mut tx,
                audit::Who::from(&auth),
                audit::Action::SeriesApprovedAll,
                audit::Target::setting(SERIES_APPROVAL_KEY),
                serde_json::json!({ "count": approved_now }),
                audit::known_ip(ip),
            )
            .await?;
        }
    }
    let after = cs::load(&mut tx).await?;
    tx.commit().await?;
    Ok(Json(view(after, &auth, Some(approved_now))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parse_checks_types_and_ranges() {
        assert_eq!(parse(&json!({})), Ok(Changes::default()));
        assert_eq!(
            parse(
                &json!({ "parallel_courses": true, "teacher_course_limit": 3, "series_approval": false })
            ),
            Ok(Changes {
                parallel_courses: Some(true),
                teacher_course_limit: Some(3),
                series_approval: Some(false)
            })
        );
        assert_eq!(
            parse(&json!({ "teacher_course_limit": null })),
            Ok(Changes::default())
        );
        assert_eq!(
            parse(&json!({ "teacher_course_limit": 0 })),
            Err("teacher_course_limit")
        );
        assert_eq!(
            parse(&json!({ "teacher_course_limit": 11 })),
            Err("teacher_course_limit")
        );
        assert_eq!(
            parse(&json!({ "teacher_course_limit": 2.5 })),
            Err("teacher_course_limit")
        );
        assert_eq!(
            parse(&json!({ "teacher_course_limit": "2" })),
            Err("teacher_course_limit")
        );
        assert_eq!(
            parse(&json!({ "parallel_courses": "yes" })),
            Err("parallel_courses")
        );
        assert_eq!(
            parse(&json!({ "series_approval": 1 })),
            Err("series_approval")
        );
        assert_eq!(parse(&json!([])), Err("body"));
    }
}
