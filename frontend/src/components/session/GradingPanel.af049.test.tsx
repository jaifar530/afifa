// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W3 (T1, D11, plan C4): the grading panel falls back to the مقرر's
// سورة instead of سورة 1 (a highlighted range, the current آية or the plan
// being completed still win), and its own سورة drop-down, also the one of
// «الهدف القادم», pins the مقرر's سورة first. Without a سورة it is the same
// select as before.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import type { ReactNode } from "react";
import type { RecitationPublic } from "../../types";
import type { SessionParticipant } from "../../hooks/useSessionState";
import { GradingPanel } from "./GradingPanel";

const gradeMutate = vi.fn();
let gradeSuccess: ((data: RecitationPublic) => void) | null = null;

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && Object.keys(opts).length > 0 ? `${key}:${JSON.stringify(opts)}` : key,
    i18n: { language: "ar" },
  }),
}));

vi.mock("../../data/recitations", () => ({
  useRecitationsFeed: () => ({ data: [], isPending: false, refetch: vi.fn() }),
  useCompletePlanRecitation: () => ({ mutate: vi.fn(), isPending: false }),
  useCreateAndGradeRecitation: (_sid: string, onSuccess: (d: RecitationPublic) => void) => {
    gradeSuccess = onSuccess;
    return { mutate: gradeMutate, isPending: false };
  },
  useCreatePlannedTarget: () => ({ mutate: vi.fn(), isPending: false }),
}));

// Radix Select only mounts its items while open; these stand-ins render the
// same structure (groups, labels, items) inline.
vi.mock("@/components/ui/select", async () => {
  const React = await import("react");
  const Ctx = React.createContext<{ value: string; onValueChange: (v: string) => void } | null>(null);
  return {
    FormSelect: ({
      value,
      onValueChange,
      options,
      "aria-label": ariaLabel,
    }: {
      value: string;
      onValueChange: (v: string) => void;
      options: { value: string; label: string }[];
      "aria-label"?: string;
    }) => (
      <select data-testid="plain-surah-select" aria-label={ariaLabel} value={value} onChange={(e) => onValueChange(e.target.value)}>
        {options.map((o) => (
          <option key={o.value} value={o.value}>
            {o.label}
          </option>
        ))}
      </select>
    ),
    Select: ({ value, onValueChange, children }: { value: string; onValueChange: (v: string) => void; children: ReactNode }) => (
      <Ctx.Provider value={{ value, onValueChange }}>
        <div data-testid="pinned-surah-select" data-value={value}>
          {children}
        </div>
      </Ctx.Provider>
    ),
    SelectTrigger: ({ children }: { children: ReactNode }) => <div data-testid="trigger">{children}</div>,
    SelectValue: ({ children }: { children: ReactNode }) => <span>{children}</span>,
    SelectContent: ({ children }: { children: ReactNode }) => <div>{children}</div>,
    SelectGroup: ({ children }: { children: ReactNode }) => <div role="group">{children}</div>,
    SelectLabel: ({ children }: { children: ReactNode }) => <div data-testid="group-label">{children}</div>,
    SelectSeparator: () => <hr />,
    SelectItem: ({ value, children }: { value: string; children: ReactNode }) => {
      const ctx = React.useContext(Ctx);
      return (
        <div role="option" aria-selected={ctx?.value === value} data-value={value} onClick={() => ctx?.onValueChange(value)}>
          {children}
        </div>
      );
    },
  };
});

const reciter = { userId: "s1", name: "مريم" } as unknown as SessionParticipant;

const base = {
  activeReciter: reciter,
  currentAyah: null,
  highlightRange: null,
  sessionId: "sess1",
  roomId: "r1",
  riwaya: "hafs",
  locale: "ar",
  onGradeSubmitted: () => {},
};

/** The line «<سورة> · range: a–b» above the grade buttons. */
function rangeLine() {
  return screen.getByText(/liveSession\.ayahRange/);
}

beforeEach(() => {
  gradeMutate.mockReset();
  gradeSuccess = null;
});

describe("GradingPanel: the مقرر's سورة (AF-049)", () => {
  it("falls back to سورة الملك (not الفاتحة), pinned first, and grades it", () => {
    render(<GradingPanel {...base} courseSurah={67} />);
    expect(rangeLine()).toHaveTextContent("المُلك");
    expect(rangeLine()).toHaveTextContent("1–1");

    const select = screen.getByTestId("pinned-surah-select");
    const groups = within(select).getAllByRole("group");
    expect(within(groups[0]).getByTestId("group-label")).toHaveTextContent("recitations.courseSurah");
    expect(within(groups[0]).getByRole("option")).toHaveAttribute("aria-selected", "true");
    expect(within(groups[0]).getByRole("option")).toHaveTextContent("recitations.courseSurahMark");
    expect(within(groups[1]).getByTestId("group-label")).toHaveTextContent("recitations.allSurahs");
    const all = within(groups[1]).getAllByRole("option");
    expect(all).toHaveLength(114);
    expect(all[66]).toHaveAttribute("data-value", "all:67");

    fireEvent.click(screen.getByRole("button", { name: "recitations.excellent" }));
    expect(gradeMutate).toHaveBeenCalledWith(expect.objectContaining({ surah: 67, ayah_start: 1, ayah_end: 1 }));
  });

  it("without a سورة: سورة 1 and the same plain select as before", () => {
    render(<GradingPanel {...base} />);
    expect(rangeLine()).toHaveTextContent("الفَاتِحة");
    expect(screen.queryByTestId("pinned-surah-select")).toBeNull();
    expect(screen.getByTestId("plain-surah-select")).toHaveValue("1");
    expect(screen.getByTestId("plain-surah-select")).toHaveAccessibleName("recitations.selectSurah");
  });

  it("a highlighted range still wins; another سورة gets the quiet line and the way back", () => {
    render(<GradingPanel {...base} courseSurah={67} highlightRange={{ surah: 2, ayahStart: 5, ayahEnd: 7 }} />);
    expect(rangeLine()).toHaveTextContent("5–7");
    expect(screen.getByTestId("pinned-surah-select")).toHaveAttribute("data-value", "2");
    fireEvent.click(screen.getByRole("button", { name: "recitations.backToCourseSurah" }));
    expect(screen.getByTestId("pinned-surah-select")).toHaveAttribute("data-value", "67");
    expect(rangeLine()).toHaveTextContent("المُلك");
    expect(screen.queryByRole("button", { name: "recitations.backToCourseSurah" })).toBeNull();
  });

  it("the current آية still wins over the مقرر's سورة", () => {
    render(<GradingPanel {...base} courseSurah={67} currentAyah={{ surah: 36, ayah: 4 }} />);
    expect(screen.getByTestId("pinned-surah-select")).toHaveAttribute("data-value", "36");
  });

  it("picking the pinned copy in «كل السور» selects the سورة", () => {
    render(<GradingPanel {...base} courseSurah={67} highlightRange={{ surah: 2, ayahStart: 1, ayahEnd: 1 }} />);
    const groups = within(screen.getByTestId("pinned-surah-select")).getAllByRole("group");
    fireEvent.click(within(groups[1]).getAllByRole("option")[66]);
    expect(screen.getByTestId("pinned-surah-select")).toHaveAttribute("data-value", "67");
  });

  it("completing a plan keeps the plan's own سورة", () => {
    const plan = { id: "p1", student_id: "s1", student_name: "مريم", surah: 36, ayah_start: 1, ayah_end: 12 } as RecitationPublic;
    render(
      <GradingPanel
        {...base}
        courseSurah={67}
        gradingMode="completePlan"
        planToComplete={plan}
        highlightRange={{ surah: 36, ayahStart: 1, ayahEnd: 12 }}
        currentAyah={{ surah: 36, ayah: 1 }}
      />,
    );
    expect(rangeLine()).toHaveTextContent("1–12");
    expect(rangeLine()).not.toHaveTextContent("المُلك");
    expect(screen.queryByRole("button", { name: "recitations.backToCourseSurah" })).toBeNull();
  });

  it("«الهدف القادم» continues after the graded range and pins the مقرر's سورة", () => {
    render(<GradingPanel {...base} courseSurah={67} />);
    fireEvent.click(screen.getByRole("button", { name: "recitations.good" }));
    expect(gradeSuccess).not.toBeNull();
    // The server answer of the grade (another سورة was recited): الكهف 1-3.
    act(() => {
      void gradeSuccess!({ id: "r9", student_id: "s1", surah: 18, ayah_start: 1, ayah_end: 3, grade: "good" } as RecitationPublic);
    });
    fireEvent.click(screen.getByRole("button", { name: "memory.setTarget" }));
    const selects = screen.getAllByTestId("pinned-surah-select");
    expect(selects).toHaveLength(2);
    const target = selects[1];
    // As before: the target continues after the graded range…
    expect(target).toHaveAttribute("data-value", "18");
    // …with the مقرر's سورة pinned first and the way back offered.
    expect(within(target).getAllByRole("group")[0]).toHaveTextContent("recitations.courseSurah");
    fireEvent.click(screen.getByRole("button", { name: "recitations.backToCourseSurah" }));
    expect(screen.getAllByTestId("pinned-surah-select")[1]).toHaveAttribute("data-value", "67");
  });
});
