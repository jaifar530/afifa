// SPDX-License-Identifier: AGPL-3.0-or-later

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

describe("locale keys used by the home agenda", () => {
  it("has the month navigation labels under sessions in Arabic, English and French", () => {
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of ["sessions.calendarPrevMonth", "sessions.calendarNextMonth"]) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
  });
});

describe("AF-017 four-part name strings", () => {
  it("has every nameParts key in Arabic, English and French", () => {
    const keys = Object.keys((ar as { nameParts: Record<string, string> }).nameParts);
    expect(keys.length).toBeGreaterThan(10);
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        const value = lookup(dict, `nameParts.${key}`);
        expect(typeof value === "string" && value.length > 0, `${lang}: nameParts.${key}`).toBe(true);
      }
    }
  });
});

describe("AF-020 Oman profile strings", () => {
  it("has every new profile, error and admin settings key in Arabic, English and French", () => {
    const arDict = ar as unknown as {
      profile: { oman: Record<string, string>; universities: Record<string, string> };
      adminSettings: Record<string, string>;
    };
    const keys = [
      ...Object.keys(arDict.profile.oman).map((k) => `profile.oman.${k}`),
      ...Object.keys(arDict.profile.universities).map((k) => `profile.universities.${k}`),
      ...Object.keys(arDict.adminSettings).map((k) => `adminSettings.${k}`),
      "profile.lang.sw",
      "profile.lang.bal",
      // Older stored codes keep their labels.
      "profile.lang.fr",
      "profile.lang.id",
      "profile.lang.ru",
      "errors.male_registration_closed",
      "errors.invalid_language",
      "errors.invalid_university",
      "errors.invalid_phone",
      "errors.invalid_country",
    ];
    expect(keys.length).toBeGreaterThan(20);
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
    expect(lookup(ar, "profile.oman.femaleOnlyNote")).toBe("النظام متاح للطالبات فقط");
    expect(lookup(ar, "adminSettings.nav")).toBe("الإعدادات");
  });

  it("has a label for the fallback university and every offered language", async () => {
    const { DEFAULT_UNIVERSITY, OFFERED_LANGUAGE_CODES } = await import("../data/profilePolicy");
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      // AF-023: institutions come from the API; this label is the fallback when the list fails.
      expect(typeof lookup(dict, `profile.universities.${DEFAULT_UNIVERSITY}`), `${lang}`).toBe("string");
      for (const code of OFFERED_LANGUAGE_CODES) {
        expect(typeof lookup(dict, `profile.lang.${code}`), `${lang}: ${code}`).toBe("string");
      }
    }
  });
});

describe("AF-023 institutions strings", () => {
  function leafKeys(node: unknown, prefix: string): string[] {
    if (node && typeof node === "object") {
      return Object.entries(node as Record<string, unknown>).flatMap(([k, v]) => leafKeys(v, `${prefix}.${k}`));
    }
    return [prefix];
  }

  it("has the same institutions keys in Arabic, English and French", () => {
    const keys = leafKeys((ar as unknown as { institutions: unknown }).institutions, "institutions");
    expect(keys.length).toBeGreaterThan(30);
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      expect(leafKeys((dict as unknown as { institutions: unknown }).institutions, "institutions").sort(), lang).toEqual(
        [...keys].sort(),
      );
      for (const key of [...keys, "errors.university_required"]) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
    expect(lookup(ar, "institutions.title")).toBe("الجامعات والكليات والمدارس");
    expect(lookup(ar, "institutions.form.placeholder")).toBe("اختاري جهة الدراسة");
    expect(lookup(ar, "institutions.form.label")).toBe("جهة الدراسة");
  });
});
