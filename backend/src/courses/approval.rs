// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-046 (build notes 1.6): the approval of an أميرة's series by her مشرفة,
//! while `courses.series_approval` is on (off by default).
//!
//! `rooms.series_approval` (migration 099): NULL = never under approval
//! (counts as approved), `pending`, `approved`, `returned`. A `pending` or
//! `returned` series is **not offered to students**: [`offered_to_students`]
//! (Rust) and [`OFFERED_SQL`] (SQL, alias `r`) are the one test every way into
//! a seat uses (series-choice lists, `GET /api/courses/open` counts,
//! subscribe, switch, the join and share links, staff add, approve, move).
//!
//! States ([`on_series_write`]): a series of an account with role `teacher`,
//! acted on by herself, goes to `pending` when it is created confirmed, a
//! draft of hers is confirmed, or its slot, delivery mode or place changes; a
//! name-only change keeps the state (a `returned` one goes back to `pending`:
//! she edited it). Staff acting for her (the admin, مشرفة المنصة, her مشرفة)
//! approve it by that act. A draft is never submitted. With the setting off
//! nothing changes.

use chrono::{DateTime, Utc};
use serde_json::json;
use sqlx::PgConnection;
use uuid::Uuid;

pub const PENDING: &str = "pending";
pub const APPROVED: &str = "approved";
pub const RETURNED: &str = "returned";

/// `409` for staff adding, approving or moving a student into a series that
/// is pending or returned.
pub const CODE_SERIES_NOT_APPROVED: &str = "series_not_approved";
/// `409` for a decision on a series that is not pending.
pub const CODE_SERIES_NOT_PENDING: &str = "series_not_pending";

/// In-app notice to a مشرفة: series of her أميرات wait for her decision in a
/// course: `{course_id, course_name, count, teacher_id, teacher_name,
/// room_id, room_name}`. One entry per مشرفة and course (the latest).
pub const KIND_SERIES_PENDING_APPROVAL: &str = "series_pending_approval";
/// In-app notice to the أميرة: her series was approved or returned:
/// `{room_id, room_name, course_id, course_name, decision, note}`.
pub const KIND_SERIES_APPROVAL_DECIDED: &str = "series_approval_decided";

/// The approval part of "offered to students" (alias `r`).
pub const APPROVAL_OFFERED_SQL: &str =
    "(r.series_approval IS NULL OR r.series_approval = 'approved')";

/// A series offered to students (alias `r`): confirmed, active, not waiting
/// for approval.
pub const OFFERED_SQL: &str =
    "r.series_state = 'confirmed' AND r.is_active AND (r.series_approval IS NULL OR r.series_approval = 'approved')";

/// The approval state lets students see the series (NULL or approved).
pub fn approval_offers(approval: Option<&str>) -> bool {
    matches!(approval, None | Some(APPROVED))
}

/// A series offered to students: confirmed, active, and not pending or
/// returned. The Rust twin of [`OFFERED_SQL`].
pub fn offered_to_students(
    series_state: Option<&str>,
    is_active: bool,
    approval: Option<&str>,
) -> bool {
    series_state == Some(super::SERIES_CONFIRMED) && is_active && approval_offers(approval)
}

/// What a write did to a series.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Created confirmed, or a draft confirmed.
    Confirmed,
    /// Its slot, delivery mode or place changed.
    Substantive,
    /// Only its name changed.
    NameOnly,
}

/// The state a write leads to, or `None` to leave it as it is (pure).
/// `own`: the أميرة acts on her own series; `teacher_role`: the series' account
/// has role `teacher`; `draft`: the series is (still) a draft.
pub fn next_state(
    setting_on: bool,
    teacher_role: bool,
    draft: bool,
    own: bool,
    current: Option<&str>,
    change: Change,
) -> Option<&'static str> {
    if !setting_on || !teacher_role || draft {
        return None;
    }
    match (own, change) {
        (true, Change::Confirmed | Change::Substantive) => Some(PENDING),
        (true, Change::NameOnly) => (current == Some(RETURNED)).then_some(PENDING),
        (false, Change::Confirmed | Change::Substantive) => Some(APPROVED),
        (false, Change::NameOnly) => None,
    }
}

/// Applies the approval rule after a write to `room_id` (inside the write's
/// transaction, the room row locked by the caller). Returns the new state
/// when it changed. A series going to `pending` notifies her مشرفة.
pub async fn on_series_write(
    conn: &mut PgConnection,
    room_id: Uuid,
    actor_id: Uuid,
    change: Change,
    now: DateTime<Utc>,
) -> Result<Option<&'static str>, sqlx::Error> {
    let setting_on = super::settings::series_approval(&mut *conn).await?;
    if !setting_on {
        return Ok(None);
    }
    let row: Option<(Uuid, bool, Option<String>, Option<String>)> = sqlx::query_as(
        "SELECT r.teacher_id, (u.role = 'teacher') AS teacher_role, r.series_state, r.series_approval \
         FROM rooms r JOIN users u ON u.id = r.teacher_id WHERE r.id = $1 AND r.course_id IS NOT NULL",
    )
    .bind(room_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((teacher_id, teacher_role, series_state, current)) = row else {
        return Ok(None);
    };
    let draft = series_state.as_deref() == Some(super::SERIES_DRAFT);
    let own = actor_id == teacher_id;
    let Some(next) = next_state(
        setting_on,
        teacher_role,
        draft,
        own,
        current.as_deref(),
        change,
    ) else {
        return Ok(None);
    };
    if next == PENDING {
        sqlx::query(
            "UPDATE rooms SET series_approval = 'pending', series_submitted_at = $2, series_approval_note = NULL, \
             series_approval_at = NULL, series_approval_by = NULL WHERE id = $1",
        )
        .bind(room_id)
        .bind(now)
        .execute(&mut *conn)
        .await?;
        notify_supervisors(conn, room_id, now).await?;
    } else {
        sqlx::query(
            "UPDATE rooms SET series_approval = 'approved', series_approval_note = NULL, series_approval_at = $2, \
             series_approval_by = $3 WHERE id = $1",
        )
        .bind(room_id)
        .bind(now)
        .bind(actor_id)
        .execute(&mut *conn)
        .await?;
    }
    Ok(Some(next))
}

/// One in-app line per مشرفة of the series' أميرة and course: «لديكِ حلقات
/// تنتظر موافقتكِ في مقرر …» with the number waiting from her أميرات there.
/// No e-mail (quota). An أميرة with no مشرفة: nobody (the admin and مشرفة
/// المنصة see it on the approvals list and the course page count).
pub async fn notify_supervisors(
    conn: &mut PgConnection,
    room_id: Uuid,
    now: DateTime<Utc>,
) -> Result<(), sqlx::Error> {
    let info: Option<(Uuid, String, Uuid, String, Uuid, String)> = sqlx::query_as(
        "SELECT r.id, r.name, c.id, c.name_ar, u.id, u.name FROM rooms r \
         JOIN courses c ON c.id = r.course_id JOIN users u ON u.id = r.teacher_id WHERE r.id = $1",
    )
    .bind(room_id)
    .fetch_optional(&mut *conn)
    .await?;
    let Some((room_id, room_name, course_id, course_name, teacher_id, teacher_name)) = info else {
        return Ok(());
    };
    let supervisors: Vec<Uuid> = sqlx::query_scalar(
        "SELECT ts.supervisor_id FROM teacher_supervision ts WHERE ts.teacher_id = $1 ORDER BY ts.supervisor_id",
    )
    .bind(teacher_id)
    .fetch_all(&mut *conn)
    .await?;
    for sup in supervisors {
        let count: i64 = sqlx::query_scalar(
            "SELECT COUNT(*)::bigint FROM rooms r JOIN teacher_supervision ts ON ts.teacher_id = r.teacher_id \
             WHERE ts.supervisor_id = $1 AND r.course_id = $2 AND r.series_approval = 'pending'",
        )
        .bind(sup)
        .bind(course_id)
        .fetch_one(&mut *conn)
        .await?;
        crate::in_app::notify_latest(
            conn,
            sup,
            KIND_SERIES_PENDING_APPROVAL,
            json!({
                "course_id": course_id, "course_name": course_name, "count": count,
                "teacher_id": teacher_id, "teacher_name": teacher_name,
                "room_id": room_id, "room_name": room_name,
            }),
            &format!("series_pending_approval:{course_id}"),
            now,
        )
        .await?;
    }
    Ok(())
}

/// The series' name and approval state, read in the caller's transaction
/// (the room row locked by the caller).
pub async fn name_and_state(
    conn: &mut PgConnection,
    room_id: Uuid,
) -> Result<(String, Option<String>), sqlx::Error> {
    sqlx::query_as("SELECT name, series_approval FROM rooms WHERE id = $1")
        .bind(room_id)
        .fetch_one(&mut *conn)
        .await
}

/// Turning the setting off: every pending or returned series becomes
/// approved by `actor_id`, in one statement. Returns how many.
pub async fn approve_all_waiting(
    conn: &mut PgConnection,
    actor_id: Uuid,
    now: DateTime<Utc>,
) -> Result<i64, sqlx::Error> {
    let n = sqlx::query(
        "UPDATE rooms SET series_approval = 'approved', series_approval_at = $2, series_approval_by = $1 \
         WHERE series_approval IN ('pending', 'returned')",
    )
    .bind(actor_id)
    .bind(now)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    Ok(n as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offered() {
        assert!(offered_to_students(Some("confirmed"), true, None));
        assert!(offered_to_students(Some("confirmed"), true, Some(APPROVED)));
        assert!(!offered_to_students(Some("confirmed"), true, Some(PENDING)));
        assert!(!offered_to_students(
            Some("confirmed"),
            true,
            Some(RETURNED)
        ));
        assert!(!offered_to_students(Some("draft"), true, None));
        assert!(!offered_to_students(Some("confirmed"), false, None));
        assert!(!offered_to_students(None, true, None));
    }

    #[test]
    fn states() {
        use Change::*;
        // Off, a مشرفة's own series, a draft: nothing.
        assert_eq!(next_state(false, true, false, true, None, Confirmed), None);
        assert_eq!(next_state(true, false, false, true, None, Confirmed), None);
        assert_eq!(next_state(true, true, true, true, None, Substantive), None);
        // Hers.
        assert_eq!(
            next_state(true, true, false, true, None, Confirmed),
            Some(PENDING)
        );
        assert_eq!(
            next_state(true, true, false, true, Some(APPROVED), Substantive),
            Some(PENDING)
        );
        assert_eq!(
            next_state(true, true, false, true, Some(APPROVED), NameOnly),
            None
        );
        assert_eq!(
            next_state(true, true, false, true, Some(PENDING), NameOnly),
            None
        );
        assert_eq!(
            next_state(true, true, false, true, Some(RETURNED), NameOnly),
            Some(PENDING)
        );
        // Staff for her.
        assert_eq!(
            next_state(true, true, false, false, None, Confirmed),
            Some(APPROVED)
        );
        assert_eq!(
            next_state(true, true, false, false, Some(PENDING), Substantive),
            Some(APPROVED)
        );
        assert_eq!(
            next_state(true, true, false, false, Some(PENDING), NameOnly),
            None
        );
    }
}
