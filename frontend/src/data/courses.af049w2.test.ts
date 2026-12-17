// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 phase W2: the refusal of the setting «مقرر واحد» while a year holds
// two non-archived مقررات (D19, `409 several_courses_in_year`) in words, with
// the years and the names the server lists.

import { describe, expect, it, vi } from "vitest";
import { courseErrorKey, courseErrorText } from "./courses";

const t = (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${JSON.stringify(opts)}` : key);
const refusal = (code: string, extra: Record<string, unknown> = {}) => ({
  isAxiosError: true,
  response: { status: 409, data: { error: code, code, ...extra } },
});

describe("several_courses_in_year (AF-049 W2)", () => {
  it("is a known course refusal", () => {
    expect(courseErrorKey(refusal("several_courses_in_year"))).toBe("courses.errors.several_courses_in_year");
  });

  it("names each year and its مقررات, years joined by «؛ »", () => {
    const err = refusal("several_courses_in_year", {
      years: [
        { id: "y1", name: "١٤٤٨هـ", courses: ["سورة مريم", "سورة الحج"] },
        { id: "y0", name: "1447", courses: ["سورة النور", "سورة يس"] },
      ],
    });
    expect(courseErrorText(t, err, "x")).toBe(
      `courses.settings.severalRefused {"years":"courses.settings.severalYear {\\"year\\":\\"١٤٤٨هـ\\",\\"courses\\":\\"سورة مريم، سورة الحج\\"}؛ courses.settings.severalYear {\\"year\\":\\"1447\\",\\"courses\\":\\"سورة النور، سورة يس\\"}"}`,
    );
  });

  it("falls back to the plain text when the answer carries no list", () => {
    expect(courseErrorText(t, refusal("several_courses_in_year"), "x")).toBe("courses.errors.several_courses_in_year");
    expect(courseErrorText(t, refusal("several_courses_in_year", { years: [{ id: "y" }] }), "x")).toBe(
      "courses.errors.several_courses_in_year",
    );
  });
});

vi.mock("../lib/api", () => ({ api: {}, userFacingApiError: () => "generic error" }));
