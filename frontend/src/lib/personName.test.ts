// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from "vitest";
import {
  allPartsFilled,
  fullName,
  hasNameParts,
  namePartsFromUser,
  namePartsPayload,
  normalizePart,
  shortName,
  splitSingleName,
  validateNameParts,
  validatePart,
} from "./personName";

const parts = (first_name: string, second_name: string, third_name: string, tribe_name: string) => ({
  first_name,
  second_name,
  third_name,
  tribe_name,
});

describe("validatePart (mirrors backend name_parts.rs)", () => {
  it("accepts Arabic, Latin, compound names and harakat", () => {
    for (const good of ["محمد", "عبد الله", "آل سعيد", "مُحَمَّد", "Ali", "O'Neil", "Jean-Luc", "Zoë", "Ab"]) {
      expect(validatePart(good), good).toBeNull();
    }
  });

  it("normalizes spaces and tatweel", () => {
    expect(normalizePart("  عبد    الله ")).toBe("عبد الله");
    expect(normalizePart("محـــمد")).toBe("محمد");
  });

  it("reports required, too short, too long and invalid", () => {
    expect(validatePart("")).toBe("name_part_required");
    expect(validatePart("   ")).toBe("name_part_required");
    expect(validatePart(null)).toBe("name_part_required");
    expect(validatePart("م")).toBe("name_part_too_short");
    expect(validatePart("ا".repeat(20))).toBeNull();
    expect(validatePart("ا".repeat(21))).toBe("name_part_too_long");
    for (const bad of ["Ali1", "محمد٣", "a.b", "Ali!", "-Ali", "محمد😀", "http", "Ali\u200Bx", "محمد،", "1"]) {
      expect(validatePart(bad), bad).toBe("name_part_invalid");
    }
  });

  it("validates the four fields and builds a normalized payload", () => {
    expect(validateNameParts(parts("محمد", "", "x1", "الحارثي"))).toEqual({
      second_name: "name_part_required",
      third_name: "name_part_invalid",
    });
    expect(validateNameParts(parts("محمد", "سالم", "علي", "الحارثي"))).toEqual({});
    expect(namePartsPayload(parts(" محمد ", "سالم", "عبد  الله", "الحارثي"))).toEqual(
      parts("محمد", "سالم", "عبد الله", "الحارثي"),
    );
    expect(allPartsFilled(parts("a", "b", " ", "d"))).toBe(false);
  });
});

describe("shortName / fullName", () => {
  it("use the parts when all four are present", () => {
    const user = { name: "محمد الحارثي", ...parts("محمد", "سالم", "علي", "الحارثي") };
    expect(hasNameParts(user)).toBe(true);
    expect(shortName(user)).toBe("محمد الحارثي");
    expect(fullName(user)).toBe("محمد سالم علي الحارثي");
  });

  it("fall back to the stored name while a part is missing", () => {
    const user = { name: "Google Name", first_name: "محمد", second_name: null, third_name: "علي", tribe_name: "x" };
    expect(hasNameParts(user)).toBe(false);
    expect(shortName(user)).toBe("Google Name");
    expect(fullName(user)).toBe("Google Name");
    expect(fullName(null)).toBe("");
  });
});

describe("Google name pre-fill split", () => {
  it("splits by word count", () => {
    expect(splitSingleName("")).toEqual(parts("", "", "", ""));
    expect(splitSingleName("محمد")).toEqual(parts("محمد", "", "", ""));
    expect(splitSingleName("محمد الحارثي")).toEqual(parts("محمد", "", "", "الحارثي"));
    expect(splitSingleName("محمد سالم الحارثي")).toEqual(parts("محمد", "سالم", "", "الحارثي"));
    expect(splitSingleName("محمد سالم علي الحارثي")).toEqual(parts("محمد", "سالم", "علي", "الحارثي"));
    expect(splitSingleName("محمد سالم علي حمد الحارثي")).toEqual(parts("محمد", "سالم", "علي حمد", "الحارثي"));
    expect(splitSingleName("Mary Jane Smith")).toEqual(parts("Mary", "Jane", "", "Smith"));
  });

  it("keeps only Arabic or Latin letter words", () => {
    expect(splitSingleName("Ali 123 😀 Smith")).toEqual(parts("Ali", "", "", "Smith"));
    expect(splitSingleName("Иван Ali")).toEqual(parts("Ali", "", "", ""));
  });

  it("pre-fills from the stored name only when no part is stored", () => {
    expect(namePartsFromUser({ name: "محمد سالم الحارثي" })).toEqual(parts("محمد", "سالم", "", "الحارثي"));
    expect(
      namePartsFromUser({ name: "x y", first_name: "أحمد", second_name: null, third_name: null, tribe_name: null }),
    ).toEqual(parts("أحمد", "", "", ""));
  });
});
