// SPDX-License-Identifier: AGPL-3.0-or-later
//! AF-062: deleting a أميرة who still has حلقات (rooms), from the admin's
//! delete dialog. Two ways, both inside the delete's one transaction:
//!
//! - **Move** (`move_rooms_to`, the recommended way): every room of hers,
//!   active or archived, gets the other teaching account as its teacher, with
//!   all its sessions (past and future: a session has no teacher of its own,
//!   it follows its room), enrolments, recitations, attendance and
//!   certificates. What she made inside those rooms that is keyed to her
//!   account and would otherwise vanish with it moves too: the share and
//!   invitation links of the rooms (`share_links.created_by` cascades) and
//!   her drawings on their boards (`session_strokes.created_by` has no
//!   `ON DELETE`, so it would block the delete). A confirmed course series
//!   may not meet another confirmed series of the new أميرة at the same hour
//!   (AF-046, `409 teacher_time_clash`); the course limit is not checked (it
//!   only bounds new confirmations).
//! - **Delete** (`delete_rooms`): only for rooms with no record worth keeping
//!   (no held حلقة, recitation, attendance row, certificate or recording;
//!   `409 rooms_have_history` otherwise), and only for whoever may purge a
//!   room (`room_purge`, the super admin). Sessions, enrolments, schedules,
//!   share links and the rest of the rooms' rows go with them.
//!
//! Google (decision, AF-062): her Google grant is revoked with the account
//! (as before). Calendar events Afifa already made in her calendar, and Meet
//! rooms made in her account, stay where they are: the jobs and links that
//! could reach them belong to her account and go with it, the same as when a
//! أميرة disconnects Google. Afifa stops offering their links: the Google-made
//! Meet links of moved rooms are cleared (AF-035 "the series gets another
//! أميرة"), calendar-made Meet rooms go back to the Afifa audio room unless
//! the new أميرة has Google connected, and a calendar sync is queued in the
//! new أميرة's calendar (a no-op without a connection).

use std::collections::BTreeSet;

use axum::http::StatusCode;
use serde::Serialize;
use sqlx::PgConnection;
use uuid::Uuid;

use crate::api::coded_error::CodedError;
use crate::authz::{self, Role};

pub const CODE_TEACHER_HAS_ROOMS: &str = "teacher_has_rooms";
pub const CODE_ROOM_OPTIONS_CONFLICT: &str = "room_options_conflict";
pub const CODE_INVALID_MOVE_TARGET: &str = "invalid_move_target";
pub const CODE_ROOMS_HAVE_HISTORY: &str = "rooms_have_history";
pub const CODE_DELETE_ROOMS_FORBIDDEN: &str = "delete_rooms_forbidden";
pub const CODE_TEACHER_SESSION_LIVE: &str = "teacher_session_live";

/// Why the rooms may not be deleted (the order the dialog lists them in).
pub const REASON_HELD_SESSIONS: &str = "held_sessions";
pub const REASON_RECITATIONS: &str = "recitations";
pub const REASON_ATTENDANCE: &str = "attendance";
pub const REASON_CERTIFICATES: &str = "certificates";
pub const REASON_RECORDINGS: &str = "recordings";

/// What one room holds, for the dialog and for the delete's guard.
#[derive(Debug, Clone, Default, Serialize, sqlx::FromRow)]
pub struct RoomFacts {
    pub id: Uuid,
    pub name: String,
    pub is_active: bool,
    /// Approved enrolments.
    pub students: i64,
    /// Pending enrolment requests.
    pub pending: i64,
    /// Sessions still to come (scheduled, not started, time not reached).
    pub sessions_upcoming: i64,
    /// Sessions that started, ran, or have a confirmed or «لم تُعقد» sheet,
    /// or whose time has come (the AF-024 series rule of "history").
    pub sessions_held: i64,
    pub recitations: i64,
    pub attendance: i64,
    /// Certificates of any state that name this room.
    pub certificates: i64,
    pub recordings: i64,
    /// Google Calendar events Afifa made for this room.
    pub google_events: i64,
    /// A session of the room runs now.
    pub live: bool,
}

impl RoomFacts {
    /// The reasons this room may not be deleted (empty: it may).
    pub fn delete_blockers(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.sessions_held > 0 || self.live {
            out.push(REASON_HELD_SESSIONS);
        }
        if self.recitations > 0 {
            out.push(REASON_RECITATIONS);
        }
        if self.attendance > 0 {
            out.push(REASON_ATTENDANCE);
        }
        if self.certificates > 0 {
            out.push(REASON_CERTIFICATES);
        }
        if self.recordings > 0 {
            out.push(REASON_RECORDINGS);
        }
        out
    }
}

/// The reasons none of `rooms` may be deleted, each once, in the fixed order.
pub fn delete_blockers(rooms: &[RoomFacts]) -> Vec<&'static str> {
    let found: BTreeSet<&'static str> = rooms.iter().flat_map(|r| r.delete_blockers()).collect();
    [
        REASON_HELD_SESSIONS,
        REASON_RECITATIONS,
        REASON_ATTENDANCE,
        REASON_CERTIFICATES,
        REASON_RECORDINGS,
    ]
    .into_iter()
    .filter(|r| found.contains(r))
    .collect()
}

/// Totals over all rooms (the `id`/`name` of the result are empty).
pub fn totals(rooms: &[RoomFacts]) -> RoomFacts {
    let mut t = RoomFacts::default();
    for r in rooms {
        t.students += r.students;
        t.pending += r.pending;
        t.sessions_upcoming += r.sessions_upcoming;
        t.sessions_held += r.sessions_held;
        t.recitations += r.recitations;
        t.attendance += r.attendance;
        t.certificates += r.certificates;
        t.recordings += r.recordings;
        t.google_events += r.google_events;
        t.live |= r.live;
    }
    t
}

const FACTS_SQL: &str = "SELECT r.id, r.name, r.is_active, \
     (SELECT COUNT(*) FROM enrollments e WHERE e.room_id = r.id AND e.status = 'approved') AS students, \
     (SELECT COUNT(*) FROM enrollments e WHERE e.room_id = r.id AND e.status = 'pending') AS pending, \
     (SELECT COUNT(*) FROM sessions s WHERE s.room_id = r.id AND s.status::text = 'scheduled' \
        AND s.scheduled_at > now() AND s.attendance_confirmed_at IS NULL AND s.not_held_reason IS NULL) \
        AS sessions_upcoming, \
     (SELECT COUNT(*) FROM sessions s WHERE s.room_id = r.id AND (s.status::text IN ('in_progress', 'completed') \
        OR s.attendance_confirmed_at IS NOT NULL OR s.not_held_reason IS NOT NULL \
        OR (s.scheduled_at <= now() AND s.status::text <> 'cancelled'))) AS sessions_held, \
     (SELECT COUNT(*) FROM recitations x WHERE x.room_id = r.id \
        OR x.session_id IN (SELECT id FROM sessions WHERE room_id = r.id)) AS recitations, \
     (SELECT COUNT(*) FROM session_attendance a JOIN sessions s ON s.id = a.session_id \
        WHERE s.room_id = r.id) AS attendance, \
     (SELECT COUNT(*) FROM certificates c WHERE c.room_id = r.id) AS certificates, \
     (SELECT COUNT(*) FROM session_recordings sr WHERE sr.room_id = r.id) AS recordings, \
     (SELECT COUNT(*) FROM google_event_links g WHERE g.room_id = r.id) AS google_events, \
     EXISTS (SELECT 1 FROM sessions s WHERE s.room_id = r.id AND s.status::text = 'in_progress') AS live \
     FROM rooms r WHERE r.teacher_id = $1 ORDER BY r.is_active DESC, r.created_at, r.id";

/// Every room of `teacher_id` (active first) with what it holds.
pub async fn rooms_of(
    conn: &mut PgConnection,
    teacher_id: Uuid,
) -> Result<Vec<RoomFacts>, sqlx::Error> {
    sqlx::query_as(FACTS_SQL)
        .bind(teacher_id)
        .fetch_all(&mut *conn)
        .await
}

/// Locks the rooms of `teacher_id` (`FOR UPDATE`) and returns their ids.
pub async fn lock_rooms(
    conn: &mut PgConnection,
    teacher_id: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT id FROM rooms WHERE teacher_id = $1 ORDER BY id FOR UPDATE")
        .bind(teacher_id)
        .fetch_all(&mut *conn)
        .await
}

/// [`crate::api::handlers::users::HISTORY_SQL`] without its first clause
/// (rooms she teaches): her record once her rooms have moved or gone. A
/// room's own record (sessions, attendance, recitations, certificates) moves
/// with it, or blocks its delete. Her drawings on the boards of her own
/// rooms move with them too ([`move_rooms`]), so they are left out here; the
/// delete judges after the move and agrees.
pub fn history_without_rooms_sql() -> String {
    crate::api::handlers::users::HISTORY_SQL
        .replacen("EXISTS (SELECT 1 FROM rooms WHERE teacher_id = $1) OR ", "", 1)
        .replacen(
            "EXISTS (SELECT 1 FROM session_strokes WHERE created_by = $1)",
            "EXISTS (SELECT 1 FROM session_strokes WHERE created_by = $1 AND session_id NOT IN \
             (SELECT s.id FROM sessions s JOIN rooms r ON r.id = s.room_id WHERE r.teacher_id = $1))",
            1,
        )
}

/// Does the account have a record of her own, besides the rooms she teaches?
pub async fn has_history_without_rooms(
    conn: &mut PgConnection,
    id: Uuid,
) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(&format!("SELECT {}", history_without_rooms_sql()))
        .bind(id)
        .fetch_one(&mut *conn)
        .await
}

/// A teaching account the rooms can move to.
#[derive(Debug, Clone, Serialize, sqlx::FromRow)]
pub struct Candidate {
    pub id: Uuid,
    pub name: String,
    pub email: String,
    pub role: String,
    /// Rooms she teaches now (active ones).
    pub rooms: i64,
}

/// Every teaching account but `except`, by name.
pub async fn candidates(
    conn: &mut PgConnection,
    except: Uuid,
) -> Result<Vec<Candidate>, sqlx::Error> {
    // AF-065 phase 1: a مشرفة المنصة teaches too, so she may take the حلقات.
    let roles: Vec<&'static str> = Role::ALL
        .into_iter()
        .filter(|r| authz::is_teaching_role(*r))
        .map(|r| r.key())
        .collect();
    sqlx::query_as(
        "SELECT u.id, u.name, u.email, u.role::text AS role, \
         (SELECT COUNT(*) FROM rooms r WHERE r.teacher_id = u.id AND r.is_active) AS rooms \
         FROM users u WHERE u.id <> $1 AND u.role::text = ANY($2) ORDER BY u.name, u.email, u.id",
    )
    .bind(except)
    .bind(&roles)
    .fetch_all(&mut *conn)
    .await
}

/// Does the account have an active Google connection?
pub async fn google_connected(conn: &mut PgConnection, id: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM google_credentials WHERE user_id = $1 AND status = 'active')",
    )
    .bind(id)
    .fetch_one(&mut *conn)
    .await
}

/// Locks and checks the account the rooms move to: it exists, is not the
/// account being deleted, and has a teaching role (`400
/// invalid_move_target`).
pub async fn lock_move_target(
    conn: &mut PgConnection,
    from: Uuid,
    to: Uuid,
) -> Result<(), CodedError> {
    let role: Option<String> =
        sqlx::query_scalar("SELECT role::text FROM users WHERE id = $1 FOR UPDATE")
            .bind(to)
            .fetch_optional(&mut *conn)
            .await?;
    let teaching = role
        .as_deref()
        .and_then(Role::parse)
        .is_some_and(authz::is_teaching_role);
    if to == from || !teaching {
        return Err(CodedError::new(
            StatusCode::BAD_REQUEST,
            CODE_INVALID_MOVE_TARGET,
        ));
    }
    Ok(())
}

/// AF-046 hour rule for the move: no confirmed, active course series of hers
/// may meet a confirmed series of the new أميرة (`409 teacher_time_clash`,
/// with `moving_series_id`/`moving_series_name`). Her own series never meet
/// each other, so only the new أميرة's are compared.
pub async fn check_hours(
    conn: &mut PgConnection,
    rooms: &[Uuid],
    to: Uuid,
) -> Result<(), CodedError> {
    for room in rooms {
        let Some(facts) = crate::courses::series_of_room_locked(conn, *room).await? else {
            continue;
        };
        let active: bool = sqlx::query_scalar("SELECT is_active FROM rooms WHERE id = $1")
            .bind(room)
            .fetch_one(&mut *conn)
            .await?;
        let confirmed = facts.series_state.as_deref() == Some(crate::courses::SERIES_CONFIRMED);
        let (Some(course), Some(slot)) = (facts.course.as_ref(), facts.slot) else {
            continue;
        };
        if !active || !confirmed || course.archived_at.is_some() {
            continue;
        }
        if let Some(clash) =
            crate::courses::teaching::time_clash(conn, to, course, slot, None).await?
        {
            let name: String = sqlx::query_scalar("SELECT name FROM rooms WHERE id = $1")
                .bind(room)
                .fetch_one(&mut *conn)
                .await?;
            return Err(clash
                .error()
                .with("moving_series_id", room.to_string())
                .with("moving_series_name", name));
        }
    }
    Ok(())
}

/// What a move did, for the audit row and the work after the commit.
#[derive(Debug, Default)]
pub struct Moved {
    pub rooms: Vec<(Uuid, String)>,
    /// Rooms whose Google-made Meet link was cleared (AF-035): the new
    /// أميرة gets one made, or is told the series has none.
    pub google_link_cleared: Vec<Uuid>,
    pub share_links: u64,
    pub strokes: u64,
    /// Calendar-made Meet rooms sent back to the Afifa audio room because
    /// the new أميرة has no Google connection.
    pub venues_reverted: u64,
}

/// Moves every room of `from` to `to` (rows locked by the caller), with
/// what is keyed to `from` inside them. Google jobs for the new أميرة are
/// queued by the caller once `from`'s grant is revoked.
pub async fn move_rooms(
    conn: &mut PgConnection,
    from: Uuid,
    to: Uuid,
) -> Result<Moved, sqlx::Error> {
    let rooms: Vec<(Uuid, String)> =
        sqlx::query_as("UPDATE rooms SET teacher_id = $2 WHERE teacher_id = $1 RETURNING id, name")
            .bind(from)
            .bind(to)
            .fetch_all(&mut *conn)
            .await?;
    let ids: Vec<Uuid> = rooms.iter().map(|(id, _)| *id).collect();
    let share_links = sqlx::query(
        "UPDATE share_links SET created_by = $2 WHERE created_by = $1 AND ( \
           (target_type IN ('halaqah', 'invite') AND target_id = ANY($3)) \
           OR (target_type = 'session' AND target_id IN (SELECT id FROM sessions WHERE room_id = ANY($3))))",
    )
    .bind(from)
    .bind(to)
    .bind(&ids)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    let strokes = sqlx::query(
        "UPDATE session_strokes SET created_by = $2 WHERE created_by = $1 \
         AND session_id IN (SELECT id FROM sessions WHERE room_id = ANY($3))",
    )
    .bind(from)
    .bind(to)
    .bind(&ids)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    // AF-035, «تغيّرت أميرة السلسلة» (`meet_space::on_teacher_changed`, run
    // here inside the transaction): the Google-made links were rooms in the
    // old أميرة's account; they go with her account.
    let google_link_cleared: Vec<Uuid> = sqlx::query_scalar(
        "UPDATE rooms SET meet_link = NULL, meet_link_source = 'pasted', meet_link_set_by = NULL, \
         meet_link_set_at = now() WHERE id = ANY($1) AND meet_link_source = 'google' RETURNING id",
    )
    .bind(&ids)
    .fetch_all(&mut *conn)
    .await?;
    sqlx::query(
        "UPDATE sessions SET meet_link = NULL, meet_link_source = NULL \
         WHERE room_id = ANY($1) AND meet_link_source = 'google' AND status::text IN ('scheduled', 'in_progress')",
    )
    .bind(&ids)
    .execute(&mut *conn)
    .await?;
    let mut venues_reverted = 0;
    if !google_connected(conn, to).await? {
        venues_reverted = revert_meet_venues_of(conn, &ids).await?;
    }
    Ok(Moved {
        rooms,
        google_link_cleared,
        share_links,
        strokes,
        venues_reverted,
    })
}

/// [`crate::google::sync::revert_meet_venues`] for the given rooms only:
/// calendar-made Meet (venue `google_meet`, no Meet link of its own) needs
/// the teacher's Google connection, so without one the rooms go back to the
/// Afifa audio room. Pasted links keep their mode.
async fn revert_meet_venues_of(
    conn: &mut PgConnection,
    rooms: &[Uuid],
) -> Result<u64, sqlx::Error> {
    let n = sqlx::query(
        "UPDATE rooms SET venue = 'livekit' WHERE id = ANY($1) AND venue = 'google_meet' \
         AND NULLIF(btrim(meet_link), '') IS NULL",
    )
    .bind(rooms)
    .execute(&mut *conn)
    .await?
    .rows_affected();
    sqlx::query(
        "UPDATE sessions s SET venue = NULL FROM rooms r \
         WHERE r.id = s.room_id AND r.id = ANY($1) \
           AND s.venue = 'google_meet' AND s.status::text = 'scheduled' \
           AND NULLIF(btrim(s.meet_link), '') IS NULL AND NULLIF(btrim(r.meet_link), '') IS NULL",
    )
    .bind(rooms)
    .execute(&mut *conn)
    .await?;
    Ok(n)
}

/// What a delete of rooms removed, per room, for the audit row.
#[derive(Debug, Clone, Serialize)]
pub struct DeletedRoom {
    pub id: Uuid,
    pub name: String,
    pub sessions: i64,
    pub enrollments: i64,
}

/// Deletes the given rooms (rows locked, checked free of history by the
/// caller) and what hangs on them. Share links have no foreign key to rooms
/// and are removed here, as `purge_room` does.
pub async fn delete_rooms(
    conn: &mut PgConnection,
    rooms: &[Uuid],
) -> Result<Vec<DeletedRoom>, sqlx::Error> {
    let deleted: Vec<(Uuid, String, i64, i64)> = sqlx::query_as(
        "SELECT r.id, r.name, \
         (SELECT COUNT(*) FROM sessions s WHERE s.room_id = r.id), \
         (SELECT COUNT(*) FROM enrollments e WHERE e.room_id = r.id) \
         FROM rooms r WHERE r.id = ANY($1) ORDER BY r.name, r.id",
    )
    .bind(rooms)
    .fetch_all(&mut *conn)
    .await?;
    sqlx::query(
        "DELETE FROM share_links \
         WHERE (target_type IN ('halaqah', 'invite') AND target_id = ANY($1)) \
            OR (target_type = 'session' AND target_id IN (SELECT id FROM sessions WHERE room_id = ANY($1)))",
    )
    .bind(rooms)
    .execute(&mut *conn)
    .await?;
    sqlx::query("DELETE FROM rooms WHERE id = ANY($1)")
        .bind(rooms)
        .execute(&mut *conn)
        .await?;
    Ok(deleted
        .into_iter()
        .map(|(id, name, sessions, enrollments)| DeletedRoom {
            id,
            name,
            sessions,
            enrollments,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_without_rooms_drops_only_the_rooms_clause() {
        let full = crate::api::handlers::users::HISTORY_SQL;
        let cut = history_without_rooms_sql();
        assert_ne!(cut, full, "the rooms clause was found");
        assert!(!cut.contains("FROM rooms"), "{cut}");
        assert!(
            cut.starts_with("(EXISTS (SELECT 1 FROM enrollments"),
            "{cut}"
        );
        assert_eq!(
            cut.matches("EXISTS").count() + 1,
            full.matches("EXISTS").count()
        );
        assert!(
            cut.contains("session_strokes WHERE created_by = $1 AND session_id NOT IN"),
            "the strokes clause was found: {cut}"
        );
    }

    #[test]
    fn blockers_are_listed_once_in_order() {
        let a = RoomFacts {
            certificates: 1,
            attendance: 2,
            ..Default::default()
        };
        let b = RoomFacts {
            live: true,
            certificates: 3,
            ..Default::default()
        };
        assert_eq!(
            delete_blockers(&[a, b]),
            vec![REASON_HELD_SESSIONS, REASON_ATTENDANCE, REASON_CERTIFICATES]
        );
        assert!(delete_blockers(&[RoomFacts {
            students: 4,
            sessions_upcoming: 9,
            ..Default::default()
        }])
        .is_empty());
    }
}
