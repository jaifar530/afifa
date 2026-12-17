// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-049 phase B2 (plan 4.1 D12, D13, D15, D16; 4.3; contract 5): the
//! student's progress in the سورة of her مقرر, `course_focus` on
//! `GET /api/students/{id}/progress`. Derived on each request, never stored.
//!
//! - Her مقرر ([`her_seat`], D16): the مقرر of her **approved** seat; among
//!   several, the non-archived one whose teaching starts latest. A pending
//!   seat or none: no `course_focus`.
//! - Counted rows: her recitations of the مقرر's سورة, in the series (rooms)
//!   of that مقرر, graded or completed ([`RECITED`]). The آيات covered are the
//!   union of their ranges, clamped to the سورة ([`coverage`]).
//! - `other_recitations`: her rows of other سور in that مقرر's series, any
//!   status except planned. Rows in another مقرر, a free حلقة or no حلقة
//!   never count.
//! - The viewer's record scope applies to every count, as on the rest of the
//!   address ([`authz::record_scope_sql`]).

use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use super::{course_state, Course};
use crate::api::types::{CourseFocus, GradeCounts};
use crate::authz;

/// D12: a recitation counts once graded or completed. The same rule as the
/// أميرة's "last stop" (`api/handlers/rooms.rs`, the students' memory) and
/// the session summary e-mail (`notifications/session_summary.rs`). Alias
/// `rec`.
pub const RECITED: &str = "(rec.grade IS NOT NULL OR rec.plan_status = 'completed')";

/// The آيات covered by some ranges of one سورة of `total` آيات.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Coverage {
    /// How many آيات at least one range covers (overlaps counted once).
    pub covered: i32,
    /// The highest آية covered, `None` when none is.
    pub furthest: Option<i32>,
}

/// D12, D15: the union of `ranges` (`(start, end)`, both included) clamped
/// to `1..=total`. A range past the end counts up to the end; an inverted
/// range (start after end) or one wholly outside the سورة is ignored.
pub fn coverage(ranges: &[(i32, i32)], total: i32) -> Coverage {
    let mut clamped: Vec<(i32, i32)> = ranges
        .iter()
        .filter(|(s, e)| s <= e)
        .map(|&(s, e)| (s.max(1), e.min(total)))
        .filter(|(s, e)| s <= e)
        .collect();
    clamped.sort_unstable();
    let mut covered = 0;
    let mut reach = 0; // the highest آية counted so far
    for (s, e) in &clamped {
        if *e > reach {
            covered += e - (*s).max(reach + 1) + 1;
            reach = *e;
        }
    }
    Coverage {
        covered,
        furthest: (reach > 0).then_some(reach),
    }
}

/// One counted row (graded or completed, of the مقرر's سورة, in its series).
#[derive(Clone, Debug, sqlx::FromRow)]
pub struct RecitedRow {
    pub ayah_start: i32,
    pub ayah_end: i32,
    pub grade: Option<String>,
    pub created_at: DateTime<Utc>,
}

/// The figures of `course_focus` over the counted rows.
#[derive(Debug)]
pub struct Figures {
    pub coverage: Coverage,
    pub recitations: i64,
    pub grades: GradeCounts,
    /// The grade of the latest graded row (a completed row with no grade
    /// does not hide the grade before it).
    pub last_grade: Option<String>,
    /// The latest counted row.
    pub last_recited_at: Option<DateTime<Utc>>,
}

/// [`Figures`] of `rows` for a سورة of `total` آيات. On equal times the row
/// that comes later in `rows` is the latest.
pub fn figures(rows: &[RecitedRow], total: i32) -> Figures {
    let ranges: Vec<(i32, i32)> = rows.iter().map(|r| (r.ayah_start, r.ayah_end)).collect();
    let mut grades = GradeCounts {
        excellent: 0,
        good: 0,
        needs_work: 0,
        weak: 0,
    };
    let mut last_graded: Option<&RecitedRow> = None;
    let mut last: Option<&RecitedRow> = None;
    for r in rows {
        if last.is_none_or(|l| r.created_at >= l.created_at) {
            last = Some(r);
        }
        let counted = match r.grade.as_deref() {
            Some("excellent") => &mut grades.excellent,
            Some("good") => &mut grades.good,
            Some("needs_work") => &mut grades.needs_work,
            Some("weak") => &mut grades.weak,
            _ => continue,
        };
        *counted += 1;
        if last_graded.is_none_or(|l| r.created_at >= l.created_at) {
            last_graded = Some(r);
        }
    }
    Figures {
        coverage: coverage(&ranges, total),
        recitations: rows.len() as i64,
        grades,
        last_grade: last_graded.and_then(|r| r.grade.clone()),
        last_recited_at: last.map(|r| r.created_at),
    }
}

/// D16: her مقرر, as `(course, room_id, room_name)` of the seat: the مقرر of
/// her approved seat in a published series; among several, the non-archived
/// one whose teaching starts latest (an archived one only when all are).
pub async fn her_seat(
    db: &PgPool,
    student_id: Uuid,
) -> Result<Option<(Course, Uuid, String)>, sqlx::Error> {
    let seat: Option<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT c.id, r.id, r.name FROM enrollments e \
         JOIN rooms r ON r.id = e.room_id JOIN courses c ON c.id = r.course_id \
         WHERE e.student_id = $1 AND e.status = 'approved' AND c.published_at IS NOT NULL \
         ORDER BY (c.archived_at IS NULL) DESC, c.teaching_starts_on DESC, c.registration_opens_at DESC, \
         e.enrolled_at DESC, c.id \
         LIMIT 1",
    )
    .bind(student_id)
    .fetch_optional(db)
    .await?;
    let Some((course_id, room_id, room_name)) = seat else {
        return Ok(None);
    };
    Ok(super::load(db, course_id)
        .await?
        .map(|c| (c, room_id, room_name)))
}

/// `course_focus` of `student_id` seen by `actor` at `now` (contract 5):
/// `None` without an approved seat. A مقرر with no سورة gives its name, ids
/// and state, with `surah` and every figure null.
pub async fn course_focus(
    db: &PgPool,
    actor: authz::Actor,
    student_id: Uuid,
    now: DateTime<Utc>,
) -> Result<Option<CourseFocus>, sqlx::Error> {
    let Some((course, room_id, room_name)) = her_seat(db, student_id).await? else {
        return Ok(None);
    };
    let mut focus = CourseFocus {
        course_id: course.id,
        course_name: course.name_ar.clone(),
        academic_year: course.academic_year.clone(),
        state: course_state(&course, now).key(),
        room_id: Some(room_id),
        room_name: Some(room_name),
        surah: None,
        ayahs_total: None,
        ayahs_covered: None,
        furthest_ayah: None,
        recitations: None,
        grades: None,
        last_grade: None,
        last_recited_at: None,
        other_recitations: None,
    };
    let (Some(surah), Some(total)) = (course.surah, super::surah::ayahs_total(course.surah)) else {
        return Ok(Some(focus));
    };
    // $1 student, $2 the viewer's scope (NULL: none), $3 the مقرر, $4 its سورة.
    let viewer = authz::record_scope_param(actor);
    let scope = authz::record_scope_sql(actor, "rec.", "$2");
    let in_series = "rec.student_id = $1 AND rec.room_id IN (SELECT sr.id FROM rooms sr WHERE sr.course_id = $3)";
    let rows: Vec<RecitedRow> = sqlx::query_as(&format!(
        "SELECT rec.ayah_start, rec.ayah_end, rec.grade::text AS grade, rec.created_at FROM recitations rec \
         WHERE {in_series} AND rec.surah = $4 AND {RECITED} AND {scope} \
         ORDER BY rec.created_at, rec.id"
    ))
    .bind(student_id)
    .bind(viewer)
    .bind(course.id)
    .bind(i32::from(surah))
    .fetch_all(db)
    .await?;
    let other: i64 = sqlx::query_scalar(&format!(
        "SELECT COUNT(*)::bigint FROM recitations rec \
         WHERE {in_series} AND rec.surah <> $4 AND rec.plan_status IS DISTINCT FROM 'planned' AND {scope}"
    ))
    .bind(student_id)
    .bind(viewer)
    .bind(course.id)
    .bind(i32::from(surah))
    .fetch_one(db)
    .await?;
    let f = figures(&rows, total);
    focus.surah = Some(surah);
    focus.ayahs_total = Some(total);
    focus.ayahs_covered = Some(f.coverage.covered);
    focus.furthest_ayah = f.coverage.furthest;
    focus.recitations = Some(f.recitations);
    focus.grades = Some(f.grades);
    focus.last_grade = f.last_grade;
    focus.last_recited_at = f.last_recited_at;
    focus.other_recitations = Some(other);
    Ok(Some(focus))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn cov(ranges: &[(i32, i32)], total: i32) -> (i32, Option<i32>) {
        let c = coverage(ranges, total);
        (c.covered, c.furthest)
    }

    #[test]
    fn coverage_of_ranges() {
        // Nothing.
        assert_eq!(cov(&[], 30), (0, None));
        // One range, one آية.
        assert_eq!(cov(&[(1, 5)], 30), (5, Some(5)));
        assert_eq!(cov(&[(7, 7)], 30), (1, Some(7)));
        // Separate ranges, in any order.
        assert_eq!(cov(&[(10, 12), (1, 5)], 30), (8, Some(12)));
        // Touching ranges join without a gap or a double count.
        assert_eq!(cov(&[(1, 5), (6, 10)], 30), (10, Some(10)));
        // The whole سورة.
        assert_eq!(cov(&[(1, 15), (16, 30)], 30), (30, Some(30)));
    }

    #[test]
    fn coverage_counts_overlaps_once() {
        assert_eq!(cov(&[(1, 5), (3, 8)], 30), (8, Some(8)));
        assert_eq!(cov(&[(1, 10), (2, 4)], 30), (10, Some(10)));
        assert_eq!(cov(&[(1, 5), (1, 5), (1, 5)], 30), (5, Some(5)));
        assert_eq!(cov(&[(4, 6), (1, 30), (10, 20)], 30), (30, Some(30)));
        assert_eq!(cov(&[(5, 9), (1, 3), (2, 6)], 30), (9, Some(9)));
    }

    #[test]
    fn coverage_clamps_to_the_surah() {
        // Past the end: counted up to the end.
        assert_eq!(cov(&[(28, 40)], 30), (3, Some(30)));
        assert_eq!(cov(&[(1, 300)], 30), (30, Some(30)));
        // Wholly past the end, or before the first آية: ignored.
        assert_eq!(cov(&[(31, 40)], 30), (0, None));
        assert_eq!(cov(&[(-5, 0)], 30), (0, None));
        // Starting before 1: from 1.
        assert_eq!(cov(&[(0, 3)], 30), (3, Some(3)));
    }

    #[test]
    fn coverage_ignores_inverted_ranges() {
        assert_eq!(cov(&[(9, 3)], 30), (0, None));
        assert_eq!(cov(&[(9, 3), (1, 2)], 30), (2, Some(2)));
        // An inverted range is not read as its reverse.
        assert_eq!(cov(&[(40, 28)], 30), (0, None));
    }

    fn row(s: i32, e: i32, grade: Option<&str>, minute: u32) -> RecitedRow {
        RecitedRow {
            ayah_start: s,
            ayah_end: e,
            grade: grade.map(str::to_string),
            created_at: Utc.with_ymd_and_hms(2026, 12, 1, 10, minute, 0).unwrap(),
        }
    }

    #[test]
    fn figures_over_rows() {
        let f = figures(&[], 30);
        assert_eq!(
            (f.coverage.covered, f.coverage.furthest, f.recitations),
            (0, None, 0)
        );
        assert_eq!(
            (
                f.grades.excellent,
                f.grades.good,
                f.grades.needs_work,
                f.grades.weak
            ),
            (0, 0, 0, 0)
        );
        assert_eq!((f.last_grade, f.last_recited_at), (None, None));

        let rows = [
            row(1, 5, Some("good"), 0),
            row(3, 8, None, 5), // completed, no grade
            row(10, 12, Some("excellent"), 10),
            row(28, 40, Some("needs_work"), 20),
            row(13, 13, None, 30), // the latest: completed, no grade
        ];
        let f = figures(&rows, 30);
        assert_eq!(
            f.coverage,
            Coverage {
                covered: 15,
                furthest: Some(30)
            }
        );
        assert_eq!(f.recitations, 5);
        assert_eq!(
            (
                f.grades.excellent,
                f.grades.good,
                f.grades.needs_work,
                f.grades.weak
            ),
            (1, 1, 1, 0)
        );
        assert_eq!(f.last_grade.as_deref(), Some("needs_work"));
        assert_eq!(f.last_recited_at, Some(rows[4].created_at));

        // Order of the slice does not matter, except on equal times.
        let mut rev = rows.to_vec();
        rev.reverse();
        let g = figures(&rev, 30);
        assert_eq!(g.last_grade.as_deref(), Some("needs_work"));
        assert_eq!(g.last_recited_at, Some(rows[4].created_at));
        let tie = [row(1, 1, Some("weak"), 0), row(2, 2, Some("good"), 0)];
        assert_eq!(figures(&tie, 30).last_grade.as_deref(), Some("good"));
    }
}
