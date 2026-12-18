// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 (WZ1, plan 4.5): the state of the wizard «إعداد مقرر العام» and its
// rules, kept apart from the screens. Nothing is written before step 5; the
// typed values live in `sessionStorage` under one key so a refresh on a phone
// keeps them. A new year is only a name here: step 5 sends it as
// `academic_year` and the server finds or makes the year in the same
// transaction as the مقرر (D22), so a refused مقرر leaves no empty year.

import { cleanBreaks } from "../CourseForm";
import {
  COURSE_DEFAULTS,
  COURSE_VALUE_RANGES,
  parseWhole,
  yearKey,
  type AcademicYear,
  type Course,
  type CourseBreak,
  type CourseValueKey,
} from "../../../data/courses";
import { DEFAULT_TIMEZONE, localInputToUtc, utcToLocalInput } from "../../../lib/sessionTime";

export const SETUP_STORAGE_KEY = "afifa.courseSetup.v1";
export const SETUP_STEPS = ["year", "surah", "calendar", "values", "review"] as const;
export type SetupStep = 1 | 2 | 3 | 4 | 5;
/** «البدء من»: last year's مقرر moved 52 weeks, a fresh set-up, or (under
 * "several") a مقرر of the same year, dates as they are. */
export type SetupStart = "last" | "fresh" | "same";

/** 52 weeks: the same weekdays a year later (as the year copy's default). */
export const SHIFT_DAYS = 364;

export type SetupValues = Record<CourseValueKey, string>;

export interface SetupDraft {
  v: 1;
  step: SetupStep;
  /** An existing year, or null with `newYearName` (made at step 5). */
  yearId: string | null;
  newYearName: string | null;
  start: SetupStart;
  /** The مقرر copied from (`last` or `same`). */
  sourceId: string | null;
  /** `?from=<id>` of «نسخ إلى سنة جديدة»: preferred as last year's مقرر. */
  preferredSourceId: string | null;
  /** What steps 3 and 4 were filled from (`fresh`, `last:<id>`, `same:<id>`):
   * a change of «البدء من» fills them again, a refresh does not. */
  filledFrom: string | null;
  surah: number | null;
  /** AF-052 (fix 2): the سورة the wizard suggested at step 2 (the one after
   * last year's in مصحف order), kept while she has not picked one herself;
   * null once she picks, or with no suggestion. */
  suggestedSurah: number | null;
  customName: string;
  descriptionAr: string;
  descriptionEn: string;
  timezone: string;
  /** `datetime-local` text in `timezone`. */
  regOpens: string;
  regCloses: string;
  /** `YYYY-MM-DD`. */
  teachFrom: string;
  teachTo: string;
  breaks: CourseBreak[];
  values: SetupValues;
  sortOrder: string;
  copySeries: boolean;
}

export function defaultValues(): SetupValues {
  const out = {} as SetupValues;
  for (const [k, v] of Object.entries(COURSE_DEFAULTS)) out[k as CourseValueKey] = String(v);
  return out;
}

export function emptyDraft(preferredSourceId: string | null = null): SetupDraft {
  return {
    v: 1,
    step: 1,
    yearId: null,
    newYearName: null,
    start: "fresh",
    sourceId: null,
    preferredSourceId,
    filledFrom: null,
    surah: null,
    suggestedSurah: null,
    customName: "",
    descriptionAr: "",
    descriptionEn: "",
    timezone: DEFAULT_TIMEZONE,
    regOpens: "",
    regCloses: "",
    teachFrom: "",
    teachTo: "",
    breaks: [],
    values: defaultValues(),
    sortOrder: "0",
    copySeries: false,
  };
}

const isStr = (v: unknown): v is string => typeof v === "string";
const isStrOrNull = (v: unknown): v is string | null => v === null || typeof v === "string";

/** The stored draft when its shape is right, else null (a stale or broken one is dropped). */
export function readDraft(raw: string | null): SetupDraft | null {
  if (!raw) return null;
  let d: unknown;
  try {
    d = JSON.parse(raw);
  } catch {
    return null;
  }
  if (!d || typeof d !== "object") return null;
  const o = d as Record<string, unknown>;
  const base = emptyDraft();
  if (o.v !== 1 || ![1, 2, 3, 4, 5].includes(o.step as number)) return null;
  if (!isStrOrNull(o.yearId) || !isStrOrNull(o.newYearName) || !isStrOrNull(o.sourceId)) return null;
  if (!["last", "fresh", "same"].includes(o.start as string)) return null;
  const surah = o.surah === null || (typeof o.surah === "number" && Number.isInteger(o.surah) && o.surah >= 1 && o.surah <= 114) ? (o.surah as number | null) : null;
  // AF-052: absent in a draft stored before the suggestion existed.
  const suggestedSurah = surahNumber(o.suggestedSurah);
  const values = { ...base.values };
  if (o.values && typeof o.values === "object") {
    for (const k of Object.keys(values) as CourseValueKey[]) {
      const v = (o.values as Record<string, unknown>)[k];
      if (isStr(v)) values[k] = v;
    }
  }
  const breaks = Array.isArray(o.breaks)
    ? (o.breaks as unknown[])
        .filter((b): b is Record<string, unknown> => !!b && typeof b === "object")
        .map((b) => ({ starts_on: isStr(b.starts_on) ? b.starts_on : "", ends_on: isStr(b.ends_on) ? b.ends_on : "", label: isStr(b.label) ? b.label : "" }))
    : [];
  const text = (k: keyof SetupDraft) => (isStr(o[k]) ? (o[k] as string) : (base[k] as string));
  return {
    v: 1,
    step: o.step as SetupStep,
    yearId: o.yearId as string | null,
    newYearName: o.newYearName as string | null,
    start: o.start as SetupStart,
    sourceId: o.sourceId as string | null,
    preferredSourceId: isStrOrNull(o.preferredSourceId) ? o.preferredSourceId : null,
    filledFrom: isStrOrNull(o.filledFrom) ? o.filledFrom : null,
    surah,
    suggestedSurah,
    customName: text("customName"),
    descriptionAr: text("descriptionAr"),
    descriptionEn: text("descriptionEn"),
    timezone: text("timezone") || DEFAULT_TIMEZONE,
    regOpens: text("regOpens"),
    regCloses: text("regCloses"),
    teachFrom: text("teachFrom"),
    teachTo: text("teachTo"),
    breaks,
    values,
    sortOrder: text("sortOrder"),
    copySeries: o.copySeries === true,
  };
}

/** A whole سورة number 1..114, else null. */
function surahNumber(v: unknown): number | null {
  return typeof v === "number" && Number.isInteger(v) && v >= 1 && v <= 114 ? v : null;
}

/** AF-052 (fix 2): the سورة after `last` in مصحف order; none after 114. */
export function nextSurahAfter(last: number | null | undefined): number | null {
  const n = surahNumber(last);
  return n !== null && n < 114 ? n + 1 : null;
}

/**
 * AF-052 (fix 2, owner-reversible): leaving step 1 with «البدء من» last
 * year's مقرر, step 2 suggests the سورة after last year's. It never replaces
 * a سورة she picked or one restored from the stored draft; a suggestion she
 * has not touched follows a change of «البدء من» (and goes when there is
 * nothing to suggest).
 */
export function suggestSurah(d: SetupDraft, start: SetupStart, source: Course | null): SetupDraft {
  const suggestion = start === "last" && source ? nextSurahAfter(source.surah) : null;
  const untouched = d.suggestedSurah !== null && d.surah === d.suggestedSurah;
  if (untouched) return { ...d, surah: suggestion, suggestedSurah: suggestion };
  if (d.surah === null && suggestion !== null) return { ...d, surah: suggestion, suggestedSurah: suggestion };
  return d.suggestedSurah === null ? d : { ...d, suggestedSurah: null };
}

/** `sessionStorage` may be missing or full (private mode): never throw. */
export function loadDraft(): SetupDraft | null {
  try {
    return readDraft(window.sessionStorage.getItem(SETUP_STORAGE_KEY));
  } catch {
    return null;
  }
}

export function saveDraft(d: SetupDraft): void {
  try {
    window.sessionStorage.setItem(SETUP_STORAGE_KEY, JSON.stringify(d));
  } catch {
    // The wizard still works; only a refresh loses the values.
  }
}

export function clearDraft(): void {
  try {
    window.sessionStorage.removeItem(SETUP_STORAGE_KEY);
  } catch {
    // Nothing to clear.
  }
}

/** A calendar date moved by whole days («YYYY-MM-DD»). */
export function shiftDate(date: string, days: number): string {
  const m = /^(\d{4})-(\d{2})-(\d{2})$/.exec(date);
  if (!m) return date;
  const d = new Date(Date.UTC(Number(m[1]), Number(m[2]) - 1, Number(m[3]) + days));
  return d.toISOString().slice(0, 10);
}

/** A `datetime-local` text moved by whole days, the wall-clock time kept. */
export function shiftLocalInput(value: string, days: number): string {
  return value.length >= 10 ? `${shiftDate(value.slice(0, 10), days)}${value.slice(10)}` : value;
}

/** The courses of a year (by id, else by the year's key for older rows). */
export function coursesOfYear(courses: Course[], year: { id: string | null; name: string }): Course[] {
  return courses.filter((c) =>
    year.id && c.academic_year_id ? c.academic_year_id === year.id : yearKey(c.academic_year) === yearKey(year.name),
  );
}

const live = (c: Course) => c.state !== "archived" && !c.archived_at;

/** The non-archived مقررات of a year. */
export function liveCoursesOfYear(courses: Course[], year: { id: string | null; name: string }): Course[] {
  return coursesOfYear(courses, year).filter(live);
}

/**
 * «مقرر العام الماضي»: the latest مقرر (teaching starts latest; archived ones
 * count, archiving at the year's end is the usual path) of a year older than
 * the chosen one. The years list is newest first (the server's order); a new
 * year is newer than all. `preferred` (from «نسخ إلى سنة جديدة») wins when it
 * belongs to an older year.
 */
export function lastYearCourse(
  courses: Course[],
  years: AcademicYear[],
  chosen: { id: string | null; name: string } | null,
  preferred: string | null,
): Course | null {
  if (!chosen) return null;
  const at = chosen.id ? years.findIndex((y) => y.id === chosen.id) : -1;
  const older = chosen.id ? (at < 0 ? [] : years.slice(at + 1)) : years.filter((y) => yearKey(y.name) !== yearKey(chosen.name));
  const pool = older.flatMap((y) => coursesOfYear(courses, { id: y.id, name: y.name }));
  const pref = preferred ? pool.find((c) => c.id === preferred) : undefined;
  if (pref) return pref;
  return pool.reduce<Course | null>((best, c) => (!best || c.teaching_starts_on > best.teaching_starts_on ? c : best), null);
}

/** Steps 3 and 4 filled from «البدء من» (dates moved 52 weeks from last year's,
 * as they are from a مقرر of the same year, empty for a fresh set-up). */
export function fillFrom(d: SetupDraft, start: SetupStart, source: Course | null): SetupDraft {
  if (start === "fresh" || !source) {
    return {
      ...d,
      filledFrom: "fresh",
      timezone: DEFAULT_TIMEZONE,
      regOpens: "",
      regCloses: "",
      teachFrom: "",
      teachTo: "",
      breaks: [],
      values: defaultValues(),
      sortOrder: "0",
      copySeries: false,
    };
  }
  const days = start === "last" ? SHIFT_DAYS : 0;
  const tz = source.timezone || DEFAULT_TIMEZONE;
  const values = defaultValues();
  for (const k of Object.keys(values) as CourseValueKey[]) {
    const v = source[k];
    if (typeof v === "number") values[k] = String(v);
  }
  return {
    ...d,
    filledFrom: `${start}:${source.id}`,
    timezone: tz,
    regOpens: shiftLocalInput(utcToLocalInput(source.registration_opens_at, tz), days),
    regCloses: shiftLocalInput(utcToLocalInput(source.registration_closes_at, tz), days),
    teachFrom: shiftDate(source.teaching_starts_on, days),
    teachTo: shiftDate(source.teaching_ends_on, days),
    breaks: source.breaks.map((b) => ({ starts_on: shiftDate(b.starts_on, days), ends_on: shiftDate(b.ends_on, days), label: b.label ?? "" })),
    values,
    sortOrder: String(source.sort_order ?? 0),
    copySeries: start === "last",
  };
}

/** Midnight at the start of a calendar day in `tz`. */
export function dayStart(date: string, tz: string): Date | null {
  return localInputToUtc(`${date}T00:00`, tz);
}

/** The server's period of a مقرر (`courses::period`): from the earlier of
 * registration opening and the first teaching day, to midnight after the last. */
export function coursePeriod(
  opens: Date,
  teachFrom: string,
  teachTo: string,
  tz: string,
): { start: Date; end: Date } | null {
  const first = dayStart(teachFrom, tz);
  const end = dayStart(shiftDate(teachTo, 1), tz);
  if (!first || !end) return null;
  return { start: opens < first ? opens : first, end };
}

/** The end of a مقرر's teaching (midnight after its last day, its own zone). */
export function teachingEnd(c: Course): Date | null {
  return dayStart(shiftDate(c.teaching_ends_on, 1), c.timezone || DEFAULT_TIMEZONE);
}

/** A non-archived مقرر whose period meets these dates (`course_overlap`). */
export function overlappingCourse(d: SetupDraft, courses: Course[]): Course | null {
  const opens = localInputToUtc(d.regOpens, d.timezone);
  if (!opens || !d.teachFrom || !d.teachTo) return null;
  const mine = coursePeriod(opens, d.teachFrom, d.teachTo, d.timezone);
  if (!mine) return null;
  for (const c of courses.filter(live)) {
    const theirs = coursePeriod(new Date(c.registration_opens_at), c.teaching_starts_on, c.teaching_ends_on, c.timezone || DEFAULT_TIMEZONE);
    if (theirs && mine.start < theirs.end && theirs.start < mine.end) return c;
  }
  return null;
}

/** The step-3 refusal codes the website can tell before sending, in order. */
export function calendarProblem(d: SetupDraft): string | null {
  const opens = localInputToUtc(d.regOpens, d.timezone);
  const closes = localInputToUtc(d.regCloses, d.timezone);
  if (!opens || !closes || !d.teachFrom || !d.teachTo) return "missing";
  if (opens >= closes) return "registration_order";
  if (d.teachFrom > d.teachTo) return "teaching_order";
  const end = dayStart(shiftDate(d.teachTo, 1), d.timezone);
  if (end && opens >= end) return "registration_after_teaching";
  if (d.breaks.some((b) => b.starts_on && b.ends_on && b.starts_on > b.ends_on)) return "break_order";
  return null;
}

/** «آخر يوم تضيف فيه الأميرات سلاسلهن»: the day before registration opens, in
 * the مقرر's zone (the server's `last_day_to_add`). */
export function lastDayToAdd(d: SetupDraft): string | null {
  return /^\d{4}-\d{2}-\d{2}T/.test(d.regOpens) ? shiftDate(d.regOpens.slice(0, 10), -1) : null;
}

/** The values (and, under "several", the order) to check, as typed. */
export function valuesToCheck(d: SetupDraft, one: boolean): Partial<Record<CourseValueKey | "sort_order", string>> {
  return one ? { ...d.values } : { ...d.values, sort_order: d.sortOrder };
}

/** The body of `POST /api/admin/courses` (fresh) or `…/{id}/clone`. */
export function setupBody(d: SetupDraft, opts: { one: boolean; year: { id: string | null; name: string }; clone: boolean }) {
  const numbers = {} as Record<CourseValueKey, number>;
  for (const k of Object.keys(d.values) as CourseValueKey[]) numbers[k] = parseWhole(d.values[k], COURSE_VALUE_RANGES[k]) ?? COURSE_DEFAULTS[k];
  const custom = opts.one ? "" : d.customName.trim();
  return {
    surah: d.surah,
    // A custom name has no English one: a copy would otherwise keep the
    // source's English name (of another سورة).
    ...(custom ? { name_ar: custom, name_en: null } : {}),
    ...(opts.year.id ? { academic_year_id: opts.year.id } : {}),
    academic_year: opts.year.name,
    timezone: d.timezone,
    registration_opens_at: localInputToUtc(d.regOpens, d.timezone)?.toISOString() ?? "",
    registration_closes_at: localInputToUtc(d.regCloses, d.timezone)?.toISOString() ?? "",
    teaching_starts_on: d.teachFrom,
    teaching_ends_on: d.teachTo,
    breaks: cleanBreaks(d.breaks),
    ...numbers,
    // Sent even when empty: a copy would otherwise inherit last year's line.
    description_ar: d.descriptionAr.trim() || null,
    description_en: opts.one ? null : d.descriptionEn.trim() || null,
    ...(opts.one ? {} : { sort_order: parseWhole(d.sortOrder, COURSE_VALUE_RANGES.sort_order) ?? 0 }),
    ...(opts.clone ? { copy_series: d.start === "last" && d.copySeries } : {}),
  };
}

/** The step a server refusal belongs to. */
export function stepOfCode(code: string | null): SetupStep {
  switch (code) {
    case "year_has_course":
    case "year_exists":
    case "year_not_found":
    case "year_required":
    case "same_year":
      return 1;
    case "surah_required":
    case "invalid_surah":
    case "invalid_name":
    case "invalid_description":
    case "invalid_text":
      return 2;
    case "course_overlap":
    case "registration_order":
    case "teaching_order":
    case "registration_after_teaching":
    case "break_order":
    case "too_many_breaks":
    case "missing_dates":
    case "invalid_timezone":
      return 3;
    case "invalid_value":
      return 4;
    default:
      return 5;
  }
}
