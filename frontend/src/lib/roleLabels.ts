// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import type { Role } from "../types";

/** i18n key under `auth.*` for role badge labels */
export function roleTranslationKey(
  role: Role,
): "auth.student" | "auth.teacher" | "auth.supervisor" | "auth.platformStaff" | "auth.admin" {
  switch (role) {
    case "student":
      return "auth.student";
    case "teacher":
      return "auth.teacher";
    case "supervisor":
      return "auth.supervisor";
    case "platform_staff":
      return "auth.platformStaff";
    case "admin":
      return "auth.admin";
    default:
      return "auth.student";
  }
}

/**
 * Badge colour of a role (AF-019 phase 4: the supervisor is periwinkle;
 * AF-031: platform staff solid navy, the super admin keeps gold).
 */
export function roleBadgeVariant(role: string): "green" | "blue" | "periwinkle" | "navy" | "gold" {
  if (role === "teacher") return "blue";
  if (role === "supervisor") return "periwinkle";
  if (role === "platform_staff") return "navy";
  if (role === "admin") return "gold";
  return "green";
}

/**
 * AF-065 phase 2: who أميرات may be assigned to (server
 * `authz::is_supervising_role`): a مشرفة الأميرات and a مشرفة المنصة.
 */
export function isSupervisingRole(role: string | null | undefined): boolean {
  return role === "supervisor" || role === "platform_staff";
}

/**
 * AF-065 phase 2: a مشرفة in a list of those أميرات may be assigned to. A مشرفة
 * الأميرات by her name; a مشرفة المنصة with her role beside it.
 */
export function supervisorLabel(t: (key: string) => string, s: { name: string; role?: string }): string {
  return s.role === "platform_staff" ? `${s.name} · ${t("auth.platformStaff")}` : s.name;
}

/**
 * Teaching roles: the teacher, the supervisor who may also teach her own
 * halaqat, and (AF-065 phase 1) the مشرفة المنصة who teaches her own
 * (server `authz::is_teaching_role`). Profile fields such as the qiraat she
 * teaches, and the teaching reminders, follow this, not access.
 */
export function isTeachingRole(role: string | null | undefined): boolean {
  return role === "teacher" || role === "supervisor" || role === "platform_staff";
}
