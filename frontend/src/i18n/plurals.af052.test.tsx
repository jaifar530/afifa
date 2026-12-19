// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-052 fix 4: the آية count agrees with its number. A real i18next instance
// with the real locale files (the other suites mock `t`, which cannot show
// agreement): 1 «آية واحدة», 2 «آيتان», 3-10 «آيات», 11-99 and 100+ «آية».
// The picker's rows and the 114 map's titles use `mushaf.ayahCount`; the
// student's progress line «… من N آية» takes the plural form of its total.

import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import i18next from "i18next";
import ar from "./locales/ar.json";
import en from "./locales/en.json";
import fr from "./locales/fr.json";

const real = vi.hoisted(() => ({ t: null as null | ((key: string, opts?: Record<string, unknown>) => string) }));

function instance(lng: string) {
  const i = i18next.createInstance();
  void i.init({
    lng,
    fallbackLng: false,
    initImmediate: false,
    resources: { ar: { translation: ar }, en: { translation: en }, fr: { translation: fr } },
    interpolation: { escapeValue: false },
  });
  return i;
}

const AR = instance("ar");
const EN = instance("en");
const FR = instance("fr");
real.t = (key, opts) => String(AR.t(key, opts as never));

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string, opts?: Record<string, unknown>) => real.t!(key, opts), i18n: { language: "ar" } }),
}));

import { SurahPicker } from "../components/recitations/SurahPicker";
import { SurahProgressGrid } from "../components/recitations/SurahProgressGrid";

describe("the آية count agrees with its number (AF-052 fix 4)", () => {
  it("Arabic: 1, 2, 3, 10, 11, 30, 52, 100, 286", () => {
    const ar = (count: number) => AR.t("mushaf.ayahCount", { count });
    expect(ar(1)).toBe("آية واحدة");
    expect(ar(2)).toBe("آيتان");
    expect(ar(3)).toBe("3 آيات");
    expect(ar(10)).toBe("10 آيات");
    expect(ar(11)).toBe("11 آية");
    expect(ar(30)).toBe("30 آية");
    expect(ar(52)).toBe("52 آية");
    expect(ar(100)).toBe("100 آية");
    expect(ar(286)).toBe("286 آية");
  });

  it("English and French", () => {
    expect(EN.t("mushaf.ayahCount", { count: 1 })).toBe("1 ayah");
    expect(EN.t("mushaf.ayahCount", { count: 30 })).toBe("30 ayahs");
    expect(FR.t("mushaf.ayahCount", { count: 1 })).toBe("1 verset");
    expect(FR.t("mushaf.ayahCount", { count: 286 })).toBe("286 versets");
  });

  it("the old heading word stays", () => {
    expect(AR.t("mushaf.ayahs")).toBe("آيات");
  });

  it("the picker's rows: «الملك · 30 آية», «البقرة · 286 آية», «العصر · 3 آيات»", () => {
    render(<SurahPicker value={67} onChange={() => {}} riwaya="hafs" />);
    const trigger = screen.getByRole("button", { expanded: false });
    expect(trigger.textContent).toContain("· 30 آية");
    fireEvent.click(trigger);
    const rows = screen.getAllByRole("option").map((o) => o.textContent ?? "");
    expect(rows.find((r) => r.startsWith("2. "))).toMatch(/· 286 آية$/);
    expect(rows.find((r) => r.startsWith("14. "))).toMatch(/· 52 آية$/);
    expect(rows.find((r) => r.startsWith("103. "))).toMatch(/· 3 آيات$/);
    expect(rows.find((r) => r.startsWith("110. "))).toMatch(/· 3 آيات$/);
    // Every row: «آيات» when the last two digits are 3-10 (7, 206), else «آية».
    for (const r of rows) {
      const m = / · (\d+) (آيات|آية)$/.exec(r);
      expect(m, r).not.toBeNull();
      const n = Number(m![1]) % 100;
      expect(m![2], r).toBe(n >= 3 && n <= 10 ? "آيات" : "آية");
    }
  });

  it("the 114 map's titles", () => {
    const { container } = render(<SurahProgressGrid surahBestGrades={[]} />);
    const titles = [...container.querySelectorAll("[title]")].map((n) => n.getAttribute("title") ?? "");
    expect(titles.find((s) => s.startsWith("2. "))).toContain("· 286 آية ·");
    expect(titles.find((s) => s.startsWith("67. "))).toContain("· 30 آية ·");
    expect(titles.find((s) => s.startsWith("114. "))).toContain("· 6 آيات ·");
  });

  it("the progress line takes the form of its total", () => {
    const line = (covered: number, total: number) => AR.t("studentHome.course.progress", { covered, total, count: total });
    expect(line(24, 30)).toBe("24 من 30 آية");
    expect(line(100, 286)).toBe("100 من 286 آية");
    expect(line(2, 7)).toBe("2 من 7 آيات");
    expect(line(0, 3)).toBe("0 من 3 آيات");
    expect(line(5, 11)).toBe("5 من 11 آية");
    expect(EN.t("studentHome.course.progress", { covered: 3, total: 30, count: 30 })).toBe("3 of 30 ayahs");
  });
});
