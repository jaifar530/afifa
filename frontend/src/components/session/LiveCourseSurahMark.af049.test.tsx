// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W3 (T4): the مقرر سورة in the live chrome. A mark «المقرر: سورة …»;
// for the أميرة, while the page is outside the سورة, the button «العودة إلى
// سورة المقرر». A free حلقة keeps the mobile top bar exactly as before.

import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { LiveCourseSurahMark, LiveSessionMobileTopBar } from "./LiveSessionMobileChrome";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && Object.keys(opts).length > 0 ? `${key}:${JSON.stringify(opts)}` : key,
    i18n: { language: "ar" },
  }),
}));

const topBar = { surahLabel: "المُلك", page: 562, juzN: 29, hizbN: 57, onOpenMenu: () => {} };

describe("LiveCourseSurahMark", () => {
  it("shows the mark, not a button, when there is nothing to go back to", () => {
    render(<LiveCourseSurahMark label="المقرر: سورة المُلك" variant="pill" />);
    expect(screen.getByText("المقرر: سورة المُلك")).toBeInTheDocument();
    expect(screen.queryByRole("button")).toBeNull();
  });

  it("becomes «العودة إلى سورة المقرر» for the أميرة outside the سورة", () => {
    const onBack = vi.fn();
    render(
      <LiveCourseSurahMark label="المقرر: سورة المُلك" backLabel="العودة إلى سورة المقرر" onBack={onBack} variant="pill" />,
    );
    fireEvent.click(screen.getByRole("button", { name: "العودة إلى سورة المقرر" }));
    expect(onBack).toHaveBeenCalledTimes(1);
  });
});

describe("LiveSessionMobileTopBar with the مقرر سورة", () => {
  it("adds the mark under the location line", () => {
    render(<LiveSessionMobileTopBar {...topBar} courseMark={{ label: "المقرر: سورة المُلك" }} />);
    expect(screen.getByText("المقرر: سورة المُلك")).toBeInTheDocument();
    expect(screen.getByTitle(/^المُلك · /)).toBeInTheDocument();
  });

  it("is exactly as before in a free حلقة", () => {
    const before = render(<LiveSessionMobileTopBar {...topBar} />).container.innerHTML;
    const withNull = render(<LiveSessionMobileTopBar {...topBar} courseMark={null} />).container.innerHTML;
    expect(withNull).toBe(before);
    expect(before).not.toContain("liveSession.courseSurah");
    expect(before).toContain('class="min-w-0 flex-1 truncate text-sm font-semibold text-[#2c5f7c]"');
  });
});
