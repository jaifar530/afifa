// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-065 phase 2: the work areas at the top of a مشرفة المنصة's home.
// «إدارة المنصة» always; «حلقاتي» once she is the teacher of an active group;
// «أميراتي» once أميرات are assigned to her. An area is a view, never a
// permission: pages, menu entries and links open whatever she chose, and with
// one area only there is no switch and the home is as before. No facts (first
// load, an error): «إدارة المنصة» only.

import type { GuidanceFacts } from "../data/guidance";
import type { User } from "../types";

export type WorkArea = "platform" | "teaching" | "supervising";

/** أميرات assigned to this مشرفة المنصة (0 for every other role: a مشرفة الأميرات has her own home and menu entry). */
export function staffAssignedTeachers(user: User | null, facts: GuidanceFacts | null | undefined): number {
  return user?.role === "platform_staff" ? (facts?.scope?.assigned_teachers ?? 0) : 0;
}

export function workAreasOf(user: User | null, facts: GuidanceFacts | null | undefined): WorkArea[] {
  const areas: WorkArea[] = ["platform"];
  if (user?.role !== "platform_staff") return areas;
  if ((facts?.teaching?.rooms ?? 0) > 0) areas.push("teaching");
  if (staffAssignedTeachers(user, facts) > 0) areas.push("supervising");
  return areas;
}

/** «أميراتي» for a مشرفة المنصة: the same page as a مشرفة الأميرات's, narrowed to hers. */
export function myTeachersHref(userId: string): string {
  return `/supervision/teachers?supervisor_id=${userId}`;
}

const STORE_PREFIX = "afifa.workArea.v1.";

/** Her last choice on this device, or null. */
export function readWorkArea(userId: string): string | null {
  try {
    return localStorage.getItem(STORE_PREFIX + userId);
  } catch {
    return null;
  }
}

export function storeWorkArea(userId: string, area: WorkArea): void {
  try {
    localStorage.setItem(STORE_PREFIX + userId, area);
  } catch {
    // Private mode or a full store: the choice lasts until the page is left.
  }
}
