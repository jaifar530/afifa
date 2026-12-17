// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W3 (T1): the shared سورة picker. Without `pinned` it renders exactly
// as before AF-049: the snapshot below was taken from the picker as it was at
// d1d0cbc, before the `pinned` prop existed.

import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { SurahPicker } from "./SurahPicker";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && Object.keys(opts).length > 0 ? `${key}:${JSON.stringify(opts)}` : key,
    i18n: { language: "ar" },
  }),
}));

function openPicker() {
  fireEvent.click(screen.getByRole("button", { expanded: false }));
}

describe("SurahPicker without pinned (as before AF-049)", () => {
  it("renders the trigger and the open list exactly as before", () => {
    const { container } = render(<SurahPicker value={1} onChange={() => {}} riwaya="hafs" />);
    expect(container.innerHTML).toMatchSnapshot("closed");
    openPicker();
    expect(container.innerHTML).toMatchSnapshot("open");
  });

  it("renders the filter variant (all surahs row) exactly as before", () => {
    const { container } = render(<SurahPicker value={null} onChange={() => {}} riwaya="hafs" allowClear />);
    openPicker();
    expect(container.innerHTML).toMatchSnapshot("open-allowClear");
  });

  it("lists the 114 سور in order with no group label", () => {
    render(<SurahPicker value={1} onChange={() => {}} riwaya="hafs" />);
    openPicker();
    const options = screen.getAllByRole("option");
    expect(options).toHaveLength(114);
    expect(options[0]).toHaveTextContent(/^1\. /);
    expect(options[113]).toHaveTextContent(/^114\. /);
    expect(screen.queryByRole("group")).toBeNull();
  });
});

describe("SurahPicker with pinned (AF-049 T1)", () => {
  it("shows «سورة المقرر» first with the pinned سورة and its mark, then «كل السور» with all 114", () => {
    render(<SurahPicker value={67} onChange={() => {}} riwaya="hafs" pinned={67} />);
    openPicker();
    const groups = screen.getAllByRole("group");
    expect(groups).toHaveLength(2);
    expect(groups[0]).toHaveAccessibleName("recitations.courseSurah");
    expect(groups[1]).toHaveAccessibleName("recitations.allSurahs");

    const pinnedRows = within(groups[0]).getAllByRole("option");
    expect(pinnedRows).toHaveLength(1);
    expect(pinnedRows[0]).toHaveTextContent(/^67\. /);
    expect(pinnedRows[0]).toHaveTextContent("recitations.courseSurahMark");
    expect(pinnedRows[0]).toHaveAttribute("aria-selected", "true");

    // The pinned سورة stays in the full list, in its place.
    const all = within(groups[1]).getAllByRole("option");
    expect(all).toHaveLength(114);
    expect(all[0]).toHaveTextContent(/^1\. /);
    expect(all[66]).toHaveTextContent(/^67\. /);
    expect(all[66]).toHaveTextContent("recitations.courseSurahMark");
    // The group labels are not options.
    expect(screen.getAllByRole("option")).toHaveLength(115);
  });

  it("marks the trigger when the pinned سورة is chosen", () => {
    render(<SurahPicker value={67} onChange={() => {}} riwaya="hafs" pinned={67} />);
    expect(screen.getByRole("button", { expanded: false })).toHaveTextContent("recitations.courseSurahMark");
  });

  it("still finds the pinned سورة by search (number and name), marked, in one list", () => {
    render(<SurahPicker value={1} onChange={() => {}} riwaya="hafs" pinned={67} />);
    openPicker();
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "mulk" } });
    expect(screen.queryByRole("group")).toBeNull();
    const hits = screen.getAllByRole("option").filter((o) => /^67\. /.test(o.textContent ?? ""));
    expect(hits).toHaveLength(1);
    expect(hits[0]).toHaveTextContent("recitations.courseSurahMark");

    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "67" } });
    expect(screen.getAllByRole("option").some((o) => /^67\. /.test(o.textContent ?? ""))).toBe(true);
  });

  it("chooses the pinned سورة from its row", () => {
    const onChange = vi.fn();
    render(<SurahPicker value={1} onChange={onChange} riwaya="hafs" pinned={67} />);
    openPicker();
    const [pinnedGroup] = screen.getAllByRole("group");
    fireEvent.click(within(pinnedGroup).getByRole("option"));
    expect(onChange).toHaveBeenCalledWith(67);
  });

  it("says quietly when another سورة is chosen, and offers the way back", () => {
    const onChange = vi.fn();
    render(<SurahPicker value={2} onChange={onChange} riwaya="hafs" pinned={67} />);
    expect(
      screen.getByText(`recitations.outsideCourse:${JSON.stringify({ surah: "المُلك" })}`),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "recitations.backToCourseSurah" }));
    expect(onChange).toHaveBeenCalledWith(67);
  });

  it("has no line while the pinned سورة is chosen", () => {
    render(<SurahPicker value={67} onChange={() => {}} riwaya="hafs" pinned={67} />);
    expect(screen.queryByRole("button", { name: "recitations.backToCourseSurah" })).toBeNull();
    expect(screen.queryByText(/recitations\.outsideCourse/)).toBeNull();
  });

  it("treats a null or broken pinned value as no pinned (the list as before)", () => {
    for (const pinned of [null, undefined, 0, 115]) {
      const { container, unmount } = render(
        <SurahPicker value={2} onChange={() => {}} riwaya="hafs" pinned={pinned} />,
      );
      fireEvent.click(within(container).getByRole("button", { expanded: false }));
      expect(within(container).queryByRole("group")).toBeNull();
      expect(within(container).getAllByRole("option")).toHaveLength(114);
      expect(within(container).queryByText(/recitations\.outsideCourse/)).toBeNull();
      expect(container.textContent).not.toContain("recitations.courseSurahMark");
      unmount();
    }
  });
});

describe("SurahPicker placeholder and focus (AF-049 fix 1, F2)", () => {
  it("shows the placeholder in the trigger while nothing is chosen", () => {
    render(<SurahPicker value={null} onChange={() => {}} riwaya="hafs" placeholder="اختاري السورة" />);
    const trigger = screen.getByRole("button", { expanded: false });
    expect(trigger).toHaveTextContent("اختاري السورة");
    expect(screen.getByTestId("surah-picker-placeholder")).toHaveClass("text-[var(--color-text-muted)]");
  });

  it("shows the chosen سورة, not the placeholder, once one is chosen", () => {
    render(<SurahPicker value={67} onChange={() => {}} riwaya="hafs" placeholder="اختاري السورة" />);
    const trigger = screen.getByRole("button", { expanded: false });
    expect(trigger).toHaveTextContent(/^67\. /);
    expect(trigger).not.toHaveTextContent("اختاري السورة");
    expect(screen.queryByTestId("surah-picker-placeholder")).toBeNull();
  });

  it("keeps «كل السور» in the filter variant (allowClear wins over the placeholder)", () => {
    render(<SurahPicker value={null} onChange={() => {}} riwaya="hafs" allowClear placeholder="اختاري السورة" />);
    expect(screen.getByRole("button", { expanded: false })).toHaveTextContent("recitations.allSurahs");
    expect(screen.queryByTestId("surah-picker-placeholder")).toBeNull();
  });

  it("without the prop the trigger stays empty while nothing is chosen", () => {
    render(<SurahPicker value={null} onChange={() => {}} riwaya="hafs" />);
    expect(screen.getByRole("button", { expanded: false }).textContent).toBe("");
    expect(screen.queryByTestId("surah-picker-placeholder")).toBeNull();
  });

  it("puts the focus in the search box when the list opens", () => {
    render(<SurahPicker value={null} onChange={() => {}} riwaya="hafs" placeholder="اختاري السورة" />);
    openPicker();
    expect(screen.getByRole("searchbox")).toHaveFocus();
  });

  it("does so without the prop too, and again on a second opening", () => {
    render(<SurahPicker value={1} onChange={() => {}} riwaya="hafs" />);
    openPicker();
    expect(screen.getByRole("searchbox")).toHaveFocus();
    fireEvent.keyDown(screen.getByRole("searchbox"), { key: "Escape" });
    expect(screen.queryByRole("searchbox")).toBeNull();
    openPicker();
    expect(screen.getByRole("searchbox")).toHaveFocus();
  });
});
