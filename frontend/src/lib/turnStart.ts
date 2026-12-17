// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 T3 (plan 5.1): «إعطاء الميكروفون» starts «من آية» after the student's
// last stop in the مقرر's سورة. The stop is the room's "students memory"
// (`GET /api/rooms/{id}/student-memory`, server `handlers/rooms.rs`: her last
// recitation in this series that is graded or completed), which the live page
// already loads for the أميرة. No stop, a stop in another سورة, a broken one,
// or the سورة already recited to its end: آية 1, as before.

export interface LastStop {
  surah: number;
  ayah_end: number;
}

/** The آية after her last stop in `surah` (of `total` آيات), else null. */
export function ayahAfterStop(stop: LastStop | null | undefined, surah: number | null | undefined, total: number): number | null {
  if (!stop || surah == null || stop.surah !== surah) return null;
  if (!Number.isInteger(stop.ayah_end) || stop.ayah_end < 1) return null;
  const next = stop.ayah_end + 1;
  return next <= total ? next : null;
}
