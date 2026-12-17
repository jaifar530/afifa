// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 phase W1 (contract 9.13): the سورة search ignores تشكيل on both
// sides, so a name typed without marks finds its سورة; the other searches
// (number, table spelling, English, French, transliteration) are unchanged.

import { describe, expect, it } from "vitest";
import { searchSurahs } from "./quranService";

const numbers = (q: string) => searchSurahs(q, "ar").map((s) => s.number);

describe("searchSurahs without تشكيل (W1)", () => {
  it("finds each سورة by its plain Arabic name", () => {
    expect(numbers("الملك")).toContain(67);
    expect(numbers("الشورى")).toContain(42);
    expect(numbers("الشوري")).toContain(42);
    expect(numbers("يس")).toContain(36);
    expect(numbers("آل عمران")).toEqual([3]);
    expect(numbers("ال عمران")).toEqual([3]);
    expect(numbers("الفاتحة")).toEqual([1]);
    expect(numbers("مريم")).toEqual([19]);
  });

  it("a query with marks still finds it, and the table spelling as before", () => {
    expect(numbers("المُلك")).toContain(67);
    expect(numbers("الفَاتِحة")).toEqual([1]);
  });

  it("numbers (ASCII and Arabic-Indic), English and French as before", () => {
    expect(numbers("67")).toContain(67);
    expect(numbers("٦٧")).toContain(67);
    expect(numbers("Mulk")).toEqual([67]);
    expect(numbers("al-mulk")).toEqual([67]);
    expect(numbers("Maryam")).toEqual([19]);
    expect(numbers("Ash Shûrâ")).toEqual([42]);
  });

  it("an empty query is the whole list; nonsense finds nothing", () => {
    expect(numbers("")).toHaveLength(114);
    expect(numbers("   ")).toHaveLength(114);
    expect(numbers("zzzz")).toEqual([]);
    expect(numbers("ظظظ")).toEqual([]);
  });
});
