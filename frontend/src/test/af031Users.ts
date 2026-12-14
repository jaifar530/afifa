// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-031: the permission lists of the two administrative roles (plan 3.2), as
// `GET /api/auth/me` sends them, for the website tests.

import { PERMISSIONS, type Permission } from "../lib/permissions";
import type { Role, User } from "../types";

/** The super admin: everything but the four a student or a teacher asks for. */
export const SUPER_ADMIN_PERMISSIONS: Permission[] = PERMISSIONS.filter(
  (p) => !["room_join", "session_auto_room", "change_request_create", "change_request_series"].includes(p),
);

/** Platform staff: the super admin minus five. */
export const PLATFORM_STAFF_PERMISSIONS: Permission[] = SUPER_ADMIN_PERMISSIONS.filter(
  (p) => !["app_settings", "google_admin", "room_purge", "staff_manage", "users_delete_any"].includes(p),
);

export function testUser(role: Role, permissions: readonly string[], id = `${role}-1`): User {
  return {
    id,
    name: role,
    email: `${role}@example.com`,
    role,
    has_password: role === "admin",
    permissions: [...permissions],
  } as User;
}

export const superAdmin = () => testUser("admin", SUPER_ADMIN_PERMISSIONS);
export const platformStaff = () => testUser("platform_staff", PLATFORM_STAFF_PERMISSIONS);
