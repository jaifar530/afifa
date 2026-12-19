// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 WZ3 (plan 4.5 "Where it starts", 5.1, M27): what the staff home card
// «مقرر العام» says, from the admin list of مقررات (`GET /api/admin/courses`,
// each with its state and totals). Pure: the clock is passed in.
//
// Under one مقرر a year (D18):
// - no مقرر at all → "none" (set up the year's مقرر);
// - one row per مقرر that is not finished or archived, oldest first (under
//   "one" at most this year's and next year's): a draft, the أميرات adding
//   their series, registration open, teaching;
// - the newest مقرر calls for next year's set-up once it is within 30 days of
//   its last teaching day ("ending") or over ("finished", also once archived).
//   A newer مقرر, even a draft, means next year is already under way: no call.
// Under several: the year's مقررات count and a link to «المقررات».

import { yearKey, type AcademicYear, type Course } from "../data/courses";

/** From this many days before the last teaching day the card calls for next year. */
export const ENDING_DAYS = 30;

export type YearCourseRow =
  | { kind: "draft"; course: Course }
  | { kind: "preparing"; course: Course; done: number | null; total: number | null }
  | { kind: "registration"; course: Course; enrolled: number | null }
  | { kind: "running"; course: Course }
  | { kind: "ending"; course: Course }
  | { kind: "finished"; course: Course };

export type YearCourseView =
  | { kind: "none" }
  | { kind: "rows"; rows: YearCourseRow[] }
  | { kind: "several"; year: string; count: number };

/** The calendar day `YYYY-MM-DD` of `now` in `timeZone` (Muscat when unknown). */
export function dayIn(now: Date, timeZone: string | null | undefined): string {
  const fmt = (tz: string) =>
    new Intl.DateTimeFormat("en-CA", { timeZone: tz, year: "numeric", month: "2-digit", day: "2-digit" }).format(now);
  try {
    return fmt(timeZone || "Asia/Muscat");
  } catch {
    return fmt("Asia/Muscat");
  }
}

/** Whole days from `a` to `b` (both `YYYY-MM-DD`). */
export function daysBetween(a: string, b: string): number {
  const ms = (d: string) => Date.UTC(Number(d.slice(0, 4)), Number(d.slice(5, 7)) - 1, Number(d.slice(8, 10)));
  return Math.round((ms(b) - ms(a)) / 86_400_000);
}

function archived(c: Course): boolean {
  return c.state === "archived" || Boolean(c.archived_at);
}

/** Oldest first: teaching start, then registration opening. */
function byStart(a: Course, b: Course): number {
  return (
    a.teaching_starts_on.localeCompare(b.teaching_starts_on) ||
    a.registration_opens_at.localeCompare(b.registration_opens_at) ||
    a.id.localeCompare(b.id)
  );
}

function yearOf(c: Course): string {
  return c.academic_year_id || `name:${c.academic_year}`;
}

function rowOf(c: Course): YearCourseRow {
  switch (c.state) {
    case "draft":
      return { kind: "draft", course: c };
    case "preparing": {
      // No أميرة counted yet (none on the platform, or, with two years open,
      // none invited to this one: the server's AF-046 rule): no «٠ من ٠».
      const counted = c.totals && c.totals.teachers_total > 0 ? c.totals : null;
      return {
        kind: "preparing",
        course: c,
        done: counted ? counted.teachers_confirmed : null,
        total: counted ? counted.teachers_total : null,
      };
    }
    case "registration":
      return { kind: "registration", course: c, enrolled: c.totals ? c.totals.enrolled_total : null };
    default:
      return { kind: "running", course: c };
  }
}

/**
 * The card's content. `one` is the D18 layout (`isOneCourseMode`); `now` the
 * clock. The rows are not filtered for AF-050 here: the card hides "none" and
 * the draft rows while «ابدئي من هنا» is shown.
 */
export function yearCourseView(courses: readonly Course[], one: boolean, now: Date): YearCourseView {
  if (courses.length === 0) return { kind: "none" };
  const newest = [...courses].sort(byStart).at(-1)!;

  if (!one) {
    const open = courses.filter((c) => !archived(c) && c.state !== "draft" && c.state !== "finished").sort(byStart);
    const focus = open[0] ?? newest;
    const inYear = courses.filter((c) => yearOf(c) === yearOf(focus));
    // A year whose مقررات are all archived still names how many it had.
    const count = inYear.filter((c) => !archived(c)).length || inYear.length;
    return { kind: "several", year: focus.academic_year, count };
  }

  const rows: YearCourseRow[] = courses
    .filter((c) => !archived(c) && c.state !== "finished")
    .sort(byStart)
    .map((c) => {
      const row = rowOf(c);
      if (row.kind !== "running" || c.id !== newest.id) return row;
      const left = daysBetween(dayIn(now, c.timezone), c.teaching_ends_on);
      return left <= ENDING_DAYS ? { kind: "ending", course: c } : row;
    });
  if (archived(newest) || newest.state === "finished") rows.push({ kind: "finished", course: newest });
  return { kind: "rows", rows };
}

/** The wizard filled from this مقرر as last year's (W1: `?from=<course id>`). */
export function setupNextHref(courseId: string): string {
  return `/admin/courses/setup?from=${encodeURIComponent(courseId)}`;
}

// AF-052 (fix 1): the year grouping of «المقررات» and the rule of its «إعداد
// العام القادم», moved here from `pages/admin/CoursesPage.tsx` so the مقرر page
// offers the same button on the same مقرر.

export interface YearGroup {
  key: string;
  /** The year record (absent without the years list or for a مقرر whose year is not in it). */
  year: AcademicYear | null;
  name: string;
  courses: Course[];
}

/** Years newest first (the server's order); a مقرر joins its year by id, else by the year's key. */
export function groupByYear(courses: Course[], years: AcademicYear[] | null): YearGroup[] {
  if (years) {
    const used = new Set<string>();
    const groups: YearGroup[] = years.map((y) => {
      const mine = courses.filter(
        (c) => c.academic_year_id === y.id || (!c.academic_year_id && yearKey(c.academic_year) === yearKey(y.name)),
      );
      for (const c of mine) used.add(c.id);
      return { key: y.id, year: y, name: y.name, courses: mine };
    });
    const rest = courses.filter((c) => !used.has(c.id));
    return rest.length > 0 ? [...groups, ...groupByYear(rest, null)] : groups;
  }
  const byKey = new Map<string, YearGroup>();
  for (const c of courses) {
    const key = yearKey(c.academic_year);
    const g = byKey.get(key) ?? { key: `text:${key}`, year: null, name: c.academic_year, courses: [] };
    g.courses.push(c);
    byKey.set(key, g);
  }
  return [...byKey.entries()].sort(([a], [b]) => b.localeCompare(a, "en", { numeric: true })).map(([, g]) => g);
}

/** AF-049 W2: the year's مقرر under one مقرر a year: its non-archived one,
 * else its latest archived one (latest teaching start); null without any. */
export function yearCourseOf(courses: Course[]): Course | null {
  const latest = (list: Course[]) =>
    list.reduce<Course | null>((best, c) => (!best || c.teaching_starts_on > best.teaching_starts_on ? c : best), null);
  return latest(courses.filter((c) => !archived(c))) ?? latest(courses);
}

/** AF-049 W2: «إعداد العام القادم» belongs to the newest year that has a
 * مقرر, once that مقرر is published (not a draft); its id goes to the wizard
 * as last year's (`?from=`). */
export function setupFromOf(groups: YearGroup[]): { key: string; courseId: string } | null {
  for (const g of groups) {
    const c = yearCourseOf(g.courses);
    if (c) return c.state === "draft" ? null : { key: g.key, courseId: c.id };
  }
  return null;
}
