// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-050 (plan 4.3): the «ابدئي من هنا» card.

import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { StartHereCard } from "./StartHereCard";
import { buildSteps } from "../../lib/firstSteps";
import type { StartHereState } from "../../hooks/useStartHere";
import { course, emptyFacts, roleUser } from "../../test/guidanceFixture";

vi.mock("../help/VideoGuideButton", () => ({ VideoGuideButton: () => null }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

const fmt = { day: (d: string) => d, instant: (i: string) => i };

function state(over: Partial<StartHereState> & { result: StartHereState["result"] }): StartHereState {
  const visible = !!over.result && !over.result.allDone;
  return { visible, shown: visible && !over.folded, folded: false, fold: vi.fn(), unfold: vi.fn(), ...over };
}
const draw = (s: StartHereState) =>
  render(
    <MemoryRouter>
      <StartHereCard state={s} />
    </MemoryRouter>,
  );

describe("StartHereCard", () => {
  it("staff on an empty platform: the steps in order, one button to set up the year", () => {
    const result = buildSteps(roleUser("platform_staff"), emptyFacts("platform_staff"), fmt);
    draw(state({ result }));
    const card = screen.getByTestId("start-here");
    expect(within(card).getByRole("heading", { name: "guidance.card.title" })).toBeTruthy();
    const items = within(card).getAllByRole("listitem").filter((li) => li.hasAttribute("data-step"));
    expect(items.map((li) => `${li.dataset.step}:${li.dataset.state}`)).toEqual([
      "account:done",
      "year_setup:next",
      "team:open",
      "series:locked",
      "registration:locked",
    ]);
    expect(items[1]!.getAttribute("aria-current")).toBe("step");
    const button = within(items[1]!).getByRole("link", { name: "guidance.steps.staff.year.actionCreate" });
    // AF-049 (contract 7): the set-up wizard.
    expect(button.getAttribute("href")).toBe("/admin/courses/setup");
    // The open step's title is a link; locked steps carry their reason.
    expect(within(items[2]!).getByRole("link").getAttribute("href")).toBe("/users?invite=1");
    expect(within(items[3]!).getByText("guidance.steps.staff.afterCourse")).toBeTruthy();
    // Hidden state words for screen readers.
    expect(within(items[0]!).getByText(/guidance.card.state.done/)).toBeTruthy();
    expect(within(card).getByText("guidance.card.progress 1 | 5")).toBeTruthy();
  });

  it("no step is next: «لا شيء مطلوب منكِ الآن» and the meanwhile link, no primary button", () => {
    const result = buildSteps(roleUser("teacher"), emptyFacts("teacher"), fmt);
    draw(state({ result }));
    expect(screen.getByText("guidance.card.waiting")).toBeTruthy();
    expect(screen.getByRole("link", { name: "guidance.steps.teacher.demo" }).getAttribute("href")).toBe("/demo");
    expect(document.querySelector('[aria-current="step"]')).toBeNull();
  });

  it("folds to one line naming the current step, and unfolds", () => {
    const result = buildSteps(roleUser("student"), emptyFacts("student", { open_courses: 1, course: course({ state: "registration" }) }), fmt);
    const fold = vi.fn();
    const s = state({ result, fold });
    const { unmount } = draw(s);
    const hide = screen.getByRole("button", { name: /guidance.card.hide/ });
    expect(hide.getAttribute("aria-expanded")).toBe("true");
    fireEvent.click(hide);
    expect(fold).toHaveBeenCalled();
    unmount();
    const unfold = vi.fn();
    draw(state({ result, folded: true, unfold }));
    expect(screen.getByTestId("start-here").dataset.folded).toBe("true");
    expect(screen.getByText(/guidance.card.current/)).toBeTruthy();
    const show = screen.getByRole("button", { name: /guidance.card.show/ });
    expect(show.getAttribute("aria-expanded")).toBe("false");
    fireEvent.click(show);
    expect(unfold).toHaveBeenCalled();
  });

  it("draws nothing when every step is done or the facts are missing", () => {
    const done = buildSteps(roleUser("student"), emptyFacts("student", { student: { seat: null, ever_seated: true, attended: 0, rooms: 1, recitations: 0, certificates: 0 } }), fmt);
    const { container, unmount } = draw(state({ result: done }));
    expect(container.innerHTML).toBe("");
    unmount();
    const r2 = draw(state({ result: null }));
    expect(r2.container.innerHTML).toBe("");
  });
});
