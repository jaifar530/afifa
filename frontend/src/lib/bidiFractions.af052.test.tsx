// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-052 fix 3: every "N / M" figure on an Arabic page is an LTR isolate, so
// the bidi algorithm cannot show «30 / 24» for 24 of 30. Markup: <bdi
// dir="ltr"> (isolating by default in browsers); SVG text: direction="ltr"
// and unicode-bidi isolate; Arabic strings: U+2066 (LRI) … U+2069 (PDI)
// around the pair. jsdom cannot lay out bidi text, so these tests pin the
// markup and the characters; only a browser confirms the visual order.

import { describe, expect, it, vi } from "vitest";
import { render } from "@testing-library/react";
import ar from "../i18n/locales/ar.json";
import { SurahProgressRing } from "../components/recitations/SurahProgressRing";
import { EnrolledStudentsList } from "../components/enrollment/EnrolledStudentsList";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (k: string) => k, i18n: { language: "ar" } }),
}));

const LRI = "\u2066";
const PDI = "\u2069";

describe("N / M figures are LTR isolates (AF-052 fix 3)", () => {
  it("the 114 ring's SVG text", () => {
    const { container } = render(<SurahProgressRing covered={24} total={30} />);
    const text = container.querySelector("text")!;
    expect(text).toHaveAttribute("direction", "ltr");
    expect(text).toHaveAttribute("unicode-bidi", "isolate");
    expect(text.textContent).toBe("24/30");
  });

  it("the enrolled count of a حلقة", () => {
    const { container } = render(
      <EnrolledStudentsList enrollments={[]} maxStudents={10} canManage={false} onRemove={() => {}} />,
    );
    const bdi = container.querySelector("bdi");
    expect(bdi).not.toBeNull();
    expect(bdi).toHaveAttribute("dir", "ltr");
    expect(bdi!.textContent).toBe("0/10");
  });

  it("the Arabic strings with a slash between two figures wrap the pair in LRI … PDI", () => {
    const flat: [string, string][] = [];
    const walk = (o: unknown, path: string) => {
      if (typeof o === "string") flat.push([path, o]);
      else if (o && typeof o === "object") for (const [k, v] of Object.entries(o)) walk(v, path ? `${path}.${k}` : k);
    };
    walk(ar, "");
    const pairs = flat.filter(([, v]) => /\}\}\s*\/\s*\{\{/.test(v));
    expect(pairs.map(([k]) => k).sort()).toEqual(
      [
        "changeRequests.chars",
        "demo.tour.progress",
        "mushaf.miniViewerPage",
        "share.stats",
        "liveSession.tour.progress",
        "rooms.enrolledFraction",
        "enrollment.headerCount",
      ].sort(),
    );
    const isolated = /⁦\{\{\w+\}\}\s*\/\s*\{\{\w+\}\}⁩/;
    for (const [k, v] of pairs) expect(v, k).toMatch(isolated);
    expect((ar as { mushaf: { miniViewerPage: string } }).mushaf.miniViewerPage).toBe(`صفحة ${LRI}{{page}} / {{total}}${PDI}`);
  });
});
