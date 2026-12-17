// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 T3: «من آية» of a new turn after the student's last stop in the مقرر's سورة.

import { describe, expect, it } from "vitest";
import { ayahAfterStop } from "./turnStart";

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
