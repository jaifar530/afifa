// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W3 (T1): the shared سورة picker. Without `pinned` it renders exactly
// as before AF-049: the snapshot below was taken from the picker as it was at
// d1d0cbc, before the `pinned` prop existed.

import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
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
