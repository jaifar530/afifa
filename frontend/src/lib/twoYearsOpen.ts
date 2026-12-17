// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 SM5 (plan 4.2 "Next year's مقرر published while this year's still
// teaches", M4, M5, M11): under one مقرر a year two مقررات can be open at once,
// this year's and next year's. No screen asks to choose a مقرر then.
// - The student lands on the مقرر the server picks for the series choice
//   (phase B2): her seat's, else the one whose registration is open, else the
//   next to open, else the first. Her home card picks the same way from the
//   open list (`preferredOpenCourse`).
// - One line points to the other year while a student can still register there
//   (`otherYearCourse`).
// - The أميرة's blocks are titled by year, the one she can add to first
//   (`orderForAdding`).

import type { OpenCourse } from "../data/courses";

/** Registration is open now, or still to come. */
export function offersRegistration(c: Pick<OpenCourse, "state">): boolean {
  return c.state === "registration" || c.state === "preparing";
}

/**
 * The مقرر the series choice lands on without `course_id` (B2's order, open
 * list order kept on ties): her seat's (pending or approved), else the one in
 * registration, else the preparing one whose registration opens soonest,
 * else the first. Null for an empty list.
 */
export function preferredOpenCourse(courses: readonly OpenCourse[]): OpenCourse | null {
  return (
    courses.find((c) => c.my_seat) ??
    courses.find((c) => c.state === "registration") ??
    [...courses]
      .filter((c) => c.state === "preparing")
      .sort((a, b) => a.registration_opens_at.localeCompare(b.registration_opens_at))[0] ??
    courses[0] ??
    null
  );
}

/** The other open مقرر a student may still register in, beside `shownId`, else null. */
export function otherYearCourse(courses: readonly OpenCourse[], shownId: string | null | undefined): OpenCourse | null {
  return courses.find((c) => c.id !== shownId && offersRegistration(c)) ?? null;
}

/**
 * The أميرة's blocks: those she can add a series to first (not locked for her,
 * not finished), the open list's order kept otherwise.
 */
export function orderForAdding<C extends Pick<OpenCourse, "state" | "teacher_add_closed">>(
  courses: readonly C[],
  lockedForHer: boolean,
): C[] {
  const canAdd = (c: C) => !(lockedForHer && c.teacher_add_closed) && c.state !== "finished" && c.state !== "archived";
  return courses
    .map((c, i) => ({ c, i }))
    .sort((a, b) => Number(canAdd(b.c)) - Number(canAdd(a.c)) || a.i - b.i)
    .map((x) => x.c);
}
