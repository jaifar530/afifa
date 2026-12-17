// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 S2: `surahProgressOf` reads B3's two keys safely.

import { describe, expect, it } from "vitest";
import { surahProgressOf } from "./surahProgress";

describe("surahProgressOf", () => {
  it("reads the furthest آية of the total", () => {
    expect(surahProgressOf({ surah_furthest_ayah: 12, surah_ayahs_total: 30 })).toEqual({ furthest: 12, total: 30 });
  });

  it("a total with no furthest: seated, not started", () => {
    expect(surahProgressOf({ surah_furthest_ayah: null, surah_ayahs_total: 30 })).toEqual({ furthest: null, total: 30 });
  });

  it("no total (a free حلقة, a مقرر with no سورة, an older server): nothing", () => {
    expect(surahProgressOf({ surah_furthest_ayah: null, surah_ayahs_total: null })).toBeNull();
    expect(surahProgressOf({ surah_furthest_ayah: 12, surah_ayahs_total: null })).toBeNull();
    expect(surahProgressOf({})).toBeNull();
    expect(surahProgressOf(null)).toBeNull();
  });

  it("guards odd values", () => {
    expect(surahProgressOf({ surah_furthest_ayah: 40, surah_ayahs_total: 30 })).toEqual({ furthest: 30, total: 30 });
    expect(surahProgressOf({ surah_furthest_ayah: 0, surah_ayahs_total: 30 })).toEqual({ furthest: null, total: 30 });
    expect(surahProgressOf({ surah_furthest_ayah: 3, surah_ayahs_total: 0 })).toBeNull();
  });
});
