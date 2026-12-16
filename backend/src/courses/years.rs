// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-046: academic years (migration 098; build notes 1.1, 1.3).
//!
//! A year is a small record (its name only). Every مقرر belongs to one; a
//! student holds at most one pending or approved seat among the series of
//! one year (the unique index `enrollments_one_seat_per_year`). Years have a
//! normalised key ([`key`]) so «1448», «١٤٤٨هـ» and « 1448 » are one year:
//! the SQL function `academic_year_key` of migration 098 implements the same
//! rule, and a test compares both.
//!
//! `courses.academic_year` (text) stays, kept equal to the year's name by the
//! server (course create and update, year rename).

use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::PgConnection;
use uuid::Uuid;

/// Serialises every write that makes or renames a year (two requests with
/// the same new name make one year).
pub const YEAR_WRITE_LOCK: i64 = 0x4146_3034_3601;

/// Name length: 1..40 characters (the text policy applies too).
pub const NAME_MAX: usize = 40;

/// The refusal codes of the years.
pub const CODE_YEAR_EXISTS: &str = "year_exists";
pub const CODE_YEAR_REQUIRED: &str = "year_required";
pub const CODE_TWO_SEATS_IN_YEAR: &str = "two_seats_in_year";

/// The index of migration 098.
pub const ONE_SEAT_PER_YEAR_INDEX: &str = "enrollments_one_seat_per_year";

/// Whitespace as Rust's `char::is_whitespace` (Unicode `White_Space`), the
/// same list as the SQL function's bracket expression.
fn is_space(c: char) -> bool {
    c.is_whitespace()
}

/// The normalised key of a year text: lower case; Arabic-Indic (٠-٩) and
/// Persian (۰-۹) digits to Western; tatweel (ـ) removed; every whitespace
/// removed; one trailing «ه» (what is left of «هـ») removed.
pub fn key(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.to_lowercase().chars() {
        let c = match c {
            '\u{0660}'..='\u{0669}' => char::from(b'0' + (c as u32 - 0x0660) as u8),
            '\u{06F0}'..='\u{06F9}' => char::from(b'0' + (c as u32 - 0x06F0) as u8),
            c => c,
        };
        if c == 'ـ' || is_space(c) {
            continue;
        }
        out.push(c);
    }
    if let Some(stripped) = out.strip_suffix('ه') {
        out.truncate(stripped.len());
    }
    out
}

/// An `academic_years` row.
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct AcademicYear {
    pub id: Uuid,
    pub name: String,
    pub created_at: DateTime<Utc>,
}

/// A year with its figures (`GET /api/admin/academic-years`).
#[derive(Clone, Debug, Serialize, sqlx::FromRow)]
pub struct YearSummary {
    pub id: Uuid,
    pub name: String,
    /// Every course of the year (archived ones too).
    pub courses_count: i64,
    /// Confirmed series of its courses.
    pub series_count: i64,
    /// Approved seats in its courses.
    pub enrolled_count: i64,
    pub created_at: DateTime<Utc>,
}

/// Takes [`YEAR_WRITE_LOCK`] for the rest of the transaction.
pub async fn lock(conn: &mut PgConnection) -> Result<(), sqlx::Error> {
    sqlx::query("SELECT pg_advisory_xact_lock($1)")
        .bind(YEAR_WRITE_LOCK)
        .execute(&mut *conn)
        .await?;
    Ok(())
}

/// One year by id.
pub async fn load<'e, E: sqlx::PgExecutor<'e>>(
    db: E,
    id: Uuid,
) -> Result<Option<AcademicYear>, sqlx::Error> {
    sqlx::query_as("SELECT id, name, created_at FROM academic_years WHERE id = $1")
        .bind(id)
        .fetch_optional(db)
        .await
}

/// The year whose key is the key of `name` (computed by the database's
/// `academic_year_key`, the one source of the stored keys).
pub async fn find_by_name<'e, E: sqlx::PgExecutor<'e>>(
    db: E,
    name: &str,
) -> Result<Option<AcademicYear>, sqlx::Error> {
    sqlx::query_as(
        "SELECT id, name, created_at FROM academic_years WHERE name_key = academic_year_key($1)",
    )
    .bind(name)
    .fetch_optional(db)
    .await
}

/// The year whose key matches `name`, or a new one named `name` (trimmed;
/// the caller checked it). Takes [`YEAR_WRITE_LOCK`]. `true` when made now.
pub async fn find_or_create(
    conn: &mut PgConnection,
    name: &str,
    created_by: Option<Uuid>,
) -> Result<(AcademicYear, bool), sqlx::Error> {
    lock(conn).await?;
    if let Some(y) = find_by_name(&mut *conn, name).await? {
        return Ok((y, false));
    }
    let y = insert(conn, name, created_by).await?;
    Ok((y, true))
}

/// Inserts a year (the caller holds the lock and checked the key is free).
pub async fn insert(
    conn: &mut PgConnection,
    name: &str,
    created_by: Option<Uuid>,
) -> Result<AcademicYear, sqlx::Error> {
    sqlx::query_as(
        "INSERT INTO academic_years (name, name_key, created_by) \
         VALUES (btrim($1), academic_year_key($1), $2) RETURNING id, name, created_at",
    )
    .bind(name)
    .bind(created_by)
    .fetch_one(&mut *conn)
    .await
}

/// Renames a year and writes its name into every course's text. The caller
/// holds the lock and checked the key is free (or the year's own).
pub async fn rename(
    conn: &mut PgConnection,
    id: Uuid,
    name: &str,
) -> Result<Option<AcademicYear>, sqlx::Error> {
    let y: Option<AcademicYear> = sqlx::query_as(
        "UPDATE academic_years SET name = btrim($2), name_key = academic_year_key($2) \
         WHERE id = $1 RETURNING id, name, created_at",
    )
    .bind(id)
    .bind(name)
    .fetch_optional(&mut *conn)
    .await?;
    if y.is_some() {
        sqlx::query(
            "UPDATE courses SET academic_year = $2, updated_at = NOW() WHERE academic_year_id = $1 AND academic_year <> $2",
        )
        .bind(id)
        .bind(name.trim())
        .execute(&mut *conn)
        .await?;
    }
    Ok(y)
}

/// Every year with its figures, newest first: by key descending, then the
/// newest made first.
pub async fn list<'e, E: sqlx::PgExecutor<'e>>(db: E) -> Result<Vec<YearSummary>, sqlx::Error> {
    sqlx::query_as(
        "SELECT y.id, y.name, \
           (SELECT COUNT(*) FROM courses c WHERE c.academic_year_id = y.id)::bigint AS courses_count, \
           (SELECT COUNT(*) FROM rooms r JOIN courses c ON c.id = r.course_id \
              WHERE c.academic_year_id = y.id AND r.series_state = 'confirmed')::bigint AS series_count, \
           (SELECT COUNT(*) FROM enrollments e WHERE e.academic_year_id = y.id AND e.status = 'approved')::bigint \
              AS enrolled_count, \
           y.created_at \
         FROM academic_years y ORDER BY y.name_key DESC, y.created_at DESC, y.id",
    )
    .fetch_all(db)
    .await
}

/// How many students would hold two pending or approved seats in
/// `target_year` if the series of `course_id` moved into it: those with a
/// seat in the course and another in a different course of that year.
pub async fn students_with_two_seats(
    conn: &mut PgConnection,
    course_id: Uuid,
    target_year: Uuid,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(DISTINCT e.student_id)::bigint FROM enrollments e \
         JOIN rooms r ON r.id = e.room_id \
         WHERE r.course_id = $1 AND e.status IN ('pending', 'approved') \
         AND EXISTS (SELECT 1 FROM enrollments o JOIN rooms ro ON ro.id = o.room_id \
                     JOIN courses co ON co.id = ro.course_id \
                     WHERE o.student_id = e.student_id AND o.status IN ('pending', 'approved') \
                     AND co.academic_year_id = $2 AND co.id <> $1)",
    )
    .bind(course_id)
    .bind(target_year)
    .fetch_one(&mut *conn)
    .await
}

/// Merging two years: how many students hold a pending or approved seat in
/// both (each would end with two seats in one year).
pub async fn students_in_both(conn: &mut PgConnection, a: Uuid, b: Uuid) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT COUNT(*)::bigint FROM (SELECT e.student_id FROM enrollments e \
         WHERE e.academic_year_id IN ($1, $2) AND e.status IN ('pending', 'approved') \
         GROUP BY e.student_id HAVING COUNT(DISTINCT e.academic_year_id) > 1) x",
    )
    .bind(a)
    .bind(b)
    .fetch_one(&mut *conn)
    .await
}

/// Is this database error a violation of [`ONE_SEAT_PER_YEAR_INDEX`]?
pub fn is_one_seat_violation(e: &sqlx::Error) -> bool {
    e.as_database_error().is_some_and(|db| {
        db.code().as_deref() == Some("23505") && db.constraint() == Some(ONE_SEAT_PER_YEAR_INDEX)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(key("1448"), "1448");
        assert_eq!(key("١٤٤٨هـ"), "1448");
        assert_eq!(key("1448 هـ"), "1448");
        assert_eq!(key(" 1448 "), "1448");
        assert_eq!(key("١٤٤٨ ه"), "1448");
        assert_eq!(key("۱۴۴۸"), "1448");
        assert_eq!(key("1447-1448"), "1447-1448");
        assert_eq!(key("١٤٤٧ - ١٤٤٨"), "1447-1448");
        assert_eq!(key("2026/2027"), "2026/2027");
        assert_eq!(key("AY 2026"), "ay2026");
        // Only one trailing «ه» goes; one inside stays.
        assert_eq!(key("ههه"), "هه");
        assert_eq!(key("هـ1448"), "ه1448");
        assert_ne!(key("1448"), key("1449"));
    }
}
