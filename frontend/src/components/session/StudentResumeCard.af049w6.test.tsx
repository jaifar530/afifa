// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W6 (S2): the live page's resume card (when she gives a student the
// turn) adds her furthest آية in the series' مقرر's سورة beside the last stop.

import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import type { StudentMemoryRow } from "../../data/rooms";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { StudentResumeCard } from "./StudentResumeCard";

const memory = (over: Partial<StudentMemoryRow>): StudentMemoryRow => ({
  student_id: "st-1",
  student_name: "Sara",
  last_stop: { surah: 1, ayah_end: 7, at: "2027-02-10T00:00:00Z" },
  recurring_error: null,
  next_target: null,
  ...over,
});

function draw(m: StudentMemoryRow) {
  return render(<StudentResumeCard memory={m} locale="ar" onDismiss={() => {}} />);
}

describe("StudentResumeCard, the furthest آية (AF-049 S2)", () => {
  it("«التقدّم في السورة: الآية 12 من 30» after the last stop (here in another سورة)", () => {
    draw(memory({ surah_furthest_ayah: 12, surah_ayahs_total: 30 }));
    const line = screen.getByTestId("resume-surah-progress");
    expect(line).toHaveTextContent("recitations.surahProgressLine 12 | 30");
    expect(line.previousElementSibling).toHaveTextContent("memory.lastStop");
  });

  it("seated with nothing counted: «لم تبدأ بعد»", () => {
    draw(memory({ surah_furthest_ayah: null, surah_ayahs_total: 30 }));
    expect(screen.getByTestId("resume-surah-progress")).toHaveTextContent("recitations.surahProgressNotStarted");
  });

  it("a free حلقة or a مقرر with no سورة (null total), or an older server: no line, the card as before", () => {
    const { unmount } = draw(memory({ surah_furthest_ayah: null, surah_ayahs_total: null }));
    expect(screen.queryByTestId("resume-surah-progress")).toBeNull();
    expect(screen.getByText(/memory.lastStop/)).toBeInTheDocument();
    unmount();
    draw(memory({}));
    expect(screen.queryByTestId("resume-surah-progress")).toBeNull();
  });

  it("still hidden with no history at all (the total alone does not show the card)", () => {
    const { container } = draw(memory({ last_stop: null, surah_furthest_ayah: null, surah_ayahs_total: 30 }));
    expect(container).toBeEmptyDOMElement();
  });
});
