// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030: helpers for the series join link (`/j/<code>`) and the mode in effect.

import type { SessionPublic } from "../types";
import { can } from "./permissions";

/** The in-app path of a join link, `/j/k7m2-p9xd`. */
export function joinPath(code: string): string {
  return `/j/${encodeURIComponent(code.trim())}`;
}

/** The full address, for copying and sharing when the server's URL is not at hand. */
export function joinUrl(code: string, origin: string = window.location.origin): string {
  return `${origin.replace(/\/+$/, "")}${joinPath(code)}`;
}

/**
 * Is Google Meet in effect for this حلقة? Plan 5.3: mode Meet **and** a pasted
 * link exist, the series is online, and the admin's switch is on. Mode Meet
 * without a link behaves as the Afifa room. An older answer without
 * `has_meet_link` follows the mode alone.
 */
export function meetInEffect(
  session: Pick<SessionPublic, "venue" | "has_meet_link" | "delivery_mode">,
  meetDeliveryEnabled: boolean | undefined = true,
): boolean {
  if (session.delivery_mode === "in_person") return false;
  if (session.venue !== "google_meet") return false;
  if (meetDeliveryEnabled === false) return false;
  return session.has_meet_link !== false;
}

/** Where a student's «ادخلي إلى الحلقة» goes: the join link when she has it. */
export function sessionJoinPath(
  session: Pick<SessionPublic, "id" | "status" | "join_code">,
): string {
  if (session.join_code) return joinPath(session.join_code);
  return session.status === "in_progress" ? `/sessions/${session.id}/live` : `/sessions/${session.id}`;
}

/** A computer with a mouse: the Meet page may move on by itself (never on touch devices). */
export function isDesktopPointer(): boolean {
  if (typeof window === "undefined" || typeof window.matchMedia !== "function") return false;
  return window.matchMedia("(hover: hover) and (pointer: fine)").matches;
}

/**
 * AF-038: «رابط جديد» (replace a series' join code) follows the server's
 * rule, `share_links_all`: the super admin and the مشرفة المنصة (AF-031),
 * not the أميرة or مشرفة الأميرات.
 */
export function mayRegenerateJoinLink(user: { permissions?: readonly string[] | null } | null | undefined): boolean {
  return can(user, "share_links_all");
}
