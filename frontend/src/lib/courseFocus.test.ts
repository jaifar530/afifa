// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from "vitest";
import {
  courseRowsOf,
  focusEnded,
  focusOf,
  focusReplacesChooseCard,
  focusStage,
  isOutsideCourse,
  mushafHrefForSurah,
  surahFocus,
} from "./courseFocus";
import { getPageForSurahStart } from "./quranService";
import { focusComplete, focusNoSurah, focusNotStarted, focusPartly } from "../test/courseFocusFixture";

describe("focusOf", () => {
  it("reads null for an older answer, null, or something that is not a focus", () => {
    expect(focusOf(undefined)).toBeNull();
    expect(focusOf(null)).toBeNull();
    expect(focusOf({})).toBeNull();
    expect(focusOf({ course_focus: null })).toBeNull();
    expect(focusOf({ course_focus: "x" as never })).toBeNull();
    const f = focusPartly();
    expect(focusOf({ course_focus: f })).toBe(f);
  });
});

describe("surahFocus and focusStage", () => {
  it("a مقرر with no سورة has no figures", () => {
    expect(surahFocus(focusNoSurah())).toBeNull();
    expect(focusStage(focusNoSurah())).toBe("noSurah");
    // A سورة the website does not know, or no total, counts as none.
    expect(focusStage(focusPartly({ surah: 0 }))).toBe("noSurah");
    expect(focusStage(focusPartly({ ayahs_total: null }))).toBe("noSurah");
  });

  it("not started, partly, complete come from the آيات covered against the total", () => {
    expect(focusStage(focusNotStarted())).toBe("notStarted");
    expect(focusStage(focusPartly())).toBe("partly");
    expect(focusStage(focusComplete())).toBe("complete");
    // Completed rows with no grade cover آيات too: no last grade, still partly done.
    expect(focusStage(focusPartly({ grades: { excellent: 0, good: 0, needs_work: 0, weak: 0 }, last_grade: null }))).toBe(
      "partly",
    );
  });

  it("reads the figures safely", () => {
    expect(surahFocus(focusPartly())).toEqual({
      surah: 67,
      total: 30,
      covered: 14,
      furthest: 14,
      recitations: 3,
      grades: { excellent: 1, good: 2, needs_work: 0, weak: 0 },
      lastGrade: "good",
      other: 1,
    });
    const odd = surahFocus(focusPartly({ ayahs_covered: 99, furthest_ayah: 99, grades: null, last_grade: "x" as never }));
    expect(odd?.covered).toBe(30);
    expect(odd?.furthest).toBe(30);
    expect(odd?.grades).toEqual({ excellent: 0, good: 0, needs_work: 0, weak: 0 });
    expect(odd?.lastGrade).toBeNull();
  });
});

describe("the state of her مقرر", () => {
  it("D16: a finished or archived مقرر is over", () => {
    expect(focusEnded(focusPartly({ state: "running" }))).toBe(false);
    expect(focusEnded(focusPartly({ state: "finished" }))).toBe(true);
    expect(focusEnded(focusPartly({ state: "archived" }))).toBe(true);
  });

  it("M8: the card replaces «اختاري حلقتك» only while her مقرر is offered", () => {
    expect(focusReplacesChooseCard(null)).toBe(false);
    expect(focusReplacesChooseCard(focusNotStarted({ state: "preparing" }))).toBe(true);
    expect(focusReplacesChooseCard(focusNotStarted({ state: "registration" }))).toBe(true);
    expect(focusReplacesChooseCard(focusPartly({ state: "running" }))).toBe(false);
    expect(focusReplacesChooseCard(focusPartly({ state: "finished" }))).toBe(false);
    expect(focusReplacesChooseCard(focusPartly({ state: "archived" }))).toBe(false);
  });
});

describe("mushafHrefForSurah", () => {
  it("opens the حفص page where the سورة begins", () => {
    expect(mushafHrefForSurah(67)).toBe(`/mushaf/${getPageForSurahStart(67, "hafs")}`);
    expect(mushafHrefForSurah(1)).toBe("/mushaf/1");
  });
});

describe("ST4: rows outside the مقرر", () => {
  const rec = (room_id: string | null, surah: number) => ({ room_id, surah });

  it("marks rows of another سورة in a series of her مقرر, and nothing else", () => {
    const rows = courseRowsOf(focusPartly(), [
      { id: "r2", course_id: "c1" },
      { id: "free", course_id: null },
      { id: "r9", course_id: "c-old" },
    ]);
    expect(rows && [...rows.roomIds].sort()).toEqual(["r1", "r2"]);
    expect(isOutsideCourse(rec("r1", 18), rows)).toBe(true);
    expect(isOutsideCourse(rec("r2", 18), rows)).toBe(true);
    expect(isOutsideCourse(rec("r1", 67), rows)).toBe(false);
    expect(isOutsideCourse(rec("free", 18), rows)).toBe(false);
    expect(isOutsideCourse(rec("r9", 18), rows)).toBe(false);
    expect(isOutsideCourse(rec(null, 18), rows)).toBe(false);
  });

  it("marks nothing with no focus or a مقرر with no سورة", () => {
    expect(courseRowsOf(null, [{ id: "r1", course_id: "c1" }])).toBeNull();
    expect(courseRowsOf(focusNoSurah(), [{ id: "r1", course_id: "c1" }])).toBeNull();
    expect(isOutsideCourse(rec("r1", 18), null)).toBe(false);
  });
});
