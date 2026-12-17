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
//!
//! Phase B3 reuses the same rule for lists, one query for many students:
//! - [`surah_totals`] (A4): the مقرر's figures over its seated students
//!   (`surah_students`, `surah_done`, `surah_average_percent`).
//! - [`progress_of`] (S2): the furthest آية of each student in her مقرر's سورة,
//!   for the مشرفة's page of an أميرة and the series' students memory.

use std::collections::HashMap;
use std::hash::Hash;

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

// ------------------------------------------------------------- phase B3 (lists)

/// The ranges of each key; a row without a range only makes its key known
/// (a seated student with nothing counted yet).
fn group_ranges<K: Eq + Hash>(
    rows: impl IntoIterator<Item = (K, Option<(i32, i32)>)>,
) -> HashMap<K, Vec<(i32, i32)>> {
    let mut out: HashMap<K, Vec<(i32, i32)>> = HashMap::new();
    for (k, range) in rows {
        let ranges = out.entry(k).or_default();
        if let Some(r) = range {
            ranges.push(r);
        }
    }
    out
}

/// A4: the figures of a مقرر's سورة over its seated students.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SurahTotals {
    /// Students with an approved seat in the مقرر.
    pub students: i64,
    /// Of those, the ones whose covered آيات equal the سورة's.
    pub done: i64,
    /// The mean of each seated student's covered / total, in whole percent
    /// (half up); `None` with no student.
    pub average_percent: Option<i64>,
}

/// [`SurahTotals`] of the covered آيات of each seated student (`0` for one
/// with nothing counted) in a سورة of `total` آيات.
pub fn surah_totals_of(covered: &[i32], total: i32) -> SurahTotals {
    let students = covered.len() as i64;
    let done = covered.iter().filter(|c| **c >= total).count() as i64;
    // Every student has the same total, so the mean of the shares is the sum
    // of the covered آيات over students × total.
    let sum: i64 = covered
        .iter()
        .map(|c| i64::from((*c).clamp(0, total)))
        .sum();
    let all = students * i64::from(total);
    SurahTotals {
        students,
        done,
        average_percent: (all > 0).then(|| (sum * 100 + all / 2) / all),
    }
}

/// A4: [`SurahTotals`] of the مقرر `course_id` whose سورة is `surah`, or
/// `None` when it has none. One query: the seated students (approved, any
/// series of the مقرر) with their counted rows (D12: graded or completed, of
/// the سورة, in the مقرر's series). Staff read it whole (no viewer scope).
pub async fn surah_totals(
    db: &PgPool,
    course_id: Uuid,
    surah: Option<i16>,
) -> Result<Option<SurahTotals>, sqlx::Error> {
    let (Some(surah), Some(total)) = (surah, super::surah::ayahs_total(surah)) else {
        return Ok(None);
    };
    let rows: Vec<(Uuid, Option<i32>, Option<i32>)> = sqlx::query_as(&format!(
        "SELECT s.student_id, rec.ayah_start, rec.ayah_end \
         FROM (SELECT DISTINCT e.student_id FROM enrollments e JOIN rooms r ON r.id = e.room_id \
               WHERE r.course_id = $1 AND e.status = 'approved') s \
         LEFT JOIN recitations rec ON rec.student_id = s.student_id AND rec.surah = $2 AND {RECITED} \
              AND rec.room_id IN (SELECT sr.id FROM rooms sr WHERE sr.course_id = $1)"
    ))
    .bind(course_id)
    .bind(i32::from(surah))
    .fetch_all(db)
    .await?;
    let by_student = group_ranges(rows.into_iter().map(|(s, a, b)| (s, a.zip(b))));
    let covered: Vec<i32> = by_student
        .values()
        .map(|ranges| coverage(ranges, total).covered)
        .collect();
    Ok(Some(surah_totals_of(&covered, total)))
}

/// S2: one student's place in her مقرر's سورة.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SurahProgress {
    /// The سورة's آيات (D15).
    pub ayahs_total: i32,
    /// What her counted rows cover; `furthest` is `None` while nothing is.
    pub coverage: Coverage,
}

/// One row of [`progress_of`]: a pair, its سورة, and one counted range
/// (none for a pair with nothing counted).
#[derive(sqlx::FromRow)]
struct PairRow {
    student_id: Uuid,
    course_id: Uuid,
    surah: i16,
    ayah_start: Option<i32>,
    ayah_end: Option<i32>,
}

/// S2: [`SurahProgress`] of each `(student, مقرر)` pair whose مقرر has a
/// سورة (pairs of a مقرر without one are absent), over her rows that
/// `actor` may see ([`authz::record_scope_sql`], as [`course_focus`] does,
/// so the same viewer reads the same figure on every page). One query.
pub async fn progress_of(
    db: &PgPool,
    actor: authz::Actor,
    pairs: &[(Uuid, Uuid)],
) -> Result<HashMap<(Uuid, Uuid), SurahProgress>, sqlx::Error> {
    let mut seen = std::collections::HashSet::new();
    let pairs: Vec<(Uuid, Uuid)> = pairs.iter().copied().filter(|p| seen.insert(*p)).collect();
    if pairs.is_empty() {
        return Ok(HashMap::new());
    }
    let students: Vec<Uuid> = pairs.iter().map(|p| p.0).collect();
    let courses: Vec<Uuid> = pairs.iter().map(|p| p.1).collect();
    // $1 students, $2 their مقررات, $3 the viewer's scope (NULL: none).
    let scope = authz::record_scope_sql(actor, "rec.", "$3");
    let rows: Vec<PairRow> = sqlx::query_as(&format!(
        "SELECT p.student_id, p.course_id, c.surah, rec.ayah_start, rec.ayah_end \
         FROM UNNEST($1::uuid[], $2::uuid[]) AS p(student_id, course_id) \
         JOIN courses c ON c.id = p.course_id AND c.surah IS NOT NULL \
         LEFT JOIN recitations rec ON rec.student_id = p.student_id AND rec.surah = c.surah AND {RECITED} \
              AND rec.room_id IN (SELECT sr.id FROM rooms sr WHERE sr.course_id = p.course_id) AND {scope}"
    ))
    .bind(&students)
    .bind(&courses)
    .bind(authz::record_scope_param(actor))
    .fetch_all(db)
    .await?;
    let mut totals: HashMap<(Uuid, Uuid), i32> = HashMap::new();
    let by_pair = group_ranges(rows.into_iter().map(|r| {
        let pair = (r.student_id, r.course_id);
        if let Some(total) = super::surah::ayahs_total(Some(r.surah)) {
            totals.insert(pair, total);
        }
        (pair, r.ayah_start.zip(r.ayah_end))
    }));
    Ok(by_pair
        .into_iter()
        .filter_map(|(pair, ranges)| {
            let total = *totals.get(&pair)?;
            Some((
                pair,
                SurahProgress {
                    ayahs_total: total,
                    coverage: coverage(&ranges, total),
                },
            ))
        })
        .collect())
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

    #[test]
    fn surah_totals_over_students() {
        // No student: nothing done, no average.
        assert_eq!(
            surah_totals_of(&[], 30),
            SurahTotals {
                students: 0,
                done: 0,
                average_percent: None
            }
        );
        // One complete, one at 12 of 30: (100% + 40%) / 2.
        assert_eq!(
            surah_totals_of(&[30, 12], 30),
            SurahTotals {
                students: 2,
                done: 1,
                average_percent: Some(70)
            }
        );
        // A student with nothing counted is 0%.
        assert_eq!(
            surah_totals_of(&[0, 0, 30], 30),
            SurahTotals {
                students: 3,
                done: 1,
                average_percent: Some(33)
            }
        );
        // Half up: 1 of 8 is 12.5% → 13; 1 of 3 is 33.3% → 33; 2 of 3 → 67.
        assert_eq!(surah_totals_of(&[1], 8).average_percent, Some(13));
        assert_eq!(surah_totals_of(&[1], 3).average_percent, Some(33));
        assert_eq!(surah_totals_of(&[2], 3).average_percent, Some(67));
        assert_eq!(surah_totals_of(&[0], 30).average_percent, Some(0));
    }

    #[test]
    fn ranges_grouped_per_key() {
        let g = group_ranges([
            ("a", Some((1, 5))),
            ("b", None),
            ("a", Some((3, 9))),
            ("c", Some((2, 2))),
        ]);
        assert_eq!(g.len(), 3);
        assert_eq!(g["a"], vec![(1, 5), (3, 9)]);
        assert!(g["b"].is_empty());
        assert_eq!(coverage(&g["a"], 30).covered, 9);
        assert_eq!(coverage(&g["b"], 30).furthest, None);
    }
}
