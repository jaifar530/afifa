// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W4 (ST1, ST2, ST4; contract 5; plan 4.2, 4.3, D12, D13, D16): reading
// `course_focus` of the progress answer. Everything here is pure. A missing
// key (an older server), `null` (no approved seat) and a مقرر with no سورة
// all fall back to "as before AF-049" on the screens that use these helpers.

import type { CourseFocus, RecitationGrade } from "../types";
import { courseSurahOf } from "./courseSurah";
import { getPageForSurahStart } from "./quranService";

/** `course_focus` of a progress answer, or null (absent, null, or not an object). */
export function focusOf(progress: { course_focus?: CourseFocus | null } | null | undefined): CourseFocus | null {
  const f = progress?.course_focus;
  return f && typeof f === "object" && typeof f.course_id === "string" ? f : null;
}

/** The figures of her مقرر's سورة, read safely. */
export interface SurahFocus {
  surah: number;
  total: number;
  /** آيات covered, 0..total. */
  covered: number;
  furthest: number | null;
  recitations: number;
  grades: { excellent: number; good: number; needs_work: number; weak: number };
  lastGrade: RecitationGrade | null;
  /** Her rows of other سور in the مقرر's series. */
  other: number;
}

const whole = (v: unknown): number => (typeof v === "number" && Number.isFinite(v) && v > 0 ? Math.floor(v) : 0);

function gradeOf(v: unknown): RecitationGrade | null {
  return v === "excellent" || v === "good" || v === "needs_work" || v === "weak" ? v : null;
}

/** The سورة figures when her مقرر has a سورة (and the answer its آيات), else null. */
export function surahFocus(f: CourseFocus | null | undefined): SurahFocus | null {
  if (!f) return null;
  const surah = courseSurahOf(f.surah);
  const total = whole(f.ayahs_total);
  if (surah == null || total === 0) return null;
  const g = f.grades;
  return {
    surah,
    total,
    covered: Math.min(total, whole(f.ayahs_covered)),
    furthest: whole(f.furthest_ayah) > 0 ? Math.min(total, whole(f.furthest_ayah)) : null,
    recitations: whole(f.recitations),
    grades: {
      excellent: whole(g?.excellent),
      good: whole(g?.good),
      needs_work: whole(g?.needs_work),
      weak: whole(g?.weak),
    },
    lastGrade: gradeOf(f.last_grade),
    other: whole(f.other_recitations),
  };
}

/** The card's state (plan 7): a مقرر with no سورة, not started, partly done, complete. */
export type FocusStage = "noSurah" | "notStarted" | "partly" | "complete";

/** From the آيات covered against the total (not from the number of recitations). */
export function focusStage(f: CourseFocus): FocusStage {
  const s = surahFocus(f);
  if (!s) return "noSurah";
  if (s.covered === 0) return "notStarted";
  return s.covered >= s.total ? "complete" : "partly";
}

/** D16: her مقرر's teaching is over (it stays her card until she has a newer seat). */
export function focusEnded(f: CourseFocus): boolean {
  return f.state === "finished" || f.state === "archived";
}

/**
 * M8: her approved seat is in the مقرر that is being offered now, so the home
 * card «اختاري حلقتك» would only repeat what her مقرر card says. Once that
 * مقرر teaches or is over the choose card is left alone: it then speaks of
 * another (next year's) مقرر, or renders nothing.
 */
export function focusReplacesChooseCard(f: CourseFocus | null): boolean {
  return !!f && (f.state === "preparing" || f.state === "registration");
}

/** «افتحي السورة في المصحف»: `/mushaf/<page>` takes a page number (حفص), not a سورة. */
export function mushafHrefForSurah(surah: number): string {
  return `/mushaf/${getPageForSurahStart(surah, "hafs")}`;
}

/**
 * ST5: where `/mushaf` (no page in the address) opens: the first page of her
 * مقرر's سورة when `course_focus` has one, else page 1 as before.
 */
export function mushafStartHref(f: CourseFocus | null | undefined): string {
  const surah = f ? courseSurahOf(f.surah) : null;
  return surah == null ? "/mushaf/1" : mushafHrefForSurah(surah);
}

/** The series of her مقرر a row may belong to, and its سورة (ST4). */
export interface CourseRows {
  roomIds: ReadonlySet<string>;
  surah: number;
}

/**
 * ST4: her مقرر's series as far as the answers in hand tell: the seat's room,
 * plus any room in `rooms` of the same مقرر. Null with no focus or no سورة.
 */
export function courseRowsOf(
  f: CourseFocus | null,
  rooms: readonly { id: string; course_id?: string | null }[] = [],
): CourseRows | null {
  const surah = f ? courseSurahOf(f.surah) : null;
  if (!f || surah == null) return null;
  const ids = new Set<string>();
  if (f.room_id) ids.add(f.room_id);
  for (const r of rooms) if (r.course_id && r.course_id === f.course_id) ids.add(r.id);
  return ids.size > 0 ? { roomIds: ids, surah } : null;
}

/** D13, ST4: a row of another سورة in a series of her مقرر («خارج المقرر»). */
export function isOutsideCourse(
  r: { room_id: string | null; surah: number },
  rows: CourseRows | null | undefined,
): boolean {
  return !!rows && !!r.room_id && rows.roomIds.has(r.room_id) && r.surah !== rows.surah;
}
