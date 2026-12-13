// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-023: institution labels, groups and admin error keys.

import { describe, expect, it, vi } from "vitest";
import { AxiosError, AxiosHeaders } from "axios";

vi.mock("../lib/api", () => ({ api: {}, userFacingApiError: () => "error" }));

import {
  isEmailDomain,
  parseEmailDomains,
  groupByKind,
  institutionErrorKey,
  institutionLabel,
  kindGroupKey,
  kindLabelKey,
  type Institution,
} from "./institutions";

function axiosErr(status: number, data: unknown): AxiosError {
  const headers = new AxiosHeaders();
  return new AxiosError("fail", "ERR", undefined, undefined, {
    status,
    statusText: "",
    headers,
    config: { headers },
    data,
  });
}

describe("institutionLabel", () => {
  const withEnglish = { name_ar: "جامعة الشرقية", name_en: "A'Sharqiyah University" };
  const arabicOnly = { name_ar: "كلية البيان", name_en: null };

  it("Arabic name in Arabic", () => {
    expect(institutionLabel(withEnglish, "ar")).toBe("جامعة الشرقية");
    expect(institutionLabel(withEnglish, "ar-OM")).toBe("جامعة الشرقية");
    expect(institutionLabel(withEnglish, undefined)).toBe("جامعة الشرقية");
  });

  it("English name in English and French, Arabic when there is none", () => {
    expect(institutionLabel(withEnglish, "en")).toBe("A'Sharqiyah University");
    expect(institutionLabel(withEnglish, "fr")).toBe("A'Sharqiyah University");
    expect(institutionLabel(arabicOnly, "en")).toBe("كلية البيان");
    expect(institutionLabel({ name_ar: "كلية", name_en: "  " }, "fr")).toBe("كلية");
  });
});

describe("kinds", () => {
  it("label keys and groups in university, college, school order (non-empty only)", () => {
    expect(kindLabelKey("college")).toBe("institutions.kind.college");
    expect(kindGroupKey("school")).toBe("institutions.group.school");
    const list = [
      { code: "s", kind: "school" },
      { code: "u", kind: "university" },
      { code: "s2", kind: "school" },
    ] as Pick<Institution, "code" | "kind">[];
    expect(groupByKind(list)).toEqual([
      { kind: "university", items: [list[1]] },
      { kind: "school", items: [list[0], list[2]] },
    ]);
  });
});

describe("institutionErrorKey", () => {
  it("maps the admin refusals to their messages", () => {
    for (const code of [
      "invalid_name",
      "invalid_kind",
      "duplicate_institution",
      "institution_in_use",
      "last_enabled_institution",
    ]) {
      expect(institutionErrorKey(axiosErr(code.startsWith("invalid") ? 400 : 409, { error: code }))).toBe(
        `institutions.errors.${code}`,
      );
    }
    expect(institutionErrorKey(axiosErr(404, { error: "not_found" }))).toBe("institutions.errors.not_found");
  });

  it("leaves other errors to the generic message", () => {
    expect(institutionErrorKey(axiosErr(500, { error: "server_error" }))).toBeNull();
    expect(institutionErrorKey(new Error("x"))).toBeNull();
  });
});

describe("AF-024 parseEmailDomains", () => {
  it("reads one domain per line (or commas, spaces), lowercased, without duplicates", () => {
    expect(parseEmailDomains("")).toEqual([]);
    expect(parseEmailDomains([" UTAS.edu.om ", " utas.edu.om, chs.moh.gov.om  "].join("\n"))).toEqual([
      "utas.edu.om",
      "chs.moh.gov.om",
    ]);
    expect(parseEmailDomains("a.om، b.om")).toEqual(["a.om", "b.om"]);
  });

  it("refuses @, wildcards, single labels and IP addresses, like the server", () => {
    for (const bad of ["@utas.edu.om", "s@utas.edu.om", "*.utas.edu.om", "utas", "10.0.0.1", "-a.om", "a_b.om", "جامعة.om"]) {
      expect(parseEmailDomains(bad), bad).toBeNull();
      expect(isEmailDomain(bad), bad).toBe(false);
    }
    expect(isEmailDomain("chs-ibra.moh.gov.om")).toBe(true);
  });
});
