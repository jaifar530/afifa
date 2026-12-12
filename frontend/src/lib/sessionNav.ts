// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import type { SessionPublic } from "../types";

export function liveSessionPath(sessionId: string): string {
  return `/sessions/${sessionId}/live`;
}

export function sessionDetailPath(sessionId: string): string {
  return `/sessions/${sessionId}`;
}

/**
 * Calendar / lists: go straight into the room when the session is running.
 * AF-009: Google Meet sessions have no audio room, so they always open the session page.
 */
export function sessionNavigatePath(session: Pick<SessionPublic, "id" | "status" | "venue">): string {
  if (session.venue === "google_meet") return sessionDetailPath(session.id);
  return session.status === "in_progress" ? liveSessionPath(session.id) : sessionDetailPath(session.id);
}
