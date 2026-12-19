// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 T3 (plan 5.1): «إعطاء الميكروفون» starts «من آية» after the student's
// last stop in the مقرر's سورة. The stop is the room's "students memory"
// (`GET /api/rooms/{id}/student-memory`, server `handlers/rooms.rs`: her last
// recitation in this series that is graded or completed), which the live page
// already loads for the أميرة. No stop, a stop in another سورة, a broken one,
// or the سورة already recited to its end: آية 1, as before.
//
// AF-052 (fix 5): `last_stop` is her newest stop of any سورة, so a newer
// recitation outside the مقرر hid her place in the سورة. The server now adds
// `surah_last_stop` (the same rule filtered to the مقرر's سورة); `stopInSurah`
// prefers `last_stop` when it is in the سورة, else that key. An older server
// leaves the key out, and the turn starts as before.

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

/**
 * AF-052: her last stop in `surah`: `last_stop` when it is in that سورة, else
 * `surah_last_stop` when it is; null otherwise (and with no row).
 */
export function stopInSurah<S extends LastStop>(
  row: { last_stop?: S | null; surah_last_stop?: S | null } | null | undefined,
  surah: number | null | undefined,
): S | null {
  if (!row || surah == null) return null;
  if (row.last_stop && row.last_stop.surah === surah) return row.last_stop;
  if (row.surah_last_stop && row.surah_last_stop.surah === surah) return row.surah_last_stop;
  return null;
}
