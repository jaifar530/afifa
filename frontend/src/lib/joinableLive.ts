// SPDX-License-Identifier: AGPL-3.0-or-later
import { can } from "./permissions";

/** How the user enters a live session. */
export type LiveEntry = "join" | "listen";

type LiveUser = { id: string; permissions?: readonly string[] | null } | null | undefined;

/**
 * AF-019 phase 5: «استماع» (listen) when she would be an observer there (the
 * admin, or a supervisor in her teacher's session: `live_observe`, not her
 * own halaqah), «انضم» (join) otherwise. The live list is already scoped by
 * the server, so (unlike phase 4's `joinableLiveSessions`) nothing is
 * filtered out: a supervisor sees her teachers' sessions too.
 */
export function liveEntry(session: { teacher_id: string }, user: LiveUser): LiveEntry {
  if (user && can(user, "live_observe") && session.teacher_id !== user.id) return "listen";
  return "join";
}

/** Translation key of the entry button. */
export function liveEntryLabelKey(session: { teacher_id: string }, user: LiveUser): string {
  return liveEntry(session, user) === "listen" ? "liveSession.listen" : "liveSession.banner.join";
}

/**
 * The live session the banner offers: the earliest one she joins (teaches or
 * studies in), else the earliest one she may listen to.
 */
export function primaryLiveSession<T extends { teacher_id: string; scheduled_at: string }>(
  sessions: T[],
  user: LiveUser,
): T | null {
  const byStart = [...sessions].sort(
    (a, b) => new Date(a.scheduled_at).getTime() - new Date(b.scheduled_at).getTime(),
  );
  return byStart.find((s) => liveEntry(s, user) === "join") ?? byStart[0] ?? null;
}

/** Key of the badge next to an observer in the participant list, or null. */
export function observerBadgeKey(p: { role: string; accountRole?: string | null }): string | null {
  if (p.role !== "observer") return null;
  return p.accountRole === "supervisor" ? "liveSession.supervisorBadge" : "liveSession.observerBadge";
}
