// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 WZ3: what the staff card «مقرر العام» says in each state.

import { describe, expect, it } from "vitest";
import type { Course, CourseTotals } from "../data/courses";
import { dayIn, daysBetween, ENDING_DAYS, setupNextHref, yearCourseView } from "./yearCourse";

const totals = (over: Partial<CourseTotals> = {}): CourseTotals => ({
  teachers_total: 12,
  teachers_confirmed: 3,
  series_confirmed: 4,
  series_draft: 1,
  seats_total: 60,
  enrolled_total: 0,
  ...over,
});

function course(id: string, over: Partial<Course> = {}): Course {
  return {
    id,
    name_ar: "سورة الملك",
    name_en: null,
    surah: 67,
    academic_year: "1448",
    academic_year_id: "y1448",
    timezone: "Asia/Muscat",
    registration_opens_at: "2027-01-10T04:00:00Z",
    registration_closes_at: "2027-01-20T19:59:00Z",
    teaching_starts_on: "2027-01-24",
    teaching_ends_on: "2027-05-30",
    default_capacity: 15,
    default_duration_minutes: 60,
    late_after_minutes: 10,
    attendance_reminder_after_minutes: 60,
    attendance_notice_hour: 8,
    teacher_attendance_edit_days: 7,
    attendance_certificate_percent: 75,
    published_at: "2027-01-01T00:00:00Z",
    archived_at: null,
    state: "running",
    last_day_to_add: "2027-01-09",
    breaks: [],
    totals: totals(),
    ...over,
  };
}

/** Next year's مقرر (سورة يس, 1449). */
const nextYear = (over: Partial<Course> = {}) =>
  course("c1449", {
    name_ar: "سورة يس",
    surah: 36,
    academic_year: "1449",
    academic_year_id: "y1449",
    registration_opens_at: "2027-08-10T04:00:00Z",
    registration_closes_at: "2027-08-20T19:59:00Z",
    teaching_starts_on: "2027-09-01",
    teaching_ends_on: "2027-12-30",
    last_day_to_add: "2027-08-09",
    ...over,
  });

// 08:00 in Muscat.
const at = (ymd: string) => new Date(`${ymd}T04:00:00Z`);

describe("yearCourseView, one مقرر a year", () => {
  it("no مقرر at all: none", () => {
    expect(yearCourseView([], true, at("2027-03-01"))).toEqual({ kind: "none" });
  });

  it("a draft: one draft row", () => {
    const c = course("c1", { state: "draft", published_at: null });
    expect(yearCourseView([c], true, at("2026-12-20"))).toEqual({ kind: "rows", rows: [{ kind: "draft", course: c }] });
  });

  it("preparing: the أميرات who confirmed a series out of the year's أميرات, from the totals", () => {
    const c = course("c1", { state: "preparing" });
    expect(yearCourseView([c], true, at("2027-01-02"))).toEqual({
      kind: "rows",
      rows: [{ kind: "preparing", course: c, done: 3, total: 12 }],
    });
    const bare = course("c1", { state: "preparing", totals: undefined });
    expect(yearCourseView([bare], true, at("2027-01-02"))).toEqual({
      kind: "rows",
      rows: [{ kind: "preparing", course: bare, done: null, total: null }],
    });
    // No أميرة counted for it yet: no «٠ من ٠».
    const none = course("c1", { state: "preparing", totals: totals({ teachers_total: 0, teachers_confirmed: 0 }) });
    expect(yearCourseView([none], true, at("2027-01-02"))).toEqual({
      kind: "rows",
      rows: [{ kind: "preparing", course: none, done: null, total: null }],
    });
  });

  it("registration open: the registered students (approved seats)", () => {
    const c = course("c1", { state: "registration", totals: totals({ enrolled_total: 41 }) });
    expect(yearCourseView([c], true, at("2027-01-15"))).toEqual({
      kind: "rows",
      rows: [{ kind: "registration", course: c, enrolled: 41 }],
    });
  });

  it("teaching, then ending from 30 days before the last teaching day (in the مقرر's zone)", () => {
    const c = course("c1");
    const kind = (now: Date) => {
      const v = yearCourseView([c], true, now);
      return v.kind === "rows" ? v.rows.map((r) => r.kind) : v.kind;
    };
    expect(ENDING_DAYS).toBe(30);
    expect(kind(at("2027-03-01"))).toEqual(["running"]);
    expect(kind(at("2027-04-29"))).toEqual(["running"]); // 31 days left
    expect(kind(at("2027-04-30"))).toEqual(["ending"]); // 30 days left
    expect(kind(at("2027-05-30"))).toEqual(["ending"]); // the last day
    // 22:30 in Muscat on 30 April is still 30 April there (18:30 UTC).
    expect(kind(new Date("2027-04-30T18:30:00Z"))).toEqual(["ending"]);
    // 20:30 UTC on 29 April is 00:30 on 30 April in Muscat.
    expect(kind(new Date("2027-04-29T20:30:00Z"))).toEqual(["ending"]);
    expect(kind(new Date("2027-04-29T19:30:00Z"))).toEqual(["running"]);
  });

  it("finished, or archived: the call for next year on the newest مقرر", () => {
    const fin = course("c1", { state: "finished" });
    expect(yearCourseView([fin], true, at("2027-06-10"))).toEqual({
      kind: "rows",
      rows: [{ kind: "finished", course: fin }],
    });
    const arch = course("c1", { state: "archived", archived_at: "2027-06-20T00:00:00Z" });
    const older = course("c0", {
      state: "archived",
      archived_at: "2026-06-20T00:00:00Z",
      academic_year: "1447",
      academic_year_id: "y1447",
      teaching_starts_on: "2026-01-24",
      teaching_ends_on: "2026-05-30",
    });
    expect(yearCourseView([older, arch], true, at("2027-07-01"))).toEqual({
      kind: "rows",
      rows: [{ kind: "finished", course: arch }],
    });
  });

  it("this year ending with next year's مقرر already made: no call, both rows, oldest first", () => {
    const now = at("2027-05-10");
    for (const next of [
      nextYear({ state: "draft", published_at: null }),
      nextYear({ state: "preparing" }),
    ]) {
      const v = yearCourseView([next, course("c1")], true, now);
      expect(v.kind === "rows" && v.rows.map((r) => [r.kind, r.course.id])).toEqual([
        ["running", "c1"],
        [next.state, "c1449"],
      ]);
    }
  });

  it("last year finished and next year's draft: only the draft (the finished one is not the newest)", () => {
    const v = yearCourseView([course("c1", { state: "finished" }), nextYear({ state: "draft", published_at: null })], true, at("2027-06-10"));
    expect(v.kind === "rows" && v.rows.map((r) => r.kind)).toEqual(["draft"]);
  });
});

describe("yearCourseView, several", () => {
  it("names the open year's مقررات count (archived ones left out)", () => {
    const a = course("a", { state: "registration" });
    const b = course("b", { state: "preparing", name_ar: "سورة الحج", surah: 22 });
    const old = course("old", { state: "archived", archived_at: "2027-01-01T00:00:00Z" });
    expect(yearCourseView([a, b, old, nextYear({ state: "draft", published_at: null })], false, at("2027-01-15"))).toEqual({
      kind: "several",
      year: "1448",
      count: 2,
    });
  });

  it("with nothing open: the newest مقرر's year; all archived still counts them", () => {
    const a = course("a", { state: "archived", archived_at: "2027-06-01T00:00:00Z" });
    const b = course("b", { state: "archived", archived_at: "2027-06-01T00:00:00Z" });
    expect(yearCourseView([a, b], false, at("2027-07-01"))).toEqual({ kind: "several", year: "1448", count: 2 });
    expect(yearCourseView([], false, at("2027-07-01"))).toEqual({ kind: "none" });
  });
});

describe("helpers", () => {
  it("dayIn reads the day in the zone; an unknown zone falls back to Muscat", () => {
    expect(dayIn(new Date("2027-04-29T20:30:00Z"), "Asia/Muscat")).toBe("2027-04-30");
    expect(dayIn(new Date("2027-04-29T20:30:00Z"), "Not/AZone")).toBe("2027-04-30");
    expect(dayIn(new Date("2027-04-29T20:30:00Z"), "UTC")).toBe("2027-04-29");
  });

  it("daysBetween counts whole days", () => {
    expect(daysBetween("2027-04-30", "2027-05-30")).toBe(30);
    expect(daysBetween("2027-05-30", "2027-05-30")).toBe(0);
    expect(daysBetween("2027-03-31", "2027-03-01")).toBe(-30);
  });

  it("setupNextHref opens the wizard with this مقرر as last year's", () => {
    expect(setupNextHref("c1")).toBe("/admin/courses/setup?from=c1");
  });
});
