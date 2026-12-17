// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W4 (ST2): the 114 map with the مقرر's square ringed. Without the
// prop the grid is as before (also proved by the page snapshots).

import { beforeAll, describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import i18n from "../../i18n";
import { SurahProgressGrid } from "./SurahProgressGrid";

beforeAll(async () => {
  await i18n.changeLanguage("ar");
});

const grades = [
  { surah: 1, best_grade: "good" },
  { surah: 67, best_grade: "excellent" },
];

describe("SurahProgressGrid with the مقرر's سورة", () => {
  it("rings one square, names it for screen readers, and adds a key line", () => {
    const { container } = render(<SurahProgressGrid surahBestGrades={grades} courseSurah={67} />);
    const ringed = container.querySelectorAll("[data-course-surah]");
    expect(ringed).toHaveLength(1);
    const cell = ringed[0] as HTMLElement;
    expect(cell).toHaveTextContent("67");
    expect(cell.className).toContain("outline-2");
    expect(cell.getAttribute("aria-label")).toMatch(/^67\. .+ · سورة المقرر$/);
    expect(screen.getByRole("button", { name: /سورة المقرر$/ })).toBe(cell);
    // Its grade colour stays.
    expect(cell.className).toContain("bg-[#1B5E20]");
    // No other square has a name of its own.
    expect(container.querySelectorAll("button[aria-label]")).toHaveLength(1);
    expect(screen.getByTestId("course-surah-key")).toHaveTextContent("سورة المقرر:");
  });

  it("a square not yet recited is ringed too", () => {
    const { container } = render(<SurahProgressGrid surahBestGrades={grades} courseSurah={18} />);
    const cell = container.querySelector("[data-course-surah]") as HTMLElement;
    expect(cell).toHaveTextContent("18");
    expect(cell.className).toContain("bg-gray-200");
  });

  it("without a سورة (absent, null, or not a سورة number) the grid is as before", () => {
    const before = render(<SurahProgressGrid surahBestGrades={grades} />);
    const html = before.container.innerHTML;
    expect(before.container.querySelector("[data-course-surah]")).toBeNull();
    expect(screen.queryByTestId("course-surah-key")).toBeNull();
    before.unmount();
    for (const courseSurah of [null, undefined, 0, 115, 6.5]) {
      const r = render(<SurahProgressGrid surahBestGrades={grades} courseSurah={courseSurah} />);
      expect(r.container.innerHTML, String(courseSurah)).toBe(html);
      r.unmount();
    }
  });
});
