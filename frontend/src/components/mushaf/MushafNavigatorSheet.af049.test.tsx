// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W3 (T2): the live jump sheet starts its سورة tab with a row
// «سورة المقرر: …» when the حلقة has a سورة; it goes to the first page of
// that سورة. A free حلقة has no such row.

import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { MushafNavigatorSheet } from "./MushafNavigatorSheet";
import { getPageForSurahStart } from "../../lib/quranService";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && Object.keys(opts).length > 0 ? `${key}:${JSON.stringify(opts)}` : key,
    i18n: { language: "ar" },
  }),
}));

const ROW = `mushaf.navigator.courseSurah:${JSON.stringify({ surah: "المُلك" })}`;

function renderSheet(props: Partial<Parameters<typeof MushafNavigatorSheet>[0]> = {}) {
  const onNavigateToPage = vi.fn();
  const onOpenChange = vi.fn();
  render(
    <MushafNavigatorSheet
      open
      onOpenChange={onOpenChange}
      riwaya="hafs"
      page={1}
      totalPages={604}
      canNavigate
      onNavigateToPage={onNavigateToPage}
      {...props}
    />,
  );
  return { onNavigateToPage, onOpenChange };
}

describe("MushafNavigatorSheet: the مقرر's سورة row (AF-049)", () => {
  it("starts the سورة tab with «سورة المقرر: الملك», before the list of 114", () => {
    renderSheet({ courseSurah: 67 });
    const row = screen.getByRole("button", { name: ROW });
    const firstSurah = screen.getAllByRole("button").find((b) => /^1 /.test(b.textContent ?? ""))!;
    // The row comes before الفاتحة in the document.
    expect(row.compareDocumentPosition(firstSurah) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });

  it("goes to the first page of the سورة and closes", () => {
    const { onNavigateToPage, onOpenChange } = renderSheet({ courseSurah: 67 });
    fireEvent.click(screen.getByRole("button", { name: ROW }));
    expect(onNavigateToPage).toHaveBeenCalledWith(getPageForSurahStart(67, "hafs"));
    expect(onOpenChange).toHaveBeenCalledWith(false);
  });

  it("is disabled for a student who follows (no navigation)", () => {
    renderSheet({ courseSurah: 67, canNavigate: false });
    expect(screen.getByRole("button", { name: ROW })).toBeDisabled();
  });

  it("has no such row in a free حلقة", () => {
    renderSheet({ courseSurah: null });
    expect(screen.queryByText(/mushaf\.navigator\.courseSurah/)).toBeNull();
  });

  it("hides the row while she searches", () => {
    renderSheet({ courseSurah: 67 });
    fireEvent.change(screen.getByRole("searchbox"), { target: { value: "بقرة" } });
    expect(screen.queryByText(/mushaf\.navigator\.courseSurah/)).toBeNull();
  });
});
