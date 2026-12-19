// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 T3: «من آية» of a new turn after the student's last stop in the مقرر's سورة.

import { describe, expect, it } from "vitest";
import { ayahAfterStop, stopInSurah } from "./turnStart";

describe("ayahAfterStop", () => {
  it("the آية after her last stop in the مقرر's سورة", () => {
    expect(ayahAfterStop({ surah: 67, ayah_end: 14 }, 67, 30)).toBe(15);
    expect(ayahAfterStop({ surah: 67, ayah_end: 1 }, 67, 30)).toBe(2);
    expect(ayahAfterStop({ surah: 67, ayah_end: 29 }, 67, 30)).toBe(30);
  });

  it("null (آية 1) with no stop, a stop in another سورة, no مقرر سورة, or the سورة recited to its end", () => {
    expect(ayahAfterStop(null, 67, 30)).toBeNull();
    expect(ayahAfterStop(undefined, 67, 30)).toBeNull();
    expect(ayahAfterStop({ surah: 2, ayah_end: 10 }, 67, 30)).toBeNull();
    expect(ayahAfterStop({ surah: 67, ayah_end: 14 }, null, 30)).toBeNull();
    expect(ayahAfterStop({ surah: 67, ayah_end: 30 }, 67, 30)).toBeNull();
    expect(ayahAfterStop({ surah: 67, ayah_end: 31 }, 67, 30)).toBeNull();
  });

  it("a broken stop is ignored", () => {
    expect(ayahAfterStop({ surah: 67, ayah_end: 0 }, 67, 30)).toBeNull();
    expect(ayahAfterStop({ surah: 67, ayah_end: 2.5 }, 67, 30)).toBeNull();
  });
});

describe("stopInSurah (AF-052)", () => {
  const a = { surah: 2, ayah_end: 20 };
  const b = { surah: 67, ayah_end: 12 };
  it("prefers last_stop when it is in the سورة", () => {
    expect(stopInSurah({ last_stop: { surah: 67, ayah_end: 9 }, surah_last_stop: b }, 67)).toEqual({ surah: 67, ayah_end: 9 });
  });
  it("falls back on surah_last_stop when last_stop is outside the سورة", () => {
    expect(stopInSurah({ last_stop: a, surah_last_stop: b }, 67)).toEqual(b);
  });
  it("null with the key absent, null, of another سورة, no row or no سورة", () => {
    expect(stopInSurah({ last_stop: a }, 67)).toBeNull();
    expect(stopInSurah({ last_stop: a, surah_last_stop: null }, 67)).toBeNull();
    expect(stopInSurah({ last_stop: a, surah_last_stop: { surah: 3, ayah_end: 4 } }, 67)).toBeNull();
    expect(stopInSurah(undefined, 67)).toBeNull();
    expect(stopInSurah({ last_stop: b, surah_last_stop: b }, null)).toBeNull();
  });
});
