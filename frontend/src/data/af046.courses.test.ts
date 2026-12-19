// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 phase W1: the data helpers of several مقررات in one academic year
// (build notes 1.2, 1.3, 1.8): the year key (same rule as migration 098), the
// "several open" rule, the link to «اختاري حلقتك», the settings body (only
// what changed; never `parallel_courses` without the right), the refusals of
// the contract with their texts, and the keys carrying the مقرر.

import { describe, expect, it, vi } from "vitest";
import ar from "../i18n/locales/ar.json";
import en from "../i18n/locales/en.json";
import fr from "../i18n/locales/fr.json";
import { courseKeys } from "../lib/queryKeys";
import {
  chooseSeriesHref,
  cloneInYearBody,
  courseDescription,
  courseErrorKey,
  courseErrorText,
  courseName,
  courseSettingsDiff,
  severalOpen,
  yearKey,
  type Course,
  type OpenCourse,
  type OpenCourses,
} from "./courses";
import { SEAT_ERROR_CODES, seatErrorKey, seatErrorText } from "./seriesChoice";
import { seriesOfRefusal } from "./rooms";

const t = (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${JSON.stringify(opts)}` : key);
const refusal = (code: string, extra: Record<string, unknown> = {}) => ({
  isAxiosError: true,
  response: { status: 409, data: { error: code, code, ...extra } },
});

function lookup(dict: unknown, path: string): unknown {
  return path.split(".").reduce<unknown>((n, k) => (n && typeof n === "object" ? (n as Record<string, unknown>)[k] : undefined), dict);
}

function open(id: string, over: Partial<OpenCourse> = {}): OpenCourse {
  return {
    id,
    name_ar: `مقرر ${id}`,
    name_en: null,
    academic_year_id: "y1",
    academic_year: "1448",
    state: "registration",
    registration_opens_at: "2027-01-10T04:00:00Z",
    registration_closes_at: "2027-01-20T04:00:00Z",
    teaching_starts_on: "2027-01-24",
    teaching_ends_on: "2027-05-30",
    last_day_to_add: "2027-01-09",
    teacher_add_closed: true,
    series_count: 3,
    seats_free: 20,
    ...over,
  };
}

const list = (courses: OpenCourse[]): OpenCourses => ({
  courses,
  parallel_courses: true,
  teacher_course_limit: 1,
  series_approval: false,
  now: "2027-01-12T00:00:00Z",
});

describe("AF-046 year key (same rule as academic_year_key in migration 098)", () => {
  it("puts «١٤٤٨هـ», «1448 هـ», « 1448 » and «۱۴۴۸» on one key", () => {
    for (const v of ["١٤٤٨هـ", "1448 هـ", " 1448 ", "۱۴۴۸", "1448ه", "1448", "١٤٤٨ ـهـ"]) expect(yearKey(v), v).toBe("1448");
  });
  it("keeps a range and lower-cases Latin letters", () => {
    expect(yearKey("1447-1448")).toBe("1447-1448");
    expect(yearKey("١٤٤٧ - ١٤٤٨")).toBe("1447-1448");
    expect(yearKey("AY 2027")).toBe("ay2027");
  });
});

describe("AF-046 the مقرر level only when several are open", () => {
  it("is null for no list, an error, none or one; the list for two or more", () => {
    expect(severalOpen({})).toBeNull();
    expect(severalOpen({ isError: true, data: list([open("a"), open("b")]) })).toBeNull();
    expect(severalOpen({ data: list([]) })).toBeNull();
    expect(severalOpen({ data: list([open("a")]) })).toBeNull();
    expect(severalOpen({ data: list([open("a"), open("b")]) })?.map((c) => c.id)).toEqual(["a", "b"]);
  });

  it("links to «اختاري حلقتك» with the مقرر only then", () => {
    expect(chooseSeriesHref("c1", false)).toBe("/choose-series");
    expect(chooseSeriesHref(null, true)).toBe("/choose-series");
    expect(chooseSeriesHref("c1", true)).toBe("/choose-series?course=c1");
  });

  it("names and describes a مقرر in the interface language", () => {
    expect(courseName({ name_ar: "سورة مريم", name_en: "Maryam" }, "en")).toBe("Maryam");
    expect(courseName({ name_ar: "سورة مريم", name_en: null }, "en")).toBe("سورة مريم");
    expect(courseName({ name_ar: "سورة مريم", name_en: "Maryam" }, "ar")).toBe("سورة مريم");
    expect(courseDescription({ description_ar: "وصف", description_en: null }, "en")).toBe("وصف");
    expect(courseDescription({ description_ar: " ", description_en: "" }, "ar")).toBeNull();
  });

  it("keeps the open list, the years, the settings and the per-مقرر choice under the courses prefix", () => {
    for (const k of [courseKeys.open(), courseKeys.years(), courseKeys.settings(), courseKeys.choice({}, "c1")])
      expect(k[0]).toBe("courses");
    expect(courseKeys.choice({ days: "1" }, "c1")).toEqual(["courses", "choice", "c1", "days=1"]);
    expect(courseKeys.choice({})).toEqual(["courses", "choice", "current", ""]);
  });
});

describe("AF-046 course settings body", () => {
  const before = { parallel_courses: false, teacher_course_limit: 1, series_approval: true, can_change_parallel: false };

  it("sends only the changed keys", () => {
    expect(courseSettingsDiff(before, { parallel_courses: false, teacher_course_limit: 1, series_approval: true })).toEqual({});
    expect(courseSettingsDiff(before, { teacher_course_limit: 3, series_approval: true })).toEqual({ teacher_course_limit: 3 });
    expect(courseSettingsDiff(before, { series_approval: false })).toEqual({ series_approval: false });
  });

  it("never sends parallel_courses without the right to change it", () => {
    expect(courseSettingsDiff(before, { parallel_courses: true, teacher_course_limit: 2 })).toEqual({ teacher_course_limit: 2 });
    expect(courseSettingsDiff({ ...before, can_change_parallel: true }, { parallel_courses: true })).toEqual({
      parallel_courses: true,
    });
  });
});

describe("AF-046 «نسخ داخل العام» body", () => {
  it("keeps the year, dates, breaks and values, takes the new name and copies no series", () => {
    const source = {
      id: "c1",
      name_ar: "سورة مريم",
      name_en: null,
      academic_year: "1448",
      academic_year_id: "y1",
      timezone: "Asia/Muscat",
      registration_opens_at: "2027-01-10T04:00:00Z",
      registration_closes_at: "2027-01-20T04:00:00Z",
      teaching_starts_on: "2027-01-24",
      teaching_ends_on: "2027-05-30",
      default_capacity: 12,
      default_duration_minutes: 45,
      meet_min_presence_percent: 60,
      description_ar: "سورة مريم كاملة",
      sort_order: 2,
      breaks: [{ id: "b1", starts_on: "2027-03-01", ends_on: "2027-03-07", label: "عيد" }],
    } as unknown as Course;
    expect(cloneInYearBody(source, "سورة الحج", "Al-Hajj")).toMatchObject({
      name_ar: "سورة الحج",
      name_en: "Al-Hajj",
      academic_year: "1448",
      academic_year_id: "y1",
      registration_opens_at: "2027-01-10T04:00:00Z",
      teaching_starts_on: "2027-01-24",
      teaching_ends_on: "2027-05-30",
      breaks: [{ starts_on: "2027-03-01", ends_on: "2027-03-07", label: "عيد" }],
      default_capacity: 12,
      default_duration_minutes: 45,
      meet_min_presence_percent: 60,
      description_ar: "سورة مريم كاملة",
      sort_order: 2,
      copy_series: false,
    });
  });
});

describe("AF-046 refusal codes of the contract", () => {
  const codes = [
    "already_in_other_course",
    "year_exists",
    "year_required",
    "two_seats_in_year",
    "series_not_approved",
    "app_settings_required",
    "invalid_setting",
  ];

  it("has a course text for each code in Arabic, English and French, with no placeholder", () => {
    for (const code of codes) {
      expect(courseErrorKey(refusal(code)), code).toBe(`courses.errors.${code}`);
      for (const [lang, dict] of Object.entries({ ar, en, fr })) {
        const text = lookup(dict, `courses.errors.${code}`);
        expect(typeof text === "string" && text.length > 0, `${lang}: ${code}`).toBe(true);
        expect(String(text), `${lang}: ${code}`).not.toContain("{{");
      }
    }
  });

  it("has shared texts (no placeholder) for the staff refusals shown by the generic error path", () => {
    for (const code of ["already_in_other_course", "series_not_approved", "two_seats_in_year"])
      for (const [lang, dict] of Object.entries({ ar, en, fr })) {
        const text = lookup(dict, `errors.${code}`);
        expect(typeof text === "string" && !String(text).includes("{{"), `${lang}: errors.${code}`).toBe(true);
      }
  });

  it("adds the number of students to two_seats_in_year", () => {
    expect(courseErrorText(t, refusal("two_seats_in_year", { count: 3 }), "x")).toBe(
      'courses.errors.two_seats_in_year courses.years.twoSeatsCount {"n":3}',
    );
    expect(courseErrorText(t, refusal("year_exists", { id: "y1" }), "x")).toBe("courses.errors.year_exists");
    expect(courseErrorText(t, refusal("something_else"), "fallback")).toBe("fallback");
  });

  it("points staff to her series when a direct add is refused already_in_other_course", () => {
    expect(seriesOfRefusal(refusal("already_in_other_course", { room_id: "r9", course_id: "c2" }))).toBe("r9");
    expect(seriesOfRefusal(refusal("already_in_series", { series_id: "r1" }))).toBe("r1");
    expect(seriesOfRefusal(refusal("already_in_other_course"))).toBeNull();
  });

  it("explains a seat in another مقرر of the year to the student, naming it", () => {
    expect(SEAT_ERROR_CODES).toContain("already_in_other_course");
    const err = refusal("already_in_other_course", {
      room_id: "r9",
      room_name: "سلسلة آمنة",
      course_id: "c2",
      course_name: "سورة الحج",
    });
    expect(seatErrorKey(err)).toBe("courses.choose.errors.already_in_other_course");
    expect(seatErrorText(t, err, "x")).toBe(
      'courses.choose.errors.already_in_other_course {"series":"سلسلة آمنة","course":"سورة الحج"}',
    );
    expect(seatErrorText(t, refusal("series_full"), "x")).toBe("courses.choose.errors.series_full");
    expect(String(lookup(ar, "courses.choose.errors.already_in_other_course"))).toContain("{{course}}");
  });
});

describe("AF-046 strings", () => {
  it("speaks to the student in the feminine and uses the owner's words", () => {
    expect(lookup(ar, "courses.choose.yourCourse")).toBe("مقرركِ");
    expect(lookup(ar, "courses.choose.moveCourse")).toBe("الانتقال إلى هذا المقرر");
    expect(lookup(ar, "courses.choose.inOtherCourse")).toBe("أنتِ مسجّلة في مقرر «{{course}}»");
    expect(lookup(ar, "courses.choose.back")).toBe("المقررات");
    expect(lookup(ar, "courses.choose.home.pickTitle")).toBe("اختاري مقرركِ وحلقاتكِ");
    expect(lookup(ar, "courses.cloneInYear.action")).toBe("نسخ داخل العام");
    expect(lookup(ar, "courses.years.copy")).toBe("نسخ العام إلى عام جديد");
    expect(lookup(ar, "courses.years.archive")).toBe("أرشفة المقررات المنتهية");
    expect(lookup(ar, "courses.settings.title")).toBe("إعدادات المقررات");
    expect(lookup(ar, "courses.years.new")).toBe("عام جديد");
    expect(String(lookup(ar, "enrollment.move.courseChanged"))).toContain("ستبدأ نسبة حضورها من جديد في الحلقات الجديدة");
  });

  it("no longer says «المقرر الحالي» on the student's page", () => {
    expect(String(lookup(ar, "courses.choose.description"))).not.toContain("المقرر الحالي");
    expect(String(lookup(ar, "courses.choose.noCourse"))).not.toContain("حالي");
    expect(String(lookup(ar, "courses.choose.oneSeries"))).toContain("العام الدراسي");
  });
});

vi.mock("../lib/api", () => ({ api: {}, userFacingApiError: () => "generic error" }));
