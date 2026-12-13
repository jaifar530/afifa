// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-007: who may see and manage a session's recordings. This is the one
//! place that decides it, so moving it onto AF-019's `authz` module later is a
//! one-place change.

use sqlx::PgPool;
use uuid::Uuid;

use crate::api::extractors::AuthenticatedUser;

/// What a user may do with the recordings of one session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RecordingAccess {
    /// Nothing; the API answers 404 so ids are not confirmed.
    None,
    /// Play (signed link without download).
    View,
    /// Play, download, keep, delete, start and stop.
    Manage,
}

impl RecordingAccess {
    pub fn can_view(self) -> bool {
        self >= Self::View
    }

    pub fn can_manage(self) -> bool {
        self == Self::Manage
    }
}

/// The rule: admins and the room's teacher manage; a user with an approved
/// enrolment in the room views; everyone else has no access.
pub fn access_for(
    role: &str,
    user_id: Uuid,
    room_teacher_id: Uuid,
    approved_enrollment: bool,
) -> RecordingAccess {
    if role == "admin" || user_id == room_teacher_id {
        RecordingAccess::Manage
    } else if approved_enrollment {
        RecordingAccess::View
    } else {
        RecordingAccess::None
    }
}

/// The session facts the recording endpoints need.
#[derive(Debug, Clone)]
pub struct SessionForRecording {
    pub session_id: Uuid,
    pub room_id: Uuid,
    pub teacher_id: Uuid,
    /// `sessions.status` as text (`in_progress` while live).
    pub status: String,
}

/// Access of `user` to the recordings of `session_id`. `Ok(None)` when the
/// session does not exist.
pub async fn recording_access(
    db: &PgPool,
    user: &AuthenticatedUser,
    session_id: Uuid,
) -> Result<Option<(SessionForRecording, RecordingAccess)>, sqlx::Error> {
    let row: Option<(Uuid, Uuid, String, bool)> = sqlx::query_as(
        "SELECT s.room_id, r.teacher_id, s.status::text, \
                EXISTS (SELECT 1 FROM enrollments e \
                        WHERE e.room_id = s.room_id AND e.student_id = $2 \
                          AND e.status = 'approved') \
         FROM sessions s JOIN rooms r ON r.id = s.room_id \
         WHERE s.id = $1",
    )
    .bind(session_id)
    .bind(user.id)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(room_id, teacher_id, status, approved)| {
        let access = access_for(&user.role, user.id, teacher_id, approved);
        (
            SessionForRecording { session_id, room_id, teacher_id, status },
            access,
        )
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_access_rule() {
        let me = Uuid::new_v4();
        let teacher = Uuid::new_v4();
        // Admins manage every session, enrolled or not.
        assert_eq!(access_for("admin", me, teacher, false), RecordingAccess::Manage);
        // The room's teacher manages.
        assert_eq!(access_for("teacher", teacher, teacher, false), RecordingAccess::Manage);
        // Another teacher has nothing.
        assert_eq!(access_for("teacher", me, teacher, false), RecordingAccess::None);
        // An approved student views; a pending or unrelated one has nothing.
        assert_eq!(access_for("student", me, teacher, true), RecordingAccess::View);
        assert_eq!(access_for("student", me, teacher, false), RecordingAccess::None);
    }

    #[test]
    fn access_levels_are_ordered() {
        assert!(!RecordingAccess::None.can_view());
        assert!(RecordingAccess::View.can_view() && !RecordingAccess::View.can_manage());
        assert!(RecordingAccess::Manage.can_view() && RecordingAccess::Manage.can_manage());
    }
}
