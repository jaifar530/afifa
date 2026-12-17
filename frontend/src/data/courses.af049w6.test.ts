// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W6 (A4): `surahFiguresOf` reads B3's three totals keys safely.

import { describe, expect, it } from "vitest";
import { surahFiguresOf, type CourseTotals } from "./courses";

const t: CourseTotals = {
  teachers_total: 0,
  teachers_confirmed: 0,
  series_confirmed: 0,
  series_draft: 0,
  seats_total: 0,
  enrolled_total: 0,
};

describe("surahFiguresOf", () => {
  it("reads the figures", () => {
    expect(surahFiguresOf({ ...t, surah_students: 2, surah_done: 1, surah_average_percent: 70 })).toEqual({
      students: 2,
      done: 1,
      average: 70,
    });
  });

  it("is null without a سورة, without a student, on an older server, or with no totals", () => {
    expect(surahFiguresOf({ ...t, surah_students: null, surah_done: null, surah_average_percent: null })).toBeNull();
    expect(surahFiguresOf({ ...t, surah_students: 0, surah_done: 0, surah_average_percent: null })).toBeNull();
    expect(surahFiguresOf(t)).toBeNull();
    expect(surahFiguresOf(undefined)).toBeNull();
    expect(surahFiguresOf(null)).toBeNull();
  });

  it("guards odd values: done above students, an average out of range or missing", () => {
    expect(surahFiguresOf({ ...t, surah_students: 2, surah_done: 5, surah_average_percent: 140 })).toEqual({
      students: 2,
      done: 2,
      average: 100,
    });
    expect(surahFiguresOf({ ...t, surah_students: 2, surah_done: 0, surah_average_percent: null })?.average).toBeNull();
    expect(surahFiguresOf({ ...t, surah_students: 2, surah_done: null })).toBeNull();
    expect(surahFiguresOf({ ...t, surah_students: 1.5, surah_done: 1 })).toBeNull();
  });
});
