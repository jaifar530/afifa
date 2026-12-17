// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 (D10, D11): the سورة of a حلقة's مقرر travels with the room and the
// session answers as `course_surah`. These helpers read it safely: anything
// that is not a whole number from 1 to 114 (absent, null, an older server) is
// "no سورة", and every screen then behaves as before AF-049.

/** The مقرر's سورة when it is a valid سورة number, otherwise `null`. */
export function courseSurahOf(value: number | null | undefined): number | null {
  if (typeof value !== "number" || !Number.isInteger(value)) return null;
  return value >= 1 && value <= 114 ? value : null;
}

/** The first `course_surah` among the answers in hand (the حلقة's first, then its room's). */
export function pickCourseSurah(
  ...sources: ({ course_surah?: number | null } | null | undefined)[]
): number | null {
  for (const s of sources) {
    const n = courseSurahOf(s?.course_surah);
    if (n != null) return n;
  }
  return null;
}

/**
 * T8 («سورة المقرر فقط» in «سجل التلاوات»): the one سورة of the مقررات of the
 * active series in hand, or null when there is none or more than one (a
 * filter by one سورة would then hide the rows of the others' series).
 */
export function singleCourseSurah(
  rooms: readonly { course_surah?: number | null; is_active?: boolean }[],
): number | null {
  const seen = new Set<number>();
  for (const r of rooms) {
    if (r.is_active === false) continue;
    const n = courseSurahOf(r.course_surah);
    if (n != null) seen.add(n);
  }
  return seen.size === 1 ? [...seen][0]! : null;
}

/**
 * The سورة a NEW recitation starts on (D11): the مقرر's سورة when there is one,
 * else سورة 1 as before. An edit never calls this; it keeps the row's own سورة.
 */
export function defaultSurahFor(courseSurah: number | null | undefined): number {
  return courseSurahOf(courseSurah) ?? 1;
}
