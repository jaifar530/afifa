// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 S2 (B3): the furthest آية a student reached in her مقرر's سورة, as
// `surah_furthest_ayah` / `surah_ayahs_total` on the series' student memory
// (`GET /api/rooms/{id}/student-memory`) and on the مشرفة's page of an أميرة
// (`GET /api/supervision/teachers/{id}/students`). Pure.
//
// `surah_ayahs_total` null (a free حلقة, a مقرر with no سورة, an older server):
// nothing to show. A total with a null furthest: seated in such a مقرر,
// nothing counted yet ("not started").

export interface SurahProgress {
  /** The highest آية covered, 1..total, or null when nothing is counted yet. */
  furthest: number | null;
  total: number;
}

const positiveWhole = (v: unknown): number | null =>
  typeof v === "number" && Number.isInteger(v) && v > 0 ? v : null;

/** The row's figure in the مقرر's سورة, or null when it has none. */
export function surahProgressOf(row: {
  surah_furthest_ayah?: number | null;
  surah_ayahs_total?: number | null;
} | null | undefined): SurahProgress | null {
  const total = positiveWhole(row?.surah_ayahs_total);
  if (total == null) return null;
  const furthest = positiveWhole(row?.surah_furthest_ayah);
  return { furthest: furthest == null ? null : Math.min(furthest, total), total };
}
