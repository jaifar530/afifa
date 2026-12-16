// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 phase W2: the data helpers of the أميرة's and the مشرفة's screens
// (build notes 1.4-1.8): the clash and the limit in words (hers and staff's),
// the overview read defensively, the course chips' rule, and the texts in Arabic, English and French.

import { describe, expect, it } from "vitest";
import ar from "../i18n/locales/ar.json";
import en from "../i18n/locales/en.json";
import fr from "../i18n/locales/fr.json";
import { supervisionKeys } from "../lib/queryKeys";
import { distinctCourses, spansCourses } from "../lib/courseChips";
import { courseErrorKey, seriesErrorText } from "./courses";
import { overdueApproval, readOverview } from "./seriesOverview";

const t = (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${JSON.stringify(opts)}` : key);
const refusal = (code: string, extra: Record<string, unknown> = {}) => ({
  isAxiosError: true,
  response: { status: 409, data: { error: code, code, ...extra } },
});

function lookup(dict: unknown, path: string): unknown {
  return path.split(".").reduce<unknown>((n, k) => (n && typeof n === "object" ? (n as Record<string, unknown>)[k] : undefined), dict);
}

describe("AF-046 W2 refusals in words", () => {
  it("names the series and the مقرر holding her hour, for her and for staff", () => {
    const err = refusal("teacher_time_clash", { series_id: "r2", series_name: "حلقة الأحد", course_id: "c2", course_name: "سورة الحج" });
    expect(seriesErrorText(t, err, "fallback", true)).toBe(
      'courses.refusal.timeClashOwn {"series":"حلقة الأحد","course":"سورة الحج"}',
    );
    expect(seriesErrorText(t, err, "fallback", false)).toBe(
      'courses.refusal.timeClashHer {"series":"حلقة الأحد","course":"سورة الحج"}',
    );
    const noCourse = refusal("teacher_time_clash", { series_id: "r2", series_name: "حلقة الأحد" });
    expect(seriesErrorText(t, noCourse, "fallback", true)).toBe('courses.refusal.timeClashOwnNoCourse {"series":"حلقة الأحد"}');
    // No names in the answer: the plain text, never the fallback.
    expect(seriesErrorText(t, refusal("teacher_time_clash"), "fallback", true)).toBe("courses.errors.teacher_time_clash");
  });

  it("names the limit and her مقررات", () => {
    const err = refusal("teacher_course_limit", { limit: 2, courses: [{ id: "c1", name_ar: "سورة مريم" }, { id: "c2", name_ar: "سورة الحج" }] });
    expect(seriesErrorText(t, err, "fallback", true)).toBe(
      'courses.refusal.courseLimitOwn {"limit":2,"courses":"سورة مريم، سورة الحج"}',
    );
    expect(seriesErrorText(t, err, "fallback", false)).toContain("courses.refusal.courseLimitHer");
    expect(seriesErrorText(t, refusal("teacher_course_limit"), "fallback", true)).toBe("courses.errors.teacher_course_limit");
  });

  it("keeps the other refusals and the fallback", () => {
    expect(seriesErrorText(t, refusal("series_add_closed"), "fallback", true)).toBe("courses.errors.series_add_closed");
    expect(seriesErrorText(t, refusal("series_not_pending"), "fallback", false)).toBe("courses.errors.series_not_pending");
    expect(seriesErrorText(t, new Error("x"), "fallback", true)).toBe("fallback");
    for (const code of ["teacher_time_clash", "teacher_course_limit", "series_not_pending"]) {
      expect(courseErrorKey(refusal(code))).toBe(`courses.errors.${code}`);
    }
  });
});

describe("AF-046 W2 overview data", () => {
  it("reads a full answer and an empty one", () => {
    const full = readOverview({
      year: { id: "y1", name: "1448" },
      courses: [{ id: "c1", name_ar: "سورة مريم", state: "running" }],
      teachers: [{ id: "t1", name: "Amal", supervisor_name: null, courses_count: 1, series: [] }],
      gaps: { no_series: ["t1"], pending: 2, returned: 1 },
    });
    expect(full.year?.name).toBe("1448");
    expect(full.gaps).toEqual({ no_series: ["t1"], pending: 2, returned: 1 });
    const empty = readOverview(null);
    expect(empty).toEqual({ year: null, courses: [], teachers: [], gaps: { no_series: [], pending: 0, returned: 0 } });
    // A teacher without a series array still reads.
    expect(readOverview({ teachers: [{ id: "t2", name: "x" }] }).teachers[0]!.series).toEqual([]);
  });

  it("marks a pending series red once teaching runs", () => {
    expect(overdueApproval({ approval: "pending" }, { id: "c", name_ar: "x", state: "running" })).toBe(true);
    expect(overdueApproval({ approval: "pending" }, { id: "c", name_ar: "x", state: "registration" })).toBe(false);
    expect(overdueApproval({ approval: "returned" }, { id: "c", name_ar: "x", state: "running" })).toBe(false);
  });

  it("keys the overview under supervision (approvals refresh it)", () => {
    expect(supervisionKeys.seriesOverview(null)).toEqual(["supervision", "series-overview", null, null]);
    expect(supervisionKeys.seriesOverview("y1", "s1").slice(0, 1)).toEqual(supervisionKeys.all);
  });
});

describe("AF-046 W2 course chips rule", () => {
  it("shows the مقرر only when the rows span more than one", () => {
    expect(spansCourses([])).toBe(false);
    expect(spansCourses([{ course_id: "c1", course_name: "A" }, { course_id: "c1", course_name: "A" }])).toBe(false);
    expect(spansCourses([{ course_id: "c1", course_name: "A" }, { course_id: null }, {}])).toBe(false);
    expect(spansCourses([{ course_id: "c1", course_name: "A" }, { course_id: "c2", course_name: "B" }])).toBe(true);
    expect(distinctCourses([{ course_id: "c1" }, { course_id: "c1", course_name: "A" }, { course_id: "c2", course_name: "B" }])).toEqual([
      { id: "c1", name: "A" },
      { id: "c2", name: "B" },
    ]);
  });
});

describe("AF-046 W2 texts", () => {
  const keys = [
    "courses.errors.teacher_time_clash",
    "courses.errors.teacher_course_limit",
    "courses.errors.series_not_pending",
    "courses.refusal.timeClashOwn",
    "courses.refusal.timeClashHer",
    "courses.refusal.timeClashOwnNoCourse",
    "courses.refusal.timeClashHerNoCourse",
    "courses.refusal.courseLimitOwn",
    "courses.refusal.courseLimitHer",
    "courses.approval.pending",
    "courses.approval.returned",
    "courses.approval.approved",
    "courses.approval.note",
    "courses.approval.approve",
    "courses.approval.return",
    "courses.mySeries.limitReached",
    "courses.overview.nav",
    "courses.overview.title",
    "attendance.open.courseChips",
    "changeRequests.allCourses",
  ];

  it("exists in Arabic, English and French", () => {
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) expect(typeof lookup(dict, key), `${lang}: ${key}`).toBe("string");
    }
  });

  it("uses the owner's words in Arabic", () => {
    expect(lookup(ar, "courses.mySeries.limitReached")).toBe("بلغتِ الحدّ المسموح من المقررات لهذا العام");
    expect(lookup(ar, "courses.approval.returned")).toBe("أُعيدت للتعديل");
    expect(lookup(ar, "courses.approval.approved")).toBe("معتمدة");
    // Build notes: «بانتظار موافقة المشرفة»; AF-031 names the role in full.
    expect(lookup(ar, "courses.approval.pending")).toBe("بانتظار موافقة مشرفة الأميرات");
    expect(lookup(ar, "courses.overview.nav")).toBe("حلقات الأميرات");
    expect(lookup(ar, "courses.refusal.timeClashOwn")).toContain("{{series}}");
    expect(lookup(ar, "courses.refusal.timeClashOwn")).toContain("{{course}}");
  });
});
