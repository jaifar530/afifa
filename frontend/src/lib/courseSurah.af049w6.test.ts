// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W6 (T8): `singleCourseSurah`, the one سورة of the active series in hand.

import { describe, expect, it } from "vitest";
import { singleCourseSurah } from "./courseSurah";

describe("singleCourseSurah", () => {
  it("one سورة among the series (free ones ignored)", () => {
    expect(singleCourseSurah([{ course_surah: 67 }, { course_surah: 67 }, { course_surah: null }, {}])).toBe(67);
  });

  it("none, or several: null", () => {
    expect(singleCourseSurah([])).toBeNull();
    expect(singleCourseSurah([{ course_surah: null }])).toBeNull();
    expect(singleCourseSurah([{ course_surah: 67 }, { course_surah: 36 }])).toBeNull();
  });

  it("archived series and invalid values do not count", () => {
    expect(singleCourseSurah([{ course_surah: 67 }, { course_surah: 36, is_active: false }])).toBe(67);
    expect(singleCourseSurah([{ course_surah: 67 }, { course_surah: 0 }, { course_surah: 115 }, { course_surah: 2.5 }])).toBe(67);
  });
});
