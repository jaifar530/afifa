// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 phase W1: the one-مقرر mode (D18), the derived names (D4, D6), the
// titles «مقرر سورة الملك» (D5), the year-name suggestion and the number boxes.

import { describe, expect, it } from "vitest";
import {
  COURSE_DEFAULTS,
  COURSE_VALUE_RANGES,
  courseErrorKey,
  courseTitle,
  courseTitleWithYear,
  derivedCourseNameAr,
  derivedCourseNameEn,
  hasDerivedName,
  isOneCourseMode,
  parseWhole,
  suggestNextYearName,
  surahAyahs,
  surahCourseTitle,
  surahPlainName,
} from "./courses";

const t = (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key);

describe("isOneCourseMode (D18)", () => {
  const c = (year: string, over: Record<string, unknown> = {}) => ({ academic_year: year, academic_year_id: `y-${year}`, state: "draft" as const, archived_at: null, ...over });

  it("the setting one and one مقرر per year: one", () => {
    expect(isOneCourseMode(false, [])).toBe(true);
    expect(isOneCourseMode(false, [c("1447"), c("1448")])).toBe(true);
  });

  it("the setting several, or unknown: the AF-046 layout", () => {
    expect(isOneCourseMode(true, [c("1448")])).toBe(false);
    expect(isOneCourseMode(undefined, [c("1448")])).toBe(false);
    expect(isOneCourseMode(null, [])).toBe(false);
  });

  it("the data wins: a year with two non-archived مقررات gives the AF-046 layout", () => {
    expect(isOneCourseMode(false, [c("1448"), c("1448", { state: "running" })])).toBe(false);
  });

  it("archived مقررات never count (by state or by date)", () => {
    expect(isOneCourseMode(false, [c("1448"), c("1448", { state: "archived" })])).toBe(true);
    expect(isOneCourseMode(false, [c("1448"), c("1448", { archived_at: "2027-01-01T00:00:00Z" })])).toBe(true);
  });

  it("without a year id the year's key joins them (١٤٤٨ and 1448هـ are one year)", () => {
    const a = { academic_year: "١٤٤٨", state: "draft" as const };
    const b = { academic_year: "1448هـ", state: "running" as const };
    expect(isOneCourseMode(false, [a, b])).toBe(false);
  });
});

describe("derived names (D4, D6)", () => {
  it("strips the تشكيل as the server does, for all 114", () => {
    for (let n = 1; n <= 114; n++) {
      const name = derivedCourseNameAr(n);
      expect(name.startsWith("سورة "), `${n}`).toBe(true);
      expect(/[ً-ٰٟـ]/.test(name), `${n}: ${name}`).toBe(false);
      expect(derivedCourseNameEn(n).startsWith("Surah "), `${n}`).toBe(true);
      expect(surahAyahs(n)).toBeGreaterThan(0);
    }
  });

  it("the server's examples", () => {
    expect(derivedCourseNameAr(67)).toBe("سورة الملك");
    expect(derivedCourseNameEn(67)).toBe("Surah Al-Mulk");
    expect(derivedCourseNameAr(19)).toBe("سورة مريم");
    expect(derivedCourseNameAr(36)).toBe("سورة يس");
    expect(derivedCourseNameAr(42)).toBe("سورة الشورى");
    expect(derivedCourseNameAr(18)).toBe("سورة الكهف");
    expect(derivedCourseNameEn(18)).toBe("Surah Al-Kahf");
    expect(surahPlainName(3, "ar")).toBe("آل عمران");
    expect(surahPlainName(67, "en")).toBe("Al-Mulk");
    expect(surahAyahs(67)).toBe(30);
    expect(surahAyahs(2)).toBe(286);
    expect(surahAyahs(0)).toBeNull();
    expect(surahAyahs(null)).toBeNull();
  });

  it("hasDerivedName: only the derived name of its own سورة", () => {
    expect(hasDerivedName({ name_ar: "سورة الملك", surah: 67 })).toBe(true);
    expect(hasDerivedName({ name_ar: "سورة الملك", surah: 66 })).toBe(false);
    expect(hasDerivedName({ name_ar: "سورة الملك", surah: null })).toBe(false);
    expect(hasDerivedName({ name_ar: "سورة الملك" })).toBe(false);
    expect(hasDerivedName({ name_ar: "مقرر البقرة المتقدم", surah: 2 })).toBe(false);
  });
});

describe("courseTitle and courseTitleWithYear (D5)", () => {
  const mulk = { name_ar: "سورة الملك", name_en: "Surah Al-Mulk", surah: 67, academic_year: "1448" };

  it("a مقرر with its derived name: «مقرر سورة الملك»", () => {
    expect(courseTitle(t, mulk)).toBe("courses.courseTitle سورة الملك");
    expect(courseTitle(t, mulk, "en")).toBe("courses.courseTitle Surah Al-Mulk");
    // No English name stored: the derived English one.
    expect(courseTitle(t, { ...mulk, name_en: null }, "en")).toBe("courses.courseTitle Surah Al-Mulk");
    expect(courseTitleWithYear(t, mulk)).toBe("courses.courseTitleWithYear سورة الملك | 1448");
  });

  it("no سورة: the stored name as is, as before AF-049", () => {
    const old = { name_ar: "مقرر الربيع", name_en: null, surah: null, academic_year: "1448" };
    expect(courseTitle(t, old)).toBe("مقرر الربيع");
    expect(courseTitleWithYear(t, old)).toBe("مقرر الربيع · 1448");
    expect(courseTitleWithYear(t, { ...old, surah: undefined })).toBe("مقرر الربيع · 1448");
  });

  it("a custom name with a سورة is not wrapped again (no «مقرر مقرر …»)", () => {
    const custom = { name_ar: "مقرر البقرة المتقدم", name_en: null, surah: 2, academic_year: "1448" };
    expect(courseTitle(t, custom)).toBe("مقرر البقرة المتقدم");
    expect(courseTitleWithYear(t, custom)).toBe("مقرر البقرة المتقدم · 1448");
    // A custom English name beside the derived Arabic one stays as typed in English.
    expect(courseTitle(t, { ...mulk, name_en: "Mulk, spring term" }, "en")).toBe("Mulk, spring term");
  });

  it("the wizard's preview of a سورة", () => {
    expect(surahCourseTitle(t, 67)).toBe("courses.courseTitle سورة الملك");
    expect(surahCourseTitle(t, 67, "en")).toBe("courses.courseTitle Surah Al-Mulk");
  });
});

describe("suggestNextYearName", () => {
  it("a number, in its own digits", () => {
    expect(suggestNextYearName("١٤٤٨")).toBe("١٤٤٩");
    expect(suggestNextYearName("1448")).toBe("1449");
    expect(suggestNextYearName(" 1449 ")).toBe("1450");
    expect(suggestNextYearName("١٤٤٩")).toBe("١٤٥٠");
    expect(suggestNextYearName("۱۴۴۸")).toBe("۱۴۴۹");
  });

  it("keeps a trailing «هـ»", () => {
    expect(suggestNextYearName("1448هـ")).toBe("1449هـ");
    expect(suggestNextYearName("١٤٤٨ هـ")).toBe("١٤٤٩ هـ");
  });

  it("a pair of numbers", () => {
    expect(suggestNextYearName("2026/2027")).toBe("2027/2028");
    expect(suggestNextYearName("٢٠٢٦-٢٠٢٧")).toBe("٢٠٢٧-٢٠٢٨");
    expect(suggestNextYearName("1447 - 1448")).toBe("1448 - 1449");
  });

  it("anything else: no suggestion", () => {
    for (const v of ["", "AY-1447", "العام الأول", "1448/", "2026/2027/2028", "1448a"]) expect(suggestNextYearName(v), v).toBeNull();
  });
});

describe("numbers and refusals", () => {
  it("parseWhole: whole numbers inside the server's range, Arabic-Indic digits too", () => {
    expect(parseWhole("15", COURSE_VALUE_RANGES.default_capacity)).toBe(15);
    expect(parseWhole("١٥", COURSE_VALUE_RANGES.default_capacity)).toBe(15);
    expect(parseWhole("0", COURSE_VALUE_RANGES.default_capacity)).toBeNull();
    expect(parseWhole("501", COURSE_VALUE_RANGES.default_capacity)).toBeNull();
    expect(parseWhole("4.5", COURSE_VALUE_RANGES.late_after_minutes)).toBeNull();
    expect(parseWhole("", COURSE_VALUE_RANGES.late_after_minutes)).toBeNull();
    expect(parseWhole("-3", COURSE_VALUE_RANGES.sort_order)).toBe(-3);
    expect(parseWhole("24", COURSE_VALUE_RANGES.attendance_notice_hour)).toBeNull();
  });

  it("the defaults are the server's create defaults", () => {
    expect(Object.values(COURSE_DEFAULTS)).toEqual([15, 60, 10, 60, 8, 7, 75, 50]);
  });

  it("the new refusals have their words", () => {
    for (const code of ["year_has_course", "surah_required", "invalid_surah"]) {
      const err = { isAxiosError: true, response: { status: 400, data: { error: code, code } } };
      expect(courseErrorKey(err)).toBe(`courses.errors.${code}`);
    }
  });
});
