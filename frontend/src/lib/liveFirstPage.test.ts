// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 T2: the live مصحف's first page (plan 7, "the live page's first-page
// helper"): a fresh حلقة with and without a سورة, a page from the server wins,
// no jump on reconnect or after a page was sent.

import { describe, expect, it } from "vitest";
import { liveFirstPage, pageShowsSurah, teacherSeed } from "./liveFirstPage";
import { courseSurahOf, defaultSurahFor, pickCourseSurah } from "./courseSurah";
import { getPageForAyah, getPageForSurahStart } from "./quranService";

const MULK_HAFS = getPageForSurahStart(67, "hafs");

describe("liveFirstPage", () => {
  it("opens a fresh حلقة of سورة الملك on the first page of الملك (حفص: page 562)", () => {
    expect(MULK_HAFS).toBe(562);
    expect(liveFirstPage({ serverPage: null, courseSurah: 67, riwaya: "hafs" })).toBe(562);
  });

  it("uses the حلقة's رواية for the first page of the سورة", () => {
    expect(liveFirstPage({ courseSurah: 67, riwaya: "warsh" })).toBe(getPageForSurahStart(67, "warsh"));
  });

  it("opens a fresh free حلقة (no سورة) on page 1, as before AF-049", () => {
    expect(liveFirstPage({ serverPage: null, courseSurah: null, riwaya: "hafs" })).toBe(1);
    expect(liveFirstPage({ riwaya: "hafs" })).toBe(1);
  });

  it("a page from the server wins over the مقرر's سورة", () => {
    expect(liveFirstPage({ serverPage: 12, courseSurah: 67, riwaya: "hafs" })).toBe(12);
    expect(liveFirstPage({ serverPage: 1, courseSurah: 67, riwaya: "hafs" })).toBe(1);
  });

  it("does not jump on a reconnect: a page this tab already chose stays", () => {
    // The room state after a reconnect still holds the page she sent.
    expect(liveFirstPage({ serverPage: 300, localPage: 300, localPageChosen: true, courseSurah: 67, riwaya: "hafs" })).toBe(300);
    // No page reached the server yet, but she had turned to page 40: it stays.
    expect(liveFirstPage({ serverPage: null, localPage: 40, localPageChosen: true, courseSurah: 67, riwaya: "hafs" })).toBe(40);
    // Same with page 1: a chosen page 1 is not replaced by the سورة.
    expect(liveFirstPage({ serverPage: null, localPage: 1, localPageChosen: true, courseSurah: 67, riwaya: "hafs" })).toBe(1);
  });

  it("ignores the untouched local default (page 1 before anything was chosen)", () => {
    expect(liveFirstPage({ serverPage: null, localPage: 1, localPageChosen: false, courseSurah: 67, riwaya: "hafs" })).toBe(562);
  });

  it("a student follows the current آية before the مقرر's سورة", () => {
    const ayahPage = getPageForAyah(2, 255, "hafs");
    expect(liveFirstPage({ serverAyah: { surah: 2, ayah: 255 }, courseSurah: 67, riwaya: "hafs" })).toBe(ayahPage);
    // As before AF-049 in a free حلقة.
    expect(liveFirstPage({ serverAyah: { surah: 2, ayah: 255 }, riwaya: "hafs" })).toBe(ayahPage);
  });

  it("treats a broken سورة or page as absent", () => {
    expect(liveFirstPage({ courseSurah: 0, riwaya: "hafs" })).toBe(1);
    expect(liveFirstPage({ courseSurah: 115, riwaya: "hafs" })).toBe(1);
    expect(liveFirstPage({ courseSurah: 6.5, riwaya: "hafs" })).toBe(1);
    expect(liveFirstPage({ serverPage: 0, courseSurah: 67, riwaya: "hafs" })).toBe(562);
    expect(liveFirstPage({ serverPage: 9999, courseSurah: null, riwaya: "hafs" })).toBe(1);
  });
});

describe("courseSurah helpers", () => {
  it("reads a valid سورة and drops anything else", () => {
    expect(courseSurahOf(67)).toBe(67);
    expect(courseSurahOf(1)).toBe(1);
    expect(courseSurahOf(114)).toBe(114);
    expect(courseSurahOf(null)).toBeNull();
    expect(courseSurahOf(undefined)).toBeNull();
    expect(courseSurahOf(0)).toBeNull();
    expect(courseSurahOf(115)).toBeNull();
    expect(courseSurahOf(2.5)).toBeNull();
  });

  it("picks the حلقة's سورة first, then the room's; a missing key is no سورة", () => {
    expect(pickCourseSurah({ course_surah: 67 }, { course_surah: 18 })).toBe(67);
    expect(pickCourseSurah({ course_surah: null }, { course_surah: 18 })).toBe(18);
    expect(pickCourseSurah({}, null, undefined)).toBeNull();
    expect(pickCourseSurah()).toBeNull();
  });

  it("a new recitation starts on the مقرر's سورة, else سورة 1", () => {
    expect(defaultSurahFor(67)).toBe(67);
    expect(defaultSurahFor(null)).toBe(1);
    expect(defaultSurahFor(undefined)).toBe(1);
  });
});

describe("teacherSeed (the أميرة's one-shot seed)", () => {
  it("a fresh حلقة of سورة الملك: her untouched page 1 moves to الملك and is sent", () => {
    expect(teacherSeed({ serverPage: null, teacherPage: 1, pageChosen: false, courseSurah: 67, riwaya: "hafs" })).toEqual({
      action: "send",
      page: MULK_HAFS,
    });
  });

  it("a fresh free حلقة: nothing changes, page 1 is sent as before", () => {
    expect(teacherSeed({ serverPage: null, teacherPage: 1, pageChosen: false, courseSurah: null, riwaya: "hafs" })).toEqual({
      action: "keep",
    });
  });

  it("a page sent earlier in the حلقة wins (her reload, a second device)", () => {
    expect(teacherSeed({ serverPage: 300, teacherPage: 1, pageChosen: false, courseSurah: 67, riwaya: "hafs" })).toEqual({
      action: "adoptServer",
      page: 300,
    });
    expect(teacherSeed({ serverPage: 300, teacherPage: 1, pageChosen: false, courseSurah: null, riwaya: "hafs" })).toEqual({
      action: "adoptServer",
      page: 300,
    });
  });

  it("a page she turned to before the room state came stays", () => {
    expect(teacherSeed({ serverPage: null, teacherPage: 40, pageChosen: true, courseSurah: 67, riwaya: "hafs" })).toEqual({
      action: "keep",
    });
    expect(teacherSeed({ serverPage: null, teacherPage: 1, pageChosen: true, courseSurah: 67, riwaya: "hafs" })).toEqual({
      action: "keep",
    });
  });
});

describe("pageShowsSurah (T4: is the page on screen in the مقرر's سورة?)", () => {
  it("is true on the سورة's pages and false elsewhere", () => {
    expect(pageShowsSurah(MULK_HAFS, 67, "hafs")).toBe(true);
    expect(pageShowsSurah(MULK_HAFS + 1, 67, "hafs")).toBe(true);
    expect(pageShowsSurah(1, 67, "hafs")).toBe(false);
    expect(pageShowsSurah(MULK_HAFS - 1, 67, "hafs")).toBe(false);
  });

  it("counts a page shared by two سور for both", () => {
    // سورة الإخلاص, الفلق and الناس share the last page.
    const last = getPageForSurahStart(114, "hafs");
    expect(pageShowsSurah(last, 113, "hafs")).toBe(true);
    expect(pageShowsSurah(last, 114, "hafs")).toBe(true);
  });
});
