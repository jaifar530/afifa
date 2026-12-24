// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 T2: the page the live مصحف opens on.
//
// Before AF-049 the أميرة's tab started on page 1 and a following student saw
// page 1 until a page was sent. A حلقة of a مقرر with a سورة now opens on the
// first page of that سورة instead. A page that is already known always wins,
// so nothing moves on a reconnect or after a page was sent:
//
//   1. the page the room state holds (the server keeps the last page sent);
//   2. the page this tab already chose (she turned a page, or the first page
//      was already set; on a reconnect the tab keeps it);
//   3. the page of the current آية in the room state (students follow it);
//   4. the first page of the مقرر's سورة, in the حلقة's رواية;
//   5. page 1.

import { getPageForAyah, getPageForSurahStart, getSurahAyahAtPageStart, getSurahRangeOnPage, getTotalPages } from "./quranService";
import type { Riwaya } from "./quranService";
import { courseSurahOf } from "./courseSurah";

export interface LiveFirstPageInput {
  /** `current_page` of the room state; null or absent when no page was sent in this حلقة. */
  serverPage?: number | null;
  /** `current_ayah` of the room state. */
  serverAyah?: { surah: number; ayah: number } | null;
  /** The page this tab shows now. Used only with `localPageChosen`. */
  localPage?: number | null;
  /**
   * True once this tab chose its page itself: she turned a page before the
   * room state came, or the first page was already set (a reconnect).
   */
  localPageChosen?: boolean;
  /** The حلقة's `course_surah` (null for a free حلقة or a مقرر without a سورة). */
  courseSurah?: number | null;
  riwaya: Riwaya;
}

function validPage(p: number | null | undefined, total: number): number | null {
  if (typeof p !== "number" || !Number.isInteger(p)) return null;
  return p >= 1 && p <= total ? p : null;
}

export function liveFirstPage({
  serverPage,
  serverAyah,
  localPage,
  localPageChosen = false,
  courseSurah,
  riwaya,
}: LiveFirstPageInput): number {
  const total = getTotalPages(riwaya);

  const fromServer = validPage(serverPage, total);
  if (fromServer != null) return fromServer;

  if (localPageChosen) {
    const local = validPage(localPage, total);
    if (local != null) return local;
  }

  if (serverAyah) {
    const p = validPage(getPageForAyah(serverAyah.surah, serverAyah.ayah, riwaya), total);
    if (p != null) return p;
  }

  const surah = courseSurahOf(courseSurah);
  if (surah != null) {
    const p = validPage(getPageForSurahStart(surah, riwaya), total);
    if (p != null) return p;
  }

  return 1;
}

export type TeacherSeed =
  /** A page was sent earlier in this حلقة: her tab takes it, nothing is sent (as before AF-049). */
  | { action: "adoptServer"; page: number }
  /** No page yet: her tab moves to `page` (the مقرر's سورة) and sends it. */
  | { action: "send"; page: number }
  /** No page yet and nothing to change: her current page is sent as before. */
  | { action: "keep" };

/**
 * The أميرة's one-shot seed when the room state first reaches her tab in a
 * حلقة. The live page calls it once per حلقة (a ref guards it), so a reconnect
 * or a later room state never moves her page.
 */
export function teacherSeed({
  serverPage,
  teacherPage,
  pageChosen,
  courseSurah,
  riwaya,
}: {
  serverPage: number | null | undefined;
  /** The page her tab shows now (1 until she turns a page). */
  teacherPage: number;
  /** She turned a page herself before the room state came. */
  pageChosen: boolean;
  courseSurah: number | null | undefined;
  riwaya: Riwaya;
}): TeacherSeed {
  if (serverPage != null) return { action: "adoptServer", page: serverPage };
  const first = liveFirstPage({ localPage: teacherPage, localPageChosen: pageChosen, courseSurah, riwaya });
  return first !== teacherPage ? { action: "send", page: first } : { action: "keep" };
}

/** AF-049 T4: the page shows (part of) the سورة. */
export function pageShowsSurah(page: number, surah: number, riwaya: Riwaya): boolean {
  const { startSurah, endSurah } = getSurahRangeOnPage(page, riwaya);
  return surah >= startSurah && surah <= endSurah;
}

/**
 * AF-069: the آية to propose for a turn in which nothing was tapped: the first
 * on the page on screen, or the start of the مقرر's سورة when that سورة begins
 * lower down on the same page.
 */
export function firstAyahOnScreen(page: number, courseSurah: number | null | undefined, riwaya: Riwaya): { surah: number; ayah: number } {
  const [surah, ayah] = getSurahAyahAtPageStart(page, riwaya);
  const course = courseSurahOf(courseSurah);
  if (course != null && course !== surah && pageShowsSurah(page, course, riwaya)) return { surah: course, ayah: 1 };
  return { surah, ayah };
}
