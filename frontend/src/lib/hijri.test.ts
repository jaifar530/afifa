// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: Hijri conversion (Umm al-Qura through Intl), Arabic month names and
// digits, today in Asia/Muscat, and the issue date range.

import { describe, expect, it } from "vitest";
import {
  formatGregorian,
  formatHijri,
  hijriArithmetic,
  isHijriInRange,
  isIssueDateAllowed,
  issueDateRange,
  toArabicIndicDigits,
  toHijri,
  todayIn,
} from "./hijri";

describe("toHijri", () => {
  it.each([
    ["2026-12-12", { y: 1448, m: 7, d: 3 }],
    ["2025-03-01", { y: 1446, m: 9, d: 1 }], // 1 Ramadan 1446
    ["2024-06-16", { y: 1445, m: 12, d: 10 }], // Eid al-Adha 1445
    ["2023-03-23", { y: 1444, m: 9, d: 1 }], // 1 Ramadan 1444
    ["2000-01-01", { y: 1420, m: 9, d: 24 }],
  ])("%s", (iso, expected) => {
    expect(toHijri(iso)).toEqual(expected);
  });

  it("the arithmetic fallback stays within two days of Umm al-Qura", () => {
    for (const iso of ["2026-12-12", "2025-03-01", "2024-06-16", "2023-03-23"]) {
      const a = hijriArithmetic(iso)!;
      const u = toHijri(iso)!;
      const toDays = (h: { y: number; m: number; d: number }) => h.y * 354.37 + (h.m - 1) * 29.53 + h.d;
      expect(Math.abs(toDays(a) - toDays(u))).toBeLessThanOrEqual(2);
    }
  });

  it("refuses a malformed date", () => {
    expect(toHijri("12/12/2026")).toBeNull();
  });
});

describe("formatting", () => {
  it("writes Arabic month names and Arabic-Indic digits", () => {
    expect(formatHijri({ y: 1448, m: 7, d: 3 })).toBe("٣ رجب ١٤٤٨ هـ");
    expect(formatHijri({ y: 1448, m: 6, d: 2 })).toBe("٢ جمادى الآخرة ١٤٤٨ هـ");
    expect(formatGregorian("2026-12-12")).toBe("١٢ ديسمبر ٢٠٢٦ م");
    expect(formatGregorian("2026-12-12", "latin")).toBe("12 ديسمبر 2026 م");
    expect(toArabicIndicDigits("AF-12")).toBe("AF-١٢");
  });
});

describe("issue dates", () => {
  it("today is taken in Asia/Muscat (UTC+4)", () => {
    // 21:30 UTC on 12 December is 01:30 on 13 December in Muscat.
    expect(todayIn("Asia/Muscat", new Date("2026-12-12T21:30:00Z"))).toBe("2026-12-13");
    expect(todayIn("Asia/Muscat", new Date("2026-12-12T10:00:00Z"))).toBe("2026-12-12");
  });

  it("allows today back to two years, not the future", () => {
    const today = "2026-12-13";
    expect(issueDateRange(today)).toEqual({ min: "2024-12-13", max: "2026-12-13" });
    expect(isIssueDateAllowed("2026-12-13", today)).toBe(true);
    expect(isIssueDateAllowed("2024-12-13", today)).toBe(true);
    expect(isIssueDateAllowed("2024-12-12", today)).toBe(false);
    expect(isIssueDateAllowed("2026-12-14", today)).toBe(false);
    expect(isIssueDateAllowed("", today)).toBe(false);
    expect(issueDateRange("2028-02-29").min).toBe("2026-02-28");
  });

  it("checks the ranges the server accepts", () => {
    expect(isHijriInRange({ y: 1448, m: 7, d: 3 })).toBe(true);
    expect(isHijriInRange({ y: 1448, m: 13, d: 3 })).toBe(false);
    expect(isHijriInRange({ y: 1448, m: 7, d: 31 })).toBe(false);
    expect(isHijriInRange({ y: 1399, m: 7, d: 3 })).toBe(false);
  });
});
