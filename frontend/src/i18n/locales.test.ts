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
