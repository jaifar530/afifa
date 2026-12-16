// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-046 (build notes 1.4, 1.5): the أميرة's hour and the limit of مقررات.
//!
//! - **Hour** ([`time_clash`]): a series' weekly slot may not meet another
//!   confirmed, active series of the same teaching account (any course, this
//!   one included) whose course is not archived and whose teaching dates
//!   overlap the target course's (inclusive). Meet = same weekday and the
//!   `[start, start + duration)` ranges intersect. Checked on create (draft or
//!   not), on a slot change and on confirm, whoever acts; every teaching
//!   account (أميرة and مشرفة who teaches). Acts whatever `courses.parallel`
//!   says.
//! - **Limit** ([`course_limit`]): an account with role `teacher` holds
//!   confirmed series in at most `courses.teacher_course_limit` non-archived
//!   courses of one academic year. Checked when a series becomes confirmed
//!   (create without draft, confirm), whoever acts. Drafts do not count.
//!   Lowering the limit removes nothing. A مشرفة who teaches is not bound.
//!
//! Both run in the series transaction after [`lock_teacher`], so two creates
//! at once in two courses cannot both pass.

use axum::http::StatusCode;
use serde::Serialize;
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

use super::schedule::Slot;
use super::Course;
use crate::api::coded_error::CodedError;

pub const CODE_TEACHER_TIME_CLASH: &str = "teacher_time_clash";
pub const CODE_TEACHER_COURSE_LIMIT: &str = "teacher_course_limit";

/// Locks the teaching account's `users` row (`FOR NO KEY UPDATE`: two series
/// writes for her wait for each other; foreign-key checks elsewhere do not).
pub async fn lock_teacher(conn: &mut PgConnection, teacher_id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT 1 FROM users WHERE id = $1 FOR NO KEY UPDATE")
        .bind(teacher_id)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// The series of hers that holds the hour.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub struct Clash {
    pub series_id: Uuid,
    pub series_name: String,
    pub course_id: Uuid,
    pub course_name: String,
}

impl Clash {
    /// `409 teacher_time_clash` with `{series_id, series_name, course_id,
    /// course_name}`.
    pub fn error(&self) -> CodedError {
        CodedError::new(StatusCode::CONFLICT, CODE_TEACHER_TIME_CLASH)
            .with("series_id", self.series_id.to_string())
            .with("series_name", self.series_name.clone())
            .with("course_id", self.course_id.to_string())
            .with("course_name", self.course_name.clone())
    }
}

/// Do two weekly slots meet? Same weekday and intersecting minutes (pure).
pub fn slots_meet(a: Slot, b: Slot) -> bool {
    let (a0, a1) = (
        i32::from(a.start_minute),
        i32::from(a.start_minute) + a.duration_minutes,
    );
    let (b0, b1) = (
        i32::from(b.start_minute),
        i32::from(b.start_minute) + b.duration_minutes,
    );
    a.weekday == b.weekday && a0 < b1 && b0 < a1
}

/// Another confirmed series of `teacher_id` that meets `slot` in a course
/// whose teaching dates overlap `course`'s (`except`: the series itself).
pub async fn time_clash(
    conn: &mut PgConnection,
    teacher_id: Uuid,
    course: &Course,
    slot: Slot,
    except: Option<Uuid>,
) -> Result<Option<Clash>, sqlx::Error> {
    sqlx::query_as(
        "SELECT r.id AS series_id, r.name AS series_name, c.id AS course_id, c.name_ar AS course_name \
         FROM rooms r JOIN courses c ON c.id = r.course_id \
         WHERE r.teacher_id = $1 AND r.series_state = 'confirmed' AND r.is_active AND c.archived_at IS NULL \
         AND ($2::uuid IS NULL OR r.id <> $2) \
         AND c.teaching_starts_on <= $4 AND $3 <= c.teaching_ends_on \
         AND r.series_weekday = $5 \
         AND r.series_start_minute::int < $6::int + $7::int \
         AND $6::int < r.series_start_minute::int + r.series_duration_minutes \
         ORDER BY c.sort_order, c.registration_opens_at, r.series_start_minute, r.id LIMIT 1",
    )
    .bind(teacher_id)
    .bind(except)
    .bind(course.teaching_starts_on)
    .bind(course.teaching_ends_on)
    .bind(slot.weekday)
    .bind(i32::from(slot.start_minute))
    .bind(slot.duration_minutes)
    .fetch_optional(&mut *conn)
    .await
}

/// `Err(409 teacher_time_clash)` when [`time_clash`] finds one.
pub async fn check_hour(
    conn: &mut PgConnection,
    teacher_id: Uuid,
    course: &Course,
    slot: Slot,
    except: Option<Uuid>,
) -> Result<(), CodedError> {
    match time_clash(conn, teacher_id, course, slot, except).await? {
        Some(c) => Err(c.error()),
        None => Ok(()),
    }
}

/// A course of the limit's refusal.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, sqlx::FromRow)]
pub struct LimitCourse {
    pub id: Uuid,
    pub name_ar: String,
}

/// The other non-archived courses of `course`'s year where `teacher_id`
/// holds a confirmed, active series.
pub async fn other_courses_in_year(
    conn: &mut PgConnection,
    teacher_id: Uuid,
    course: &Course,
) -> Result<Vec<LimitCourse>, sqlx::Error> {
    sqlx::query_as(
        "SELECT c.id, c.name_ar FROM courses c \
         WHERE c.academic_year_id = $2 AND c.id <> $3 AND c.archived_at IS NULL \
         AND EXISTS (SELECT 1 FROM rooms r WHERE r.course_id = c.id AND r.teacher_id = $1 \
                     AND r.series_state = 'confirmed' AND r.is_active) \
         ORDER BY c.sort_order, c.registration_opens_at, c.name_ar, c.id",
    )
    .bind(teacher_id)
    .bind(course.academic_year_id)
    .bind(course.id)
    .fetch_all(&mut *conn)
    .await
}

/// The limit's refusal (`409 teacher_course_limit {limit, courses: [{id,
/// name_ar}]}`) for a new confirmed series of `teacher_id` in `course`, when
/// an account with role `teacher` already holds confirmed series in `limit`
/// other courses of the year; `None` otherwise (other roles always). Phase R:
/// also answers `limit_reached` on `GET /api/courses/open`, so the website
/// shows exactly what the server will refuse.
pub async fn limit_refusal(
    conn: &mut PgConnection,
    teacher_id: Uuid,
    course: &Course,
) -> Result<Option<CodedError>, sqlx::Error> {
    let bound: Option<bool> =
        sqlx::query_scalar("SELECT role = 'teacher' FROM users WHERE id = $1")
            .bind(teacher_id)
            .fetch_optional(&mut *conn)
            .await?;
    if bound != Some(true) {
        return Ok(None);
    }
    let limit = super::settings::teacher_course_limit(&mut *conn).await?;
    let others = other_courses_in_year(conn, teacher_id, course).await?;
    if (others.len() as i64) >= limit {
        return Ok(Some(
            CodedError::new(StatusCode::CONFLICT, CODE_TEACHER_COURSE_LIMIT)
                .with("limit", limit)
                .with("courses", json!(others)),
        ));
    }
    Ok(None)
}

/// `Err(409 teacher_course_limit)` when [`limit_refusal`] finds one.
pub async fn check_limit(
    conn: &mut PgConnection,
    teacher_id: Uuid,
    course: &Course,
) -> Result<(), CodedError> {
    match limit_refusal(conn, teacher_id, course).await? {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(weekday: i16, start_minute: i16, duration_minutes: i32) -> Slot {
        Slot {
            weekday,
            start_minute,
            duration_minutes,
        }
    }

    #[test]
    fn meet() {
        assert!(slots_meet(s(1, 600, 60), s(1, 600, 60)));
        assert!(slots_meet(s(1, 600, 60), s(1, 630, 60)));
        assert!(slots_meet(s(1, 630, 60), s(1, 600, 60)));
        // Touching ends do not meet.
        assert!(!slots_meet(s(1, 600, 60), s(1, 660, 60)));
        assert!(!slots_meet(s(1, 660, 60), s(1, 600, 60)));
        assert!(!slots_meet(s(1, 600, 60), s(2, 600, 60)));
        assert!(slots_meet(s(3, 1380, 60), s(3, 1430, 30)));
    }
}
