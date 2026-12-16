// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-046: the course settings (build notes 1.2). Rows of `app_settings`; a
//! missing row is the default. Read and changed through
//! `/api/admin/course-settings` (`api/handlers/course_settings.rs`).

/// Several مقررات may run in the same weeks (`course_overlap` is skipped).
/// Super admin only (`Permission::AppSettings`).
pub const PARALLEL_KEY: &str = "courses.parallel";
pub const PARALLEL_DEFAULT: bool = false;

/// How many non-archived courses of one year an أميرة (role teacher) may hold
/// confirmed series in. Enforced by phase B2.
pub const TEACHER_COURSE_LIMIT_KEY: &str = "courses.teacher_course_limit";
pub const TEACHER_COURSE_LIMIT_DEFAULT: i64 = 1;
pub const TEACHER_COURSE_LIMIT_MIN: i64 = 1;
pub const TEACHER_COURSE_LIMIT_MAX: i64 = 10;

/// The أميرة's series go through her مشرفة's approval. Enforced by phase B2.
pub const SERIES_APPROVAL_KEY: &str = "courses.series_approval";
pub const SERIES_APPROVAL_DEFAULT: bool = false;

/// The three values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CourseSettings {
    pub parallel_courses: bool,
    pub teacher_course_limit: i64,
    pub series_approval: bool,
}

/// `courses.parallel`.
pub async fn parallel<'e, E: sqlx::PgExecutor<'e>>(db: E) -> Result<bool, sqlx::Error> {
    crate::app_settings::get_bool(db, PARALLEL_KEY, PARALLEL_DEFAULT).await
}

/// `courses.teacher_course_limit`, clamped to its range.
pub async fn teacher_course_limit<'e, E: sqlx::PgExecutor<'e>>(db: E) -> Result<i64, sqlx::Error> {
    let v =
        crate::app_settings::get_i64(db, TEACHER_COURSE_LIMIT_KEY, TEACHER_COURSE_LIMIT_DEFAULT)
            .await?;
    Ok(v.clamp(TEACHER_COURSE_LIMIT_MIN, TEACHER_COURSE_LIMIT_MAX))
}

/// `courses.series_approval`.
pub async fn series_approval<'e, E: sqlx::PgExecutor<'e>>(db: E) -> Result<bool, sqlx::Error> {
    crate::app_settings::get_bool(db, SERIES_APPROVAL_KEY, SERIES_APPROVAL_DEFAULT).await
}

/// All three.
pub async fn load(conn: &mut sqlx::PgConnection) -> Result<CourseSettings, sqlx::Error> {
    Ok(CourseSettings {
        parallel_courses: parallel(&mut *conn).await?,
        teacher_course_limit: teacher_course_limit(&mut *conn).await?,
        series_approval: series_approval(&mut *conn).await?,
    })
}
