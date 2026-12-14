// SPDX-License-Identifier: AGPL-3.0-or-later

//! AF-007: who may see and manage a session's recordings. Decided by AF-019's
//! `authz` module (AF-027): managing is [`Permission::RecordingsManage`] on
//! the session's halaqah, watching is being a member of it.

use sqlx::PgPool;
use uuid::Uuid;

use crate::api::extractors::AuthenticatedUser;
use crate::authz::scope::{room_relation, RoomAccess};
use crate::authz::Permission;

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

/// The rule: whoever holds `recordings_manage` on the halaqah manages (the
/// admin, and the halaqah's own teacher, or a supervisor on a halaqah she
/// teaches herself); every other member views (a supervisor on her teachers'
/// halaqat, an approved student); everyone else has no access.
pub fn access_for(room: &RoomAccess) -> RecordingAccess {
    if room.may(Permission::RecordingsManage) {
        RecordingAccess::Manage
    } else if room.is_member() {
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
    let row: Option<(Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT s.room_id, r.teacher_id, s.status::text \
         FROM sessions s JOIN rooms r ON r.id = s.room_id \
         WHERE s.id = $1",
    )
    .bind(session_id)
    .fetch_optional(db)
    .await?;
    let Some((room_id, teacher_id, status)) = row else {
        return Ok(None);
    };
    let relation = room_relation(db, user.actor(), room_id)
        .await
        .map_err(|status| sqlx::Error::Protocol(format!("room relation: {status}")))?;
    let access = relation.as_ref().map_or(RecordingAccess::None, access_for);
    Ok(Some((
        SessionForRecording { session_id, room_id, teacher_id, status },
        access,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authz::scope::EnrollmentStatus;
    use crate::authz::{Actor, Role, RoleSettings};

    fn actor(role: Role, id: Uuid) -> Actor {
        Actor { id, role, settings: RoleSettings::default() }
    }

    #[test]
    fn the_access_rule() {
        let me = Uuid::new_v4();
        let teacher = Uuid::new_v4();
        let room = |a: Actor, own: Option<EnrollmentStatus>, supervises: bool| {
            access_for(&RoomAccess::new(a, teacher, false, true, own, supervises))
        };
        // Admins manage every session, enrolled or not.
        assert_eq!(room(actor(Role::Admin, me), None, false), RecordingAccess::Manage);
        // The room's teacher manages.
        assert_eq!(room(actor(Role::Teacher, teacher), None, false), RecordingAccess::Manage);
        // Another teacher has nothing.
        assert_eq!(room(actor(Role::Teacher, me), None, false), RecordingAccess::None);
        // A supervisor teaching the halaqah herself manages; on her teacher's
        // halaqah she watches; outside her scope nothing.
        assert_eq!(room(actor(Role::Supervisor, teacher), None, false), RecordingAccess::Manage);
        assert_eq!(room(actor(Role::Supervisor, me), None, true), RecordingAccess::View);
        assert_eq!(room(actor(Role::Supervisor, me), None, false), RecordingAccess::None);
        // An approved student views; a pending or unrelated one has nothing.
        assert_eq!(
            room(actor(Role::Student, me), Some(EnrollmentStatus::Approved), false),
            RecordingAccess::View
        );
        assert_eq!(
            room(actor(Role::Student, me), Some(EnrollmentStatus::Pending), false),
            RecordingAccess::None
        );
        assert_eq!(room(actor(Role::Student, me), None, false), RecordingAccess::None);
    }

    #[test]
    fn access_levels_are_ordered() {
        assert!(!RecordingAccess::None.can_view());
        assert!(RecordingAccess::View.can_view() && !RecordingAccess::View.can_manage());
        assert!(RecordingAccess::Manage.can_view() && RecordingAccess::Manage.can_manage());
    }
}
