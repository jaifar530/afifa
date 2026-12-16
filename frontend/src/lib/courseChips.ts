// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 (build notes 1.8 W2): the مقرر level shows on the agenda, the
// next-session card, the calendar, the reminders banner and the change-request
// lists only when the rows in hand span more than one مقرر. Rows of an older
// server carry no `course_id` and never show a chip.

export interface CourseRef {
  course_id?: string | null;
  course_name?: string | null;
}

/** The distinct مقررات of the rows (by id, first name seen), in order. */
export function distinctCourses(items: readonly CourseRef[]): { id: string; name: string }[] {
  const out: { id: string; name: string }[] = [];
  for (const it of items) {
    if (!it.course_id) continue;
    const known = out.find((c) => c.id === it.course_id);
    if (!known) out.push({ id: it.course_id, name: it.course_name?.trim() || "" });
    else if (!known.name && it.course_name?.trim()) known.name = it.course_name.trim();
  }
  return out;
}

/** True when the rows hold حلقات of more than one مقرر. */
export function spansCourses(items: readonly CourseRef[]): boolean {
  return distinctCourses(items).length > 1;
}
