// SPDX-License-Identifier: AGPL-3.0-or-later

/**
 * AF-019: what the signed-in user may do, from `permissions` in
 * `GET /api/auth/me` (the server's `authz::Permission` names). The website
 * shows and hides actions from this list only; the server checks every
 * request anyway. `user.role` is used only to pick the home dashboard and the
 * badges.
 */

export const PERMISSIONS = [
  "scope_all",
  "users_manage",
  "admin_dashboard",
  "app_settings",
  "google_admin",
  "website_listing",
  "calendar_connect",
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
] as const;

export type Permission = (typeof PERMISSIONS)[number];

type WithPermissions = { permissions?: readonly string[] | null } | null | undefined;
type Actor = { id: string; permissions?: readonly string[] | null } | null | undefined;

/** True when the server lists the permission for this user. No list, no permission. */
export function can(user: WithPermissions, permission: Permission): boolean {
  return Array.isArray(user?.permissions) && user.permissions.includes(permission);
}

/**
 * `permission` on one halaqah: every halaqah is in her scope (`scope_all`), or
 * she is its teacher. Same rule as the server's `authz::check_room`: a
 * supervisor manages her own halaqat only; on her teachers' halaqat she reads
 * (phase 4), so this stays false there.
 */
export function canOnRoom(user: Actor, permission: Permission, roomTeacherId: string | null | undefined): boolean {
  if (!user || !can(user, permission)) return false;
  return can(user, "scope_all") || (!!roomTeacherId && user.id === roomTeacherId);
}

/**
 * Edit or delete a record: `records_write`, and every record is in her scope or
 * she graded it. Same rule as the server's `authz::may_write_record`.
 */
export function canWriteRecord(user: Actor, graderId: string | null | undefined): boolean {
  if (!user || !can(user, "records_write")) return false;
  return can(user, "scope_all") || (!!graderId && user.id === graderId);
}
