// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W5 strings (WZ3 the staff card «مقرر العام», SM5 two years open under
// one مقرر, the audit label of the setting, T3 the turn's first آية). A file of
// its own so the parallel phases' edits of `locales.test.ts` merge cleanly.

import { describe, expect, it } from "vitest";
import ar from "./locales/ar.json";
import en from "./locales/en.json";
import fr from "./locales/fr.json";

function lookup(dict: unknown, key: string): unknown {
  return key.split(".").reduce<unknown>(
    (node, part) => (node && typeof node === "object" ? (node as Record<string, unknown>)[part] : undefined),
    dict,
  );
}

const holes = (s: string) => [...s.matchAll(/{{(\w+)}}/g)].map((m) => m[1]).sort();

const added = [
  "home.yearCourse.title",
  "home.yearCourse.none",
  "home.yearCourse.draft",
  "home.yearCourse.continue",
  "home.yearCourse.preparing",
  "home.yearCourse.preparingNoCount",
  "home.yearCourse.registration",
  "home.yearCourse.running",
  "home.yearCourse.ending",
  "home.yearCourse.finished",
  "home.yearCourse.several",
  "home.yearCourse.openCourses",
  "courses.choose.otherYear",
  "courses.choose.otherYearOpen",
  "courses.mySeries.yearBlock",
  "recitations.fromAyahTotal",
  "recitations.fromAyahLastStop",
  "auditLog.details.perYearOne",
  "auditLog.details.perYearSeveral",
];

describe("AF-049 W5 strings (the staff card, two years open, the audit label, the turn's first آية)", () => {
  it("has every new key in Arabic, English and French, with the same placeholders", () => {
    for (const key of added) {
      const want = holes(String(lookup(ar, key)));
      for (const [lang, dict] of Object.entries({ ar, en, fr })) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
        expect(holes(String(value)), `${lang}: ${key}`).toEqual(want);
      }
    }
  });

  it("takes the plan's Arabic (5.4) where it gives one", () => {
    expect(lookup(ar, "home.yearCourse.title")).toBe("مقرر العام");
    expect(lookup(ar, "home.yearCourse.none")).toBe("لم يُعدّ مقرر هذا العام بعد.");
    expect(lookup(ar, "home.yearCourse.continue")).toBe("أكملي المراجعة والنشر");
    expect(lookup(ar, "home.yearCourse.preparing")).toBe("تضيف الأميرات سلاسلهن حتى {{date}} · أضافت {{done}} من {{total}}");
    expect(lookup(ar, "home.yearCourse.registration")).toBe("التسجيل مفتوح حتى {{date}} · المسجّلات: {{n}}");
    expect(lookup(ar, "home.yearCourse.running")).toBe("قيد التدريس حتى {{date}}");
    expect(lookup(ar, "home.yearCourse.ending")).toBe("ينتهي مقرر العام في {{date}}. ابدئي إعداد مقرر العام القادم.");
    // {{course}} is the whole title («مقرر سورة الملك»), so the plan's text reads the same.
    expect(String(lookup(ar, "home.yearCourse.draft")).replace("{{course}}", "مقرر سورة الملك")).toBe(
      "مقرر سورة الملك مسودة لم تُنشر.",
    );
    expect(
      String(lookup(ar, "courses.choose.otherYear"))
        .replace("{{year}}", "1449")
        .replace("{{course}}", "مقرر سورة يس")
        .replace("{{date}}", "1 يناير"),
    ).toBe("التسجيل للعام 1449 (مقرر سورة يس) يبدأ 1 يناير");
    expect(
      String(lookup(ar, "courses.mySeries.yearBlock")).replace("{{year}}", "١٤٤٩هـ").replace("{{course}}", "مقرر سورة يس"),
    ).toBe("العام الدراسي ١٤٤٩هـ · مقرر سورة يس");
    expect(lookup(ar, "recitations.fromAyahTotal")).toBe("من {{total}}");
    expect(lookup(ar, "auditLog.details.perYearOne")).toBe("مقرر واحد");
    expect(lookup(ar, "auditLog.details.perYearSeveral")).toBe("عدة مقررات");
  });

  it("speaks to a woman and never asks the أميرة to choose a مقرر", () => {
    for (const key of ["home.yearCourse.none", "home.yearCourse.continue", "home.yearCourse.ending", "home.yearCourse.finished"])
      expect(String(lookup(ar, key)), key).not.toMatch(/ابدأ |أكمل /);
    expect(String(lookup(ar, "courses.mySeries.yearBlock"))).not.toMatch(/اختار/);
  });
});
