// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030 (plan 6.2, 6.3): the sheet shows the openings of the join link per
// student, the reworded Meet banner, the note for a switched حلقة and the
// openings log.

import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "../../i18n";
import type { AttendanceSheet } from "../../data/attendance";

let sheet: AttendanceSheet;
const get = vi.fn(async (url: string) => {
  if (url.endsWith("/join-hits")) {
    return {
      data: [
        { user_id: "1", name: "Student 1", relation: "student", mode: "google_meet", outcome: "enter", hit_at: "2030-02-02T14:02:00Z" },
        { user_id: "3", name: "Student 3", relation: "student", mode: "google_meet", outcome: "not_open", hit_at: "2030-02-02T13:00:00Z" },
      ],
    };
  }
  return { data: sheet };
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url), put: vi.fn(), post: vi.fn() },
  userFacingApiError: () => "generic error",
}));

import { AttendanceSheetPanel, evidence } from "./AttendanceSheetPanel";

type Row = AttendanceSheet["rows"][number];

function row(id: string, over: Partial<Row> = {}): Row {
  return {
    student_id: id,
    student_name: `S${id}`,
    student_full_name: `Student ${id}`,
    status: null,
    proposed: null,
    attendance_note: null,
    joined_at: null,
    left_at: null,
    join_clicks: 0,
    attendance_source: null,
    marked_by_name: null,
    marked_at: null,
    ...over,
  };
}

function base(over: Partial<AttendanceSheet> = {}): AttendanceSheet {
  return {
    session_id: "sess-1",
    room_id: "room-1",
    room_name: "Series A",
    teacher_id: "t1",
    teacher_name: "T1",
    title: null,
    sequence_no: 3,
    scheduled_at: "2030-02-02T14:00:00Z",
    duration_minutes: 60,
    session_status: "completed",
    timezone: "Asia/Muscat",
    kind: "meet",
    course_id: "c1",
    late_after_minutes: 10,
    tracked: true,
    due: true,
    due_at: "2030-02-02T15:00:00Z",
    notice_at: "2030-02-03T04:00:00Z",
    state: "open",
    confirmed_at: null,
    confirmed_by_name: null,
    not_held_reason: null,
    reminder_sent_at: null,
    supervisor_told_at: null,
    editor: "teacher",
    can_edit: true,
    refusal: null,
    edit_until: null,
    can_confirm_now: true,
    rows: [
      row("1", { proposed: "present", link_openings: 2, first_link_opening_at: "2030-02-02T14:02:00Z", joined_at: "2030-02-02T14:02:00Z", attendance_source: "meet_click" }),
      row("2", { proposed: "late", link_openings: 1, first_link_opening_at: "2030-02-02T14:25:00Z" }),
      row("3", { proposed: "absent", link_openings: 0, first_link_opening_at: null }),
    ],
    ...over,
  };
}

const t = (key: string, opts?: Record<string, unknown>) => (opts ? `${key}(${Object.values(opts).join("|")})` : key);

function renderPanel() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <AttendanceSheetPanel sessionId="sess-1" />
    </QueryClientProvider>,
  );
}

beforeAll(async () => {
  await i18n.changeLanguage("ar");
});

beforeEach(() => {
  sheet = base();
  get.mockClear();
});

describe("evidence per student", () => {
  it("Meet: openings and the first one, or none", () => {
    const s = base();
    expect(evidence(t, s, s.rows[0]!, "en")).toMatch(/^attendance\.evidence\.opened\(2\|/);
    expect(evidence(t, s, s.rows[2]!, "en")).toBe("attendance.evidence.notOpened");
  });

  it("Meet on an older server: the clicks", () => {
    const s = base();
    expect(evidence(t, s, row("9", { join_clicks: 1 }), "en")).toBe("attendance.evidence.clicked");
    expect(evidence(t, s, row("9"), "en")).toBe("attendance.evidence.notClicked");
  });

  it("a switched حلقة: the room and then the link", () => {
    const s = base({ venue_switched_at: "2030-02-02T14:20:00Z" });
    const r = row("4", {
      joined_at: "2030-02-02T14:01:00Z",
      attendance_source: "livekit",
      link_openings: 1,
      first_link_opening_at: "2030-02-02T14:25:00Z",
    });
    const text = evidence(t, s, r, "en")!;
    expect(text).toMatch(/^attendance\.evidence\.inRoom\(/);
    expect(text).toContain(" · attendance.evidence.opened(1|");
  });

  it("Afifa room: entry time, plus openings when there are any", () => {
    const s = base({ kind: "live" });
    expect(evidence(t, s, row("5", { joined_at: "2030-02-02T14:01:00Z" }), "en")).toMatch(/^attendance\.evidence\.joinedAt\(/);
    expect(
      evidence(t, s, row("5", { joined_at: "2030-02-02T14:01:00Z", link_openings: 1, first_link_opening_at: "2030-02-02T14:00:00Z" }), "en"),
    ).toContain("attendance.evidence.opened(1|");
    expect(evidence(t, s, row("6"), "en")).toBe("attendance.evidence.notJoined");
  });

  it("switched back from Meet: a Meet opening is not a room entry", () => {
    const s = base({ kind: "live", venue_switched_at: "2030-02-02T14:20:00Z" });
    const text = evidence(t, s, row("7", { joined_at: "2030-02-02T14:03:00Z", attendance_source: "meet_click" }), "en")!;
    expect(text).toMatch(/^attendance\.evidence\.meetOpenedAt\(/);
    expect(text).not.toContain("inRoom");
  });
});

describe("Meet sheet", () => {
  it("shows the reworded banner, the late rule and the openings", async () => {
    renderPanel();
    const banner = await screen.findByTestId("attendance-meet-proposal");
    expect(banner).toHaveTextContent(
      "الاقتراح مبني على فتح رابط الانضمام لا على الحضور الفعلي في Google Meet. راجعيه قبل الاعتماد.",
    );
    expect(screen.getByText(/من فتحته خلال 10 دقائق من البداية حاضرة/)).toBeInTheDocument();
    expect(within(screen.getByTestId("attendance-row-1")).getByText(/فتحت الرابط 2 مرة، أولها/)).toBeInTheDocument();
    expect(within(screen.getByTestId("attendance-row-3")).getByText("لم تفتح الرابط")).toBeInTheDocument();
    expect(screen.queryByTestId("attendance-switched")).toBeNull();
  });

  it("notes a switched حلقة", async () => {
    sheet = base({ venue_switched_at: "2030-02-02T14:20:00Z" });
    renderPanel();
    expect(await screen.findByTestId("attendance-switched")).toHaveTextContent("تحوّلت هذه الحلقة إلى Google Meet");
  });

  it("notes a حلقة switched back to the Afifa room as such", async () => {
    sheet = base({ kind: "live", venue_switched_at: "2030-02-02T14:20:00Z" });
    renderPanel();
    const note = await screen.findByTestId("attendance-switched");
    expect(note).toHaveTextContent("تحوّلت هذه الحلقة إلى غرفة عفيفة");
    expect(note).not.toHaveTextContent("Google Meet");
  });

  it("reads the openings log only when it is opened", async () => {
    renderPanel();
    const log = await screen.findByTestId("attendance-join-hits");
    expect(get.mock.calls.some(([url]) => String(url).endsWith("/join-hits"))).toBe(false);
    const details = log as HTMLDetailsElement;
    details.open = true;
    fireEvent(details, new Event("toggle"));
    // Name and time are isolated (U+2068 … U+2069) so an Arabic name keeps an English line in order.
    await waitFor(() =>
      expect(within(log).getByText(/^\u2068Student 1\u2069 · \u2068.*\u2069 · Google Meet$/)).toBeInTheDocument(),
    );
    expect(within(log).getByText(/Student 3\u2069 · .* · لم يُفتح الدخول بعد/)).toBeInTheDocument();
  });
});
