// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import type { Role } from "../types";

/** i18n key under `auth.*` for role badge labels */
export function roleTranslationKey(
  role: Role,
): "auth.student" | "auth.teacher" | "auth.supervisor" | "auth.admin" {
  switch (role) {
    case "student":
      return "auth.student";
    case "teacher":
      return "auth.teacher";
    case "supervisor":
      return "auth.supervisor";
    case "admin":
      return "auth.admin";
    default:
      return "auth.student";
  }
}

/** Badge colour of a role (AF-019 phase 4: the supervisor is periwinkle). */
export function roleBadgeVariant(role: string): "green" | "blue" | "periwinkle" | "gold" {
  if (role === "teacher") return "blue";
  if (role === "supervisor") return "periwinkle";
  if (role === "admin") return "gold";
  return "green";
}

/**
 * Teaching roles: the teacher, and the supervisor who may also teach her own
 * halaqat (server `authz::is_teaching_role`). Profile fields such as the
 * qiraat she teaches follow this, not access.
 */
export function isTeachingRole(role: string | null | undefined): boolean {
  return role === "teacher" || role === "supervisor";
}
