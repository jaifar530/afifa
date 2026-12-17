// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W4 (ST4, D13): «خارج المقرر» on her rows of another سورة in her
// مقرر's series; nothing else changes, and without `courseRows` the list is
// as before.

import { beforeAll, describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import i18n from "../../i18n";
import { RecentRecitationsList } from "./RecentRecitationsList";
import { courseRowsOf } from "../../lib/courseFocus";
import { focusNoSurah, focusPartly } from "../../test/courseFocusFixture";
import type { RecitationPublic } from "../../types";

vi.mock("./AyahRangeAudioButton", () => ({ AyahRangeAudioButton: () => <span data-testid="audio" /> }));

beforeAll(async () => {
  await i18n.changeLanguage("ar");
});

const row = (id: string, room_id: string | null, surah: number): RecitationPublic => ({
  id,
  student_id: "student-1",
  student_name: "طالبة",
  room_id,
  room_name: room_id,
  session_id: null,
  surah,
  ayah_start: 1,
  ayah_end: 3,
  grade: "good",
  teacher_notes: null,
  teacher_id: "t1",
  teacher_name: "أميرة",
  recording_path: null,
  created_at: "2026-12-01T12:00:00Z",
  riwaya: "hafs",
  turn_type: "dars",
  pages_count: null,
  star_rating: null,
  order_index: 0,
  plan_status: null,
});

const items = [row("a", "r1", 67), row("b", "r1", 18), row("c", "free", 18), row("d", null, 2)];

describe("RecentRecitationsList and «خارج المقرر»", () => {
  it("marks only the row of another سورة in her series", () => {
    render(<RecentRecitationsList items={items} courseRows={courseRowsOf(focusPartly())} />);
    const marks = screen.getAllByTestId("outside-course-mark");
    expect(marks).toHaveLength(1);
    expect(marks[0]).toHaveTextContent("خارج المقرر");
    const li = marks[0].closest("li") as HTMLElement;
    expect(within(li).getByText(/الكَهف/)).toBeInTheDocument();
  });

  it("marks rows in the clickable variant too", () => {
    render(<RecentRecitationsList items={items} onItemClick={() => {}} courseRows={courseRowsOf(focusPartly())} />);
    expect(screen.getAllByTestId("outside-course-mark")).toHaveLength(1);
  });

  it("no focus, or a مقرر with no سورة: the list as before", () => {
    const plain = render(<RecentRecitationsList items={items} />);
    const html = plain.container.innerHTML;
    plain.unmount();
    for (const courseRows of [null, courseRowsOf(null), courseRowsOf(focusNoSurah())]) {
      const r = render(<RecentRecitationsList items={items} courseRows={courseRows} />);
      expect(r.container.innerHTML).toBe(html);
      r.unmount();
    }
  });
});
