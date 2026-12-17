// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W4 (ST1; plan 5.3, 7): the card «مقرركِ هذا العام» in its five states
// (no seat, a مقرر with no سورة, not started, partly done, complete), in
// Arabic as the student reads it.

import { beforeAll, describe, expect, it } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import i18n from "../../i18n";
import { StudentCourseCard } from "./StudentCourseCard";
import { getPageForSurahStart } from "../../lib/quranService";
import type { CourseFocus } from "../../types";
import { focusComplete, focusNoSurah, focusNotStarted, focusPartly } from "../../test/courseFocusFixture";

beforeAll(async () => {
  await i18n.changeLanguage("ar");
});

const draw = (focus: CourseFocus | null) =>
  render(
    <MemoryRouter>
      <StudentCourseCard focus={focus} />
    </MemoryRouter>,
  );

const MULK_PAGE = getPageForSurahStart(67, "hafs");

describe("StudentCourseCard", () => {
  it("no seat (course_focus null): nothing", () => {
    const { container } = draw(null);
    expect(container.innerHTML).toBe("");
  });

  it("a مقرر with no سورة: «مقرركِ هذا العام: …» only", () => {
    draw(focusNoSurah({ state: "running" }));
    const card = screen.getByTestId("student-course-card");
    expect(card.dataset.stage).toBe("noSurah");
    expect(within(card).getByRole("heading", { name: "مقرركِ هذا العام: مقرر الحفظ" })).toBeInTheDocument();
    // The line is the title: not said twice.
    expect(card.textContent?.match(/مقرركِ هذا العام/g)).toHaveLength(1);
    expect(within(card).queryByTestId("course-card-name")).toBeNull();
    expect(within(card).queryByRole("progressbar")).toBeNull();
    expect(within(card).queryByText(/تقييمكِ هذا العام/)).toBeNull();
    expect(within(card).queryByRole("link", { name: "افتحي السورة في المصحف" })).toBeNull();
  });

  it("not started: the سورة, the assessment line, 0 of 30, the note, the مصحف link", () => {
    draw(focusNotStarted({ state: "running" }));
    const card = screen.getByTestId("student-course-card");
    expect(card.dataset.stage).toBe("notStarted");
    expect(within(card).getByTestId("course-card-surah")).toHaveTextContent("سورة الملك");
    expect(within(card).getByTestId("course-card-assessment")).toHaveTextContent("تقييمكِ هذا العام في سورة الملك.");
    expect(within(card).getByTestId("course-card-progress")).toHaveTextContent("٠ من ٣٠ آية");
    expect(within(card).getByTestId("course-card-progress")).not.toHaveTextContent("آخر تقييم");
    expect(within(card).getByTestId("course-card-note")).toHaveTextContent("لم تبدئي التلاوة في هذه السورة بعد.");
    expect(within(card).queryByTestId("course-card-grades")).toBeNull();
    expect(within(card).getByText("تلاواتكِ في سور أخرى تبقى في سجلّكِ، ولا تُحسب في تقدّم المقرر.")).toBeInTheDocument();
    expect(within(card).getByRole("progressbar")).toHaveAttribute("aria-valuenow", "0");
    expect(within(card).getByRole("link", { name: "افتحي السورة في المصحف" })).toHaveAttribute("href", `/mushaf/${MULK_PAGE}`);
    // The derived name: no extra name line.
    expect(within(card).queryByTestId("course-card-name")).toBeNull();
    // Her series.
    expect(within(card).getByText("سلسلتكِ: سلسلة الأحد")).toBeInTheDocument();
  });

  it("partly done: 14 of 30, the last grade, the grades inside the سورة, no final mark", () => {
    draw(focusPartly());
    const card = screen.getByTestId("student-course-card");
    expect(card.dataset.stage).toBe("partly");
    expect(within(card).getByTestId("course-card-progress")).toHaveTextContent("١٤ من ٣٠ آية · آخر تقييم: جيد");
    expect(within(card).queryByTestId("course-card-note")).toBeNull();
    const grades = within(card).getByTestId("course-card-grades");
    expect(grades).toHaveTextContent("تقييماتكِ في السورة:");
    expect(grades).toHaveTextContent("ممتاز ١");
    expect(grades).toHaveTextContent("جيد ٢");
    expect(grades).toHaveTextContent("يحتاج تحسين ٠");
    expect(grades).toHaveTextContent("ضعيف ٠");
    const bar = within(card).getByRole("progressbar", { name: "آيات سورة الملك" });
    expect(bar).toHaveAttribute("aria-valuenow", "14");
    expect(bar).toHaveAttribute("aria-valuemax", "30");
    expect(parseFloat((bar.firstElementChild as HTMLElement).style.width)).toBeCloseTo((14 / 30) * 100, 3);
    // Running: «اختاري حلقتك» is not replaced here (M8 only while offered).
    expect(within(card).queryByRole("link", { name: "عرض مقرري" })).toBeNull();
  });

  it("completed rows with no grade: آيات covered, no «آخر تقييم», no grade line", () => {
    draw(focusPartly({ grades: { excellent: 0, good: 0, needs_work: 0, weak: 0 }, last_grade: null }));
    const card = screen.getByTestId("student-course-card");
    expect(within(card).getByTestId("course-card-progress")).toHaveTextContent("١٤ من ٣٠ آية");
    expect(within(card).getByTestId("course-card-progress")).not.toHaveTextContent("آخر تقييم");
    expect(within(card).queryByTestId("course-card-grades")).toBeNull();
  });

  it("complete: 30 of 30 and «أتممتِ السورة كاملة. بارك الله فيكِ.»", () => {
    draw(focusComplete());
    const card = screen.getByTestId("student-course-card");
    expect(card.dataset.stage).toBe("complete");
    expect(within(card).getByTestId("course-card-progress")).toHaveTextContent("٣٠ من ٣٠ آية · آخر تقييم: ممتاز");
    expect(within(card).getByTestId("course-card-note")).toHaveTextContent("أتممتِ السورة كاملة. بارك الله فيكِ.");
    expect((within(card).getByRole("progressbar").firstElementChild as HTMLElement).style.width).toBe("100%");
  });

  it("M8: while her مقرر is offered, a way back to her series choice", () => {
    draw(focusNotStarted({ state: "registration" }));
    expect(screen.getByRole("link", { name: "عرض مقرري" })).toHaveAttribute("href", "/choose-series?course=c1");
  });

  it("D16: last year's مقرر keeps her card, titled with its year", () => {
    draw(focusComplete({ state: "finished", academic_year: "١٤٤٧" }));
    const card = screen.getByTestId("student-course-card");
    expect(within(card).getByRole("heading", { name: "مقرركِ للعام ١٤٤٧" })).toBeInTheDocument();
    expect(within(card).getByTestId("course-card-assessment")).toHaveTextContent("كان تقييمكِ في سورة الملك.");
  });

  it("D16 with no سورة: last year's title, then the name (never «هذا العام»)", () => {
    draw(focusNoSurah({ state: "archived", academic_year: "١٤٤٧" }));
    const card = screen.getByTestId("student-course-card");
    expect(within(card).getByRole("heading", { name: "مقرركِ للعام ١٤٤٧" })).toBeInTheDocument();
    expect(within(card).getByTestId("course-card-name")).toHaveTextContent("مقرر الحفظ");
    expect(card).not.toHaveTextContent("هذا العام");
  });

  it("the bar is not rounded: 1 of 286 is not empty, 285 of 286 is not full", () => {
    const r = draw(focusPartly({ surah: 2, course_name: "سورة البقرة", ayahs_total: 286, ayahs_covered: 1, furthest_ayah: 1 }));
    const fill = () => parseFloat((screen.getByRole("progressbar").firstElementChild as HTMLElement).style.width);
    expect(fill()).toBeGreaterThan(0);
    r.unmount();
    draw(focusPartly({ surah: 2, course_name: "سورة البقرة", ayahs_total: 286, ayahs_covered: 285, furthest_ayah: 286 }));
    expect(fill()).toBeLessThan(100);
  });

  it("a custom name keeps its name under the سورة", () => {
    draw(focusPartly({ course_name: "مقرر الحفظ المكثف" }));
    expect(screen.getByTestId("course-card-surah")).toHaveTextContent("سورة الملك");
    expect(screen.getByTestId("course-card-name")).toHaveTextContent("مقرر الحفظ المكثف");
  });

  it("in English: Surah Al-Mulk, 14 of 30 ayahs", async () => {
    await i18n.changeLanguage("en");
    try {
      draw(focusPartly());
      expect(screen.getByTestId("course-card-surah")).toHaveTextContent("Surah Al-Mulk");
      expect(screen.getByTestId("course-card-assessment")).toHaveTextContent("This year you are assessed on Surah Al-Mulk.");
      expect(screen.getByTestId("course-card-progress")).toHaveTextContent("14 of 30 ayahs · Last grade: Good");
    } finally {
      await i18n.changeLanguage("ar");
    }
  });
});
