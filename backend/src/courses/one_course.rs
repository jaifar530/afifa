// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-049 (D17, D19): one مقرر a year.
//!
//! While `courses.parallel` is off (the default, «مقرر واحد في العام») a
//! second **non-archived** مقرر in one academic year is refused
//! (`409 year_has_course` with the `course_id` and `course_name` of the one
//! already there). The row itself and archived rows never count. The callers
//! (create, clone, the year copy, update when the year changes, unarchive,
//! the year merge) hold [`super::COURSE_WRITE_LOCK`], so two requests at once
//! make one مقرر. On (several) nothing new is refused (AF-046).
//!
//! Turning the setting off while a year already holds two non-archived
//! مقررات is refused (`409 several_courses_in_year` with `years`).

use axum::http::StatusCode;
use serde::Serialize;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::api::coded_error::CodedError;

pub const CODE_YEAR_HAS_COURSE: &str = "year_has_course";
pub const CODE_SEVERAL_COURSES_IN_YEAR: &str = "several_courses_in_year";

/// The first non-archived course of `year_id` other than `except` (in the
/// open order), as `(id, name_ar)`.
pub async fn other_course_in_year(
    conn: &mut PgConnection,
    year_id: Uuid,
    except: Option<Uuid>,
) -> Result<Option<(Uuid, String)>, sqlx::Error> {
    sqlx::query_as(&format!(
        "SELECT c.id, c.name_ar FROM courses c WHERE c.academic_year_id = $1 AND c.archived_at IS NULL \
         AND ($2::uuid IS NULL OR c.id <> $2) ORDER BY {} LIMIT 1",
        super::OPEN_ORDER
    ))
    .bind(year_id)
    .bind(except)
    .fetch_optional(&mut *conn)
    .await
}

/// `409 year_has_course` naming the course already in the year.
pub fn year_has_course(course_id: Uuid, course_name: &str) -> CodedError {
    CodedError::new(StatusCode::CONFLICT, CODE_YEAR_HAS_COURSE)
        .with("course_id", course_id.to_string())
        .with("course_name", course_name.to_string())
}

/// D17: while `courses.parallel` is off, refuses a course (new, or `except`
/// coming into the year) in `year_id` when another non-archived one is
/// there. The caller holds the courses' lock.
pub async fn check(
    conn: &mut PgConnection,
    year_id: Uuid,
    except: Option<Uuid>,
) -> Result<(), CodedError> {
    if super::settings::parallel(&mut *conn).await? {
        return Ok(());
    }
    match other_course_in_year(conn, year_id, except).await? {
        Some((id, name)) => Err(year_has_course(id, &name)),
        None => Ok(()),
    }
}

/// D17, the year merge: while `courses.parallel` is off, refuses moving the
/// courses of `from_year` into `into_year` when the move brings at least one
/// non-archived course and the year would then hold two or more. The course
/// named is the first non-archived one of `into_year`, else of `from_year`.
pub async fn check_merge(
    conn: &mut PgConnection,
    from_year: Uuid,
    into_year: Uuid,
) -> Result<(), CodedError> {
    if super::settings::parallel(&mut *conn).await? {
        return Ok(());
    }
    let (moving, staying): (i64, i64) = sqlx::query_as(
        "SELECT COUNT(*) FILTER (WHERE academic_year_id = $1)::bigint, \
         COUNT(*) FILTER (WHERE academic_year_id = $2)::bigint \
         FROM courses WHERE archived_at IS NULL AND academic_year_id IN ($1, $2)",
    )
    .bind(from_year)
    .bind(into_year)
    .fetch_one(&mut *conn)
    .await?;
    if moving == 0 || moving + staying < 2 {
        return Ok(());
    }
    let named = match other_course_in_year(conn, into_year, None).await? {
        Some(c) => Some(c),
        None => other_course_in_year(conn, from_year, None).await?,
    };
    match named {
        Some((id, name)) => Err(year_has_course(id, &name)),
        None => Ok(()),
    }
}

/// One year that holds two or more non-archived courses (D19).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SeveralYear {
    pub id: Uuid,
    pub name: String,
    /// The Arabic names of its non-archived courses, in the open order.
    pub courses: Vec<String>,
}

/// D19: every year holding two or more non-archived courses, newest first
/// (the years list's order).
pub async fn years_with_several(conn: &mut PgConnection) -> Result<Vec<SeveralYear>, sqlx::Error> {
    let rows: Vec<(Uuid, String, String)> = sqlx::query_as(&format!(
        "SELECT y.id, y.name, c.name_ar FROM academic_years y JOIN courses c ON c.academic_year_id = y.id \
         WHERE c.archived_at IS NULL AND (SELECT COUNT(*) FROM courses o \
           WHERE o.academic_year_id = y.id AND o.archived_at IS NULL) > 1 \
         ORDER BY y.name_key DESC, y.created_at DESC, y.id, {}",
        super::OPEN_ORDER
    ))
    .fetch_all(&mut *conn)
    .await?;
    let mut out: Vec<SeveralYear> = Vec::new();
    for (id, name, course) in rows {
        match out.last_mut() {
            Some(y) if y.id == id => y.courses.push(course),
            _ => out.push(SeveralYear {
                id,
                name,
                courses: vec![course],
            }),
        }
    }
    Ok(out)
}

/// `409 several_courses_in_year` with `years`.
pub fn several_courses_in_year(years: &[SeveralYear]) -> CodedError {
    CodedError::new(StatusCode::CONFLICT, CODE_SEVERAL_COURSES_IN_YEAR)
        .with("years", serde_json::to_value(years).unwrap_or_default())
}
