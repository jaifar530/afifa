// SPDX-License-Identifier: AGPL-3.0-or-later

import type { Role } from "../types";

/**
 * AF-019: what the signed-in user may do, from `permissions` in
 * `GET /api/auth/me` (the server's `authz::Permission` names). The website
 * shows and hides actions from this list only; the server checks every
 * request anyway. `user.role` is used only to pick the home dashboard and the
 * badges, and (AF-031) for the rank of a target account.
 */

export const PERMISSIONS = [
  "scope_all",
  "users_manage",
  "admin_dashboard",
  "app_settings",
  "google_admin",
  "website_listing",
  "calendar_connect",
  // AF-035: connect Google Meet (the roles that hold `calendar_connect`).
  "meet_connect",
  "room_create",
  "room_assign_teacher",
  "room_edit",
  "room_make_public",
  "room_archive",
  "room_purge",
  "enrollments_view",
  "enrollments_manage",
  "enroll_direct",
  "room_join",
  "students_list",
  "invite",
  "instance_links",
  "share_links_all",
  "sessions_manage",
  "session_instant",
  "session_auto_room",
  "attendance_edit",
  "session_run",
  "live_observe",
  "records_write",
  // AF-019 phase 4: her teachers' pages (`/api/supervision/...`); the admin has it too.
  "supervision_view",
  // AF-019 phase 5: organising her teachers' halaqat (behind the admin's
  // `supervisor_manage` switch), and moving a student to another halaqah.
  "supervision_manage",
  "enrollment_move",
  // AF-018: certificates. Templates and the builder (admin); issuing (admin,
  // supervisor, teacher, within her scope); every certificate (admin).
  "certificate_templates",
  "certificates_issue",
  "certificates_all",
  // AF-047: hand a certificate over to the student (admin, platform staff,
  // and a مشرفة الأميرات behind `supervisor_issue_certificates`; never an
  // أميرة). `certificates_issue` follows the two certificate switches.
  "certificates_release",
  // AF-024: confirm a student's university e-mail by hand (admin).
  "university_email_verify_manual",
  // AF-024 phase B: المقررات (admin), series (her own; for an أميرة by her
  // supervisor or the admin), capacity, places, titles, place changes.
  "courses_manage",
  "series_manage",
  "series_add_for_teacher",
  "series_capacity_edit",
  "places_manage",
  "session_titles",
  "series_place_change",
  // AF-024 phase D: a مشرفة takes and changes her teachers' attendance
  // (behind `supervisor_edit_attendance`); the admin has it too.
  "attendance_supervise",
  // AF-024 phase E: change requests. The أميرة asks about one حلقة of her
  // own (and the whole series behind the admin's switch); her مشرفة and the
  // admin decide.
  "change_request_create",
  "change_request_series",
  "change_request_decide",
  // AF-007: record her own sessions; the admin any (only while recording is on).
  "recordings_manage",
  // AF-031: the super admin only. Invite, promote, demote, edit and delete
  // مشرفات المنصة; delete an account that has history.
  "staff_manage",
  "users_delete_any",
  // AF-031: the super admin and platform staff. `/admin/settings`: support
  // contact, institutions and their e-mail domains (the two platform switches
  // and the recordings usage stay behind `app_settings`).
  "operations_settings",
] as const;

export type Permission = (typeof PERMISSIONS)[number];

type WithPermissions = { permissions?: readonly string[] | null } | null | undefined;
type Actor = { id: string; permissions?: readonly string[] | null } | null | undefined;

/** True when the server lists the permission for this user. No list, no permission. */
export function can(user: WithPermissions, permission: Permission): boolean {
  return Array.isArray(user?.permissions) && user.permissions.includes(permission);
}

/**
 * AF-031: the rank rule for accounts (server `authz::may_manage_account`).
 * A super admin account is locked for everyone (server commands manage it);
 * a مشرفة المنصة account needs `staff_manage`; the three lower roles need
 * `users_manage`. Reading is not restricted.
 */
export function mayManageAccount(viewer: WithPermissions, targetRole: Role | string | null | undefined): boolean {
  if (!can(viewer, "users_manage") || !targetRole) return false;
  if (targetRole === "admin") return false;
  if (targetRole === "platform_staff") return can(viewer, "staff_manage");
  return true;
}

/** AF-031: the short line that says why an account is locked, or null when it is not. */
export function accountLockReason(
  viewer: WithPermissions,
  targetRole: Role | string | null | undefined,
): "users.locked.admin" | "users.locked.platformStaff" | null {
  if (targetRole === "admin") return "users.locked.admin";
  if (targetRole === "platform_staff" && !can(viewer, "staff_manage")) return "users.locked.platformStaff";
  return null;
}

/**
 * AF-031: the roles this viewer may give in the role dialog and the forms.
 * «مشرفة المنصة» only with `staff_manage`; `admin` never (server command).
 */
export function assignableRoles(viewer: WithPermissions): ("student" | "teacher" | "supervisor" | "platform_staff")[] {
  return can(viewer, "staff_manage")
    ? ["student", "teacher", "supervisor", "platform_staff"]
    : ["student", "teacher", "supervisor"];
}

/**
 * `permission` on one halaqah: every halaqah is in her scope (`scope_all`), or
 * she is its teacher. Same rule as the server's `authz::check_room` without
 * the supervisor's relation: on her teachers' halaqat this stays false. Use
 * {@link roomCan} where the halaqah's `capabilities` are at hand.
 */
export function canOnRoom(user: Actor, permission: Permission, roomTeacherId: string | null | undefined): boolean {
  if (!user || !can(user, permission)) return false;
  return can(user, "scope_all") || (!!roomTeacherId && user.id === roomTeacherId);
}

/**
 * AF-019 phase 5: the permissions the server answers in a halaqah's (or a
 * session's) `capabilities` list (`authz::Permission::ROOM_CAPABILITIES`).
 */
export const ROOM_CAPABILITIES = [
  "room_edit",
  "room_make_public",
  "room_archive",
  "enrollments_view",
  "enrollments_manage",
  "enroll_direct",
  "enrollment_move",
  "invite",
  "sessions_manage",
  "session_instant",
  "attendance_edit",
  "session_run",
  "records_write",
  "live_observe",
  "recordings_manage",
] as const satisfies readonly Permission[];

type RoomLike = {
  teacher_id?: string | null;
  /** What the signed-in user may do on this halaqah (server's room relation). */
  capabilities?: readonly string[] | null;
} | null | undefined;

/**
 * AF-019 phase 5: `permission` on one halaqah. The server's `capabilities`
 * list when the answer has one (it knows the supervisor's teachers and the
 * admin's switches); otherwise {@link canOnRoom}.
 */
export function roomCan(user: Actor, permission: Permission, room: RoomLike): boolean {
  if (!user || !room) return false;
  if (Array.isArray(room.capabilities) && (ROOM_CAPABILITIES as readonly string[]).includes(permission)) {
    return room.capabilities.includes(permission);
  }
  return canOnRoom(user, permission, room.teacher_id);
}

/**
 * Edit or delete a record: `records_write`, and every record is in her scope or
 * she graded it. Same rule as the server's `authz::may_write_record`.
 */
export function canWriteRecord(user: Actor, graderId: string | null | undefined): boolean {
  if (!user || !can(user, "records_write")) return false;
  return can(user, "scope_all") || (!!graderId && user.id === graderId);
}

/**
 * AF-047: «شهاداتي» in the menu: not for holders of `certificate_templates`
 * (they have «الشهادات» under «الإدارة»); for a student, or for staff who
 * issue certificates (`certificates_issue`).
 */
export function showsMyCertificates(
  user: { role?: string | null; permissions?: readonly string[] | null } | null | undefined,
): boolean {
  if (!user || can(user, "certificate_templates")) return false;
  return user.role === "student" || can(user, "certificates_issue");
}
