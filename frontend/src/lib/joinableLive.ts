// SPDX-License-Identifier: AGPL-3.0-or-later
import type { Role } from "../types";

/**
 * AF-019 phase 4: a supervisor can view her teachers' sessions but not join them
 * (listening comes in phase 5). The live banner, the header dot and the room page's
 * live card offer «انضم», so for her they keep only the sessions of her own halaqat.
 */
export function joinableLiveSessions<T extends { teacher_id: string }>(
  sessions: T[],
  user: { id: string; role: Role } | null,
): T[] {
  if (user?.role !== "supervisor") return sessions;
  return sessions.filter((s) => s.teacher_id === user.id);
}
