// SPDX-License-Identifier: AGPL-3.0-or-later

/**
 * AF-069: whole minutes since a حلقة really began (the أميرة pressed «بدء
 * الحلقة»), not since its planned time. Null when the server does not say:
 * then no screen claims a number.
 */
export function minutesSinceStart(session: { started_at?: string | null }, now: number = Date.now()): number | null {
  if (!session.started_at) return null;
  return Math.max(0, Math.floor((now - new Date(session.started_at).getTime()) / 60_000));
}
