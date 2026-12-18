// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 phase W1: the wizard's rules apart from its screens: the 52-week
// move, «مقرر العام الماضي», the fill of steps 3 and 4, the date checks (the
// server's order and period), the request bodies and the stored draft.

import { beforeEach, describe, expect, it } from "vitest";
import type { AcademicYear, Course } from "../../../data/courses";
import {
  SETUP_STORAGE_KEY,
  calendarProblem,
  clearDraft,
  emptyDraft,
  fillFrom,
  lastDayToAdd,
  lastYearCourse,
  loadDraft,
  nextSurahAfter,
  overlappingCourse,
  readDraft,
  saveDraft,
  setupBody,
  shiftDate,
  shiftLocalInput,
  stepOfCode,
  suggestSurah,
} from "./setupState";

function course(over: Partial<Course> = {}): Course {
  return {
    id: "c47",
    name_ar: "سورة مريم",
    name_en: "Surah Maryam",
    surah: 19,
    academic_year: "1447",
    academic_year_id: "y1",
    timezone: "Asia/Muscat",
    registration_opens_at: "2026-01-20T04:00:00Z",
    registration_closes_at: "2026-01-30T19:59:00Z",
    teaching_starts_on: "2026-02-01",
    teaching_ends_on: "2026-04-30",
    default_capacity: 20,
    default_duration_minutes: 45,
    late_after_minutes: 12,
    attendance_reminder_after_minutes: 45,
    attendance_notice_hour: 9,
    teacher_attendance_edit_days: 5,
    attendance_certificate_percent: 80,
    meet_min_presence_percent: 60,
    sort_order: 2,
    published_at: "2026-01-01T00:00:00Z",
    archived_at: null,
    state: "finished",
    last_day_to_add: "2026-01-19",
    breaks: [{ starts_on: "2026-03-10", ends_on: "2026-03-16", label: "إجازة" }],
    ...over,
  };
}

const years: AcademicYear[] = [
  { id: "y3", name: "1449", courses_count: 0, series_count: 0, enrolled_count: 0, created_at: "" },
  { id: "y2", name: "1448", courses_count: 1, series_count: 0, enrolled_count: 0, created_at: "" },
  { id: "y1", name: "1447", courses_count: 1, series_count: 0, enrolled_count: 0, created_at: "" },
];

describe("the 52-week move", () => {
  it("moves calendar days and keeps the wall-clock time", () => {
    expect(shiftDate("2026-01-20", 364)).toBe("2027-01-19");
    expect(shiftDate("2026-02-01", 364)).toBe("2027-01-31");
    expect(shiftDate("2028-03-01", -1)).toBe("2028-02-29");
    expect(shiftLocalInput("2026-01-20T08:00", 364)).toBe("2027-01-19T08:00");
    // Same weekday a year later.
    expect(new Date("2027-01-19T12:00:00Z").getUTCDay()).toBe(new Date("2026-01-20T12:00:00Z").getUTCDay());
  });
});

describe("«مقرر العام الماضي»", () => {
  const c48 = course({ id: "c48", name_ar: "سورة الملك", surah: 67, academic_year: "1448", academic_year_id: "y2", teaching_starts_on: "2027-01-31" });
  const c47 = course();

  it("the latest مقرر of an older year (archived ones count)", () => {
    expect(lastYearCourse([c47, c48], years, { id: "y3", name: "1449" }, null)?.id).toBe("c48");
    expect(lastYearCourse([c47, { ...c48, state: "archived", archived_at: "2027-06-01T00:00:00Z" }], years, { id: "y3", name: "1449" }, null)?.id).toBe("c48");
    expect(lastYearCourse([c47, c48], years, { id: "y2", name: "1448" }, null)?.id).toBe("c47");
    expect(lastYearCourse([c47, c48], years, { id: "y1", name: "1447" }, null)).toBeNull();
  });

  it("a new year (no id) is newer than every year", () => {
    expect(lastYearCourse([c47, c48], years, { id: null, name: "1450" }, null)?.id).toBe("c48");
  });

  it("«نسخ إلى سنة جديدة» prefers its مقرر when it is of an older year", () => {
    expect(lastYearCourse([c47, c48], years, { id: "y3", name: "1449" }, "c47")?.id).toBe("c47");
    expect(lastYearCourse([c47, c48], years, { id: "y2", name: "1448" }, "c48")?.id).toBe("c47");
  });

  it("no year chosen: none", () => {
    expect(lastYearCourse([c47], years, null, null)).toBeNull();
  });
});

describe("fillFrom", () => {
  it("from last year: dates and breaks moved 52 weeks, its zone and values, series copied", () => {
    const d = fillFrom(emptyDraft(), "last", course());
    expect(d).toMatchObject({
      filledFrom: "last:c47",
      timezone: "Asia/Muscat",
      regOpens: "2027-01-19T08:00",
      regCloses: "2027-01-29T23:59",
      teachFrom: "2027-01-31",
      teachTo: "2027-04-29",
      breaks: [{ starts_on: "2027-03-09", ends_on: "2027-03-15", label: "إجازة" }],
      values: {
        default_capacity: "20",
        default_duration_minutes: "45",
        late_after_minutes: "12",
        attendance_reminder_after_minutes: "45",
        attendance_notice_hour: "9",
        teacher_attendance_edit_days: "5",
        attendance_certificate_percent: "80",
        meet_min_presence_percent: "60",
      },
      sortOrder: "2",
      copySeries: true,
    });
  });

  it("from a مقرر of the same year: the same dates, no series", () => {
    const d = fillFrom(emptyDraft(), "same", course());
    expect(d).toMatchObject({ filledFrom: "same:c47", regOpens: "2026-01-20T08:00", teachFrom: "2026-02-01", copySeries: false });
  });

  it("fresh: empty dates and the server's defaults", () => {
    const d = fillFrom(fillFrom(emptyDraft(), "last", course()), "fresh", null);
    expect(d).toMatchObject({ filledFrom: "fresh", regOpens: "", teachFrom: "", breaks: [], copySeries: false, sortOrder: "0" });
    expect(Object.values(d.values)).toEqual(["15", "60", "10", "60", "8", "7", "75", "50"]);
  });
});

describe("step 3 checks", () => {
  const dated = { ...emptyDraft(), regOpens: "2027-08-01T08:00", regCloses: "2027-08-15T23:59", teachFrom: "2027-09-01", teachTo: "2027-12-31" };

  it("the server's order of the dates", () => {
    expect(calendarProblem(emptyDraft())).toBe("missing");
    expect(calendarProblem(dated)).toBeNull();
    expect(calendarProblem({ ...dated, regCloses: "2027-07-01T08:00" })).toBe("registration_order");
    expect(calendarProblem({ ...dated, teachTo: "2027-08-31" })).toBe("teaching_order");
    expect(calendarProblem({ ...dated, regOpens: "2028-01-01T00:00", regCloses: "2028-01-02T00:00" })).toBe("registration_after_teaching");
    expect(calendarProblem({ ...dated, breaks: [{ starts_on: "2027-10-10", ends_on: "2027-10-01", label: "" }] })).toBe("break_order");
  });

  it("the last day for the أميرات is the day before registration opens", () => {
    expect(lastDayToAdd(dated)).toBe("2027-07-31");
    expect(lastDayToAdd(emptyDraft())).toBeNull();
  });

  it("meeting periods (the server's `period`): registration must open after last year's ends", () => {
    const last = course({ state: "running", teaching_ends_on: "2027-08-10" });
    expect(overlappingCourse(dated, [last])?.id).toBe("c47");
    // From midnight after the last teaching day (Muscat) it no longer meets.
    expect(overlappingCourse({ ...dated, regOpens: "2027-08-11T00:00" }, [last])).toBeNull();
    expect(overlappingCourse({ ...dated, regOpens: "2027-08-10T23:59" }, [last])?.id).toBe("c47");
    // Archived مقررات never count.
    expect(overlappingCourse(dated, [{ ...last, state: "archived", archived_at: "2027-08-20T00:00:00Z" }])).toBeNull();
  });
});

describe("request bodies", () => {
  const d = {
    ...fillFrom(emptyDraft(), "last", course()),
    surah: 67,
    customName: "مقرر مخصص",
    descriptionAr: "  ",
    descriptionEn: "Line",
  };

  it("one, a new year by name, a fresh مقرر: the سورة, no name, no order, no series flag", () => {
    const body = setupBody({ ...d, start: "fresh" }, { one: true, year: { id: null, name: "1449" }, clone: false });
    expect(body).toMatchObject({ surah: 67, academic_year: "1449", timezone: "Asia/Muscat", registration_opens_at: "2027-01-19T04:00:00.000Z", description_ar: null, description_en: null });
    expect(body).not.toHaveProperty("name_ar");
    expect(body).not.toHaveProperty("academic_year_id");
    expect(body).not.toHaveProperty("sort_order");
    expect(body).not.toHaveProperty("copy_series");
  });

  it("one, from last year: the clone carries copy_series and every value", () => {
    const body = setupBody({ ...d, start: "last" }, { one: true, year: { id: "y3", name: "1449" }, clone: true });
    expect(body).toMatchObject({ academic_year_id: "y3", copy_series: true, late_after_minutes: 12, meet_min_presence_percent: 60, default_capacity: 20 });
    expect(setupBody({ ...d, start: "last", copySeries: false }, { one: true, year: { id: "y3", name: "1449" }, clone: true })).toMatchObject({ copy_series: false });
  });

  it("several: the custom name, the English line and the order; a same-year copy never copies series", () => {
    const body = setupBody({ ...d, start: "same" }, { one: false, year: { id: "y1", name: "1447" }, clone: true });
    expect(body).toMatchObject({ name_ar: "مقرر مخصص", name_en: null, description_en: "Line", sort_order: 2, copy_series: false });
  });
});

describe("the stored draft", () => {
  beforeEach(() => window.sessionStorage.clear());

  it("saves, loads and clears under one key", () => {
    const d = { ...emptyDraft("c47"), step: 3 as const, surah: 67, regOpens: "2027-01-19T08:00" };
    saveDraft(d);
    expect(window.sessionStorage.getItem(SETUP_STORAGE_KEY)).toContain("2027-01-19T08:00");
    expect(loadDraft()).toEqual(d);
    clearDraft();
    expect(loadDraft()).toBeNull();
  });

  it("drops a broken or foreign shape", () => {
    expect(readDraft("not json")).toBeNull();
    expect(readDraft(JSON.stringify({ v: 2 }))).toBeNull();
    expect(readDraft(JSON.stringify({ ...emptyDraft(), step: 9 }))).toBeNull();
    expect(readDraft(JSON.stringify({ ...emptyDraft(), start: "other" }))).toBeNull();
    // A bad سورة is cleared, the rest kept.
    expect(readDraft(JSON.stringify({ ...emptyDraft(), surah: 115, customName: "x" }))).toMatchObject({ surah: null, customName: "x" });
  });
});

describe("refusals by step", () => {
  it("maps each code to the step it belongs to", () => {
    expect(stepOfCode("year_has_course")).toBe(1);
    expect(stepOfCode("year_exists")).toBe(1);
    expect(stepOfCode("surah_required")).toBe(2);
    expect(stepOfCode("invalid_surah")).toBe(2);
    expect(stepOfCode("course_overlap")).toBe(3);
    expect(stepOfCode("registration_order")).toBe(3);
    expect(stepOfCode("invalid_value")).toBe(4);
    expect(stepOfCode(null)).toBe(5);
    expect(stepOfCode("something_else")).toBe(5);
  });
});

describe("the suggested سورة (AF-052 fix 2)", () => {
  it("the سورة after last year's in مصحف order; none after 114 or without one", () => {
    expect(nextSurahAfter(67)).toBe(68);
    expect(nextSurahAfter(1)).toBe(2);
    expect(nextSurahAfter(113)).toBe(114);
    expect(nextSurahAfter(114)).toBeNull();
    expect(nextSurahAfter(null)).toBeNull();
    expect(nextSurahAfter(undefined)).toBeNull();
    expect(nextSurahAfter(0)).toBeNull();
  });

  it("applied from last year's مقرر when she has none; never over hers; follows a change of start", () => {
    const src = course({ surah: 67 });
    const d = suggestSurah(emptyDraft(), "last", src);
    expect([d.surah, d.suggestedSurah]).toEqual([68, 68]);
    // Hers (picked, or restored without a suggestion) stays.
    const mine = suggestSurah({ ...emptyDraft(), surah: 36 }, "last", src);
    expect([mine.surah, mine.suggestedSurah]).toEqual([36, null]);
    // A fresh start drops an untouched suggestion; a picked one stays.
    const fresh = suggestSurah(d, "fresh", null);
    expect([fresh.surah, fresh.suggestedSurah]).toEqual([null, null]);
    expect(suggestSurah({ ...d, surah: 36, suggestedSurah: null }, "fresh", null).surah).toBe(36);
    // After 114: nothing.
    const last = suggestSurah(emptyDraft(), "last", course({ surah: 114 }));
    expect([last.surah, last.suggestedSurah]).toEqual([null, null]);
  });

  it("a stored draft keeps the suggestion; an older one without it reads null", () => {
    const d = { ...emptyDraft(), surah: 68, suggestedSurah: 68 };
    expect(readDraft(JSON.stringify(d))?.suggestedSurah).toBe(68);
    const old: Record<string, unknown> = { ...emptyDraft(), surah: 68 };
    delete old.suggestedSurah;
    expect(readDraft(JSON.stringify(old))?.suggestedSurah).toBeNull();
    expect(readDraft(JSON.stringify({ ...d, suggestedSurah: 200 }))?.suggestedSurah).toBeNull();
  });
});
