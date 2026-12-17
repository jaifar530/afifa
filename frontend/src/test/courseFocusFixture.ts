// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W4: `course_focus` as the server answers it (contract 5;
// `backend/tests/af049_course_focus.rs` `t_focus_not_started_partly_complete`
// and `t_focus_course_without_surah`): a seat in a مقرر of سورة الملك (30
// آيات) not started, partly done, complete; and a مقرر with no سورة.

import type { CourseFocus } from "../types";

const base = (): CourseFocus => ({
  course_id: "c1",
  course_name: "سورة الملك",
  academic_year: "1448",
  state: "running",
  room_id: "r1",
  room_name: "سلسلة الأحد",
  surah: 67,
  ayahs_total: 30,
  ayahs_covered: 0,
  furthest_ayah: null,
  recitations: 0,
  grades: { excellent: 0, good: 0, needs_work: 0, weak: 0 },
  last_grade: null,
  last_recited_at: null,
  other_recitations: 0,
});

/** A مقرر with no سورة: name, ids and state; every figure null. */
export function focusNoSurah(over: Partial<CourseFocus> = {}): CourseFocus {
  return {
    ...base(),
    course_name: "مقرر الحفظ",
    surah: null,
    ayahs_total: null,
    ayahs_covered: null,
    furthest_ayah: null,
    recitations: null,
    grades: null,
    last_grade: null,
    last_recited_at: null,
    other_recitations: null,
    ...over,
  };
}

/** Seated, nothing counted yet. */
export function focusNotStarted(over: Partial<CourseFocus> = {}): CourseFocus {
  return { ...base(), state: "registration", ...over };
}

/** 14 of 30 آيات, three counted rows, the last graded «جيد». */
export function focusPartly(over: Partial<CourseFocus> = {}): CourseFocus {
  return {
    ...base(),
    ayahs_covered: 14,
    furthest_ayah: 14,
    recitations: 3,
    grades: { excellent: 1, good: 2, needs_work: 0, weak: 0 },
    last_grade: "good",
    last_recited_at: "2026-12-01T10:00:00Z",
    other_recitations: 1,
    ...over,
  };
}

/** The whole سورة. */
export function focusComplete(over: Partial<CourseFocus> = {}): CourseFocus {
  return {
    ...base(),
    ayahs_covered: 30,
    furthest_ayah: 30,
    recitations: 5,
    grades: { excellent: 2, good: 2, needs_work: 1, weak: 0 },
    last_grade: "excellent",
    last_recited_at: "2026-12-10T10:00:00Z",
    other_recitations: 1,
    ...over,
  };
}
