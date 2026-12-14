// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-035 phase W2 (plan 5.9.5 - 5.9.8): the leftovers screen with the plan's
// example (15 students, 12 recognised, 2 unknown people in the meeting, 3 not
// accounted for → «بقيت 3 من 15»), the bottom sheet, the empty states, the
// lines of the full sheet and «أعيدي الجلب من Google».

import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { AxiosError, AxiosHeaders } from "axios";
import type { ReactNode } from "react";
import type { AttendanceSheet, MeetParticipant, MeetSheet, MeetStudent, SheetRow } from "../../data/attendance";

let sheet: AttendanceSheet;
/** What the next POST answers (the whole sheet, as the server does). */
let answer: AttendanceSheet | null = null;
let postError: unknown = null;
const get = vi.fn(async () => ({ data: sheet }));
type Write = (url: string, body: unknown) => Promise<{ data: AttendanceSheet }>;
const put = vi.fn<Write>(async () => ({ data: sheet }));
const post = vi.fn<Write>(async () => {
  if (postError) throw postError;
  return { data: answer ?? sheet };
});
vi.mock("../../lib/api", () => ({
  api: {
    get: () => get(),
    put: (url: string, body: unknown) => put(url, body),
    post: (url: string, body: unknown) => post(url, body),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts ? `${key} ${Object.values(opts).join(" | ")}` : key,
    i18n: { language: "ar" },
  }),
}));

import { AttendanceSheetPanel } from "./AttendanceSheetPanel";

const T0 = "2030-02-02T12:00:00Z"; // 16:00 in Muscat

function row(i: number, over: Partial<SheetRow> = {}): SheetRow {
  return {
    student_id: `s${i}`,
    student_name: `S${i}`,
    student_full_name: `Student ${i}`,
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

/** Student 1-12: written by Google; 13-15: not accounted for. */
function rows(): SheetRow[] {
  const out: SheetRow[] = [];
  for (let i = 1; i <= 12; i++) {
    out.push(
      row(i, {
        status: i === 12 ? "late" : "present",
        attendance_source: "google_meet_api",
        meet_first_joined_at: "2030-02-02T12:01:00Z",
        meet_last_left_at: "2030-02-02T12:58:00Z",
        present_seconds: 57 * 60,
        matched_by: "google_id",
      }),
    );
  }
  for (let i = 13; i <= 15; i++) out.push(row(i));
  return out;
}

const guest: MeetParticipant = {
  id: "p-guest",
  ids: ["p-guest", "p-guest-2"],
  kind: "anonymous",
  category: "guest",
  display_name: "أم ريم",
  first_joined_at: "2030-02-02T12:03:00Z",
  last_left_at: "2030-02-02T12:58:00Z",
  present_seconds: 55 * 60,
  suggestion: { student_id: "s13", name: "Student 13" },
  can_remember: false,
};
const fatma: MeetParticipant = {
  id: "p-fatma",
  kind: "signed_in",
  category: "unregistered",
  display_name: "Fatma A.",
  first_joined_at: "2030-02-02T12:01:00Z",
  last_left_at: "2030-02-02T12:59:00Z",
  present_seconds: 58 * 60,
  suggestion: null,
  can_remember: true,
};
const otherUser: MeetParticipant = {
  id: "p-other",
  kind: "signed_in",
  category: "other_user",
  display_name: "Huda",
  other_user_name: "Huda Salim",
  first_joined_at: "2030-02-02T12:05:00Z",
  last_left_at: "2030-02-02T12:30:00Z",
  present_seconds: 25 * 60,
  suggestion: null,
  can_remember: false,
};

function students(): MeetStudent[] {
  return [
    { student_id: "s13", name: "Student 13", reason: "not_seen", present_seconds: null, opened_link_at: "2030-02-02T11:58:00Z", proposed: "absent" },
    { student_id: "s14", name: "Student 14", reason: "not_seen", present_seconds: null, opened_link_at: null, proposed: "absent" },
    { student_id: "s15", name: "Student 15", reason: "short_stay", present_seconds: 12 * 60, opened_link_at: null, proposed: "absent" },
  ];
}

function meet(over: Partial<MeetSheet> = {}): MeetSheet {
  return {
    state: "read",
    next_try_at: null,
    read_at: "2030-02-02T13:05:00Z",
    records_expire_at: "2030-03-04T13:00:00Z",
    confirmed_how: null,
    held_seconds: 55 * 60,
    min_seconds: 27 * 60 + 30,
    summary: { recognised: 12, total: 15 },
    participants: [guest, fatma],
    students: students(),
    staff_visitors: [],
    unregistered_count: 0,
    teacher_recognised: true,
    can_refetch: true,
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
    scheduled_at: T0,
    duration_minutes: 60,
    session_status: "completed",
    timezone: "Asia/Muscat",
    kind: "meet",
    course_id: "c1",
    late_after_minutes: 10,
    tracked: true,
    due: true,
    due_at: "2030-02-02T14:00:00Z",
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
    rows: rows(),
    meet: meet(),
    ...over,
  };
}

function renderPanel(node: ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={qc}>{node}</QueryClientProvider>);
}

async function open() {
  renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
  return screen.findByTestId("meet-leftovers");
}

function radioIn(testId: string, status: string) {
  return within(screen.getByTestId(testId)).getByRole("radio", { name: `attendance.status.${status}` });
}

/** The sheet after Fatma's account was given to student 14. */
function afterAssign(): AttendanceSheet {
  const s = base();
  s.rows = s.rows.map((r) =>
    r.student_id === "s14"
      ? { ...r, status: "present", attendance_source: "google_meet_api", meet_first_joined_at: fatma.first_joined_at, meet_last_left_at: fatma.last_left_at, present_seconds: fatma.present_seconds }
      : r,
  );
  s.meet = meet({
    summary: { recognised: 13, total: 15 },
    participants: [guest],
    students: students().filter((x) => x.student_id !== "s14"),
  });
  return s;
}

describe("AF-035 leftovers screen", () => {
  beforeEach(() => {
    sheet = base();
    answer = null;
    postError = null;
    get.mockClear();
    put.mockClear();
    post.mockClear();
  });

  it("shows the plan's example: 12 of 15, «بقيت 3 من 15», two unknown cards, three students with «غائبة» chosen", async () => {
    const view = await open();
    expect(screen.getByTestId("meet-summary")).toHaveTextContent("att.meet.summary 12 | 15");
    expect(screen.getByTestId("meet-left")).toHaveTextContent("att.meet.left 3 | 15");
    expect(view).toHaveTextContent("att.meet.unknownHeading 2");
    expect(view).toHaveTextContent("att.meet.missingHeading 3");
    // The cards: the name she typed, the category line with times and minutes.
    const g = screen.getByTestId("meet-participant-p-guest");
    expect(g).toHaveTextContent("أم ريم");
    expect(g).toHaveTextContent("att.meet.guest");
    expect(g).toHaveTextContent("att.meet.times");
    expect(g).toHaveTextContent("| 55");
    expect(screen.getByTestId("meet-participant-p-fatma")).toHaveTextContent("att.meet.unregistered");
    // The hints: opened the link, never opened, stayed m of n (of the held time).
    expect(screen.getByTestId("meet-student-s13")).toHaveTextContent("att.meet.openedNotSeen");
    expect(screen.getByTestId("meet-student-s14")).toHaveTextContent("att.meet.neverOpened");
    expect(screen.getByTestId("meet-student-s15")).toHaveTextContent("att.meet.shortStay 12 | 55");
    for (const id of ["s13", "s14", "s15"]) {
      expect(radioIn(`meet-student-${id}`, "absent")).toHaveAttribute("aria-checked", "true");
    }
    // The four statuses of AF-024 stay available.
    expect(within(screen.getByTestId("meet-student-s13")).getAllByRole("radio")).toHaveLength(4);
    expect(screen.getByTestId("meet-confirm")).toHaveTextContent("att.meet.confirm");
    expect(screen.getByTestId("meet-confirm")).not.toHaveTextContent("confirmNothingLeft");
    // The full sheet's rows are not on this view.
    expect(screen.queryByTestId("attendance-row-s1")).not.toBeInTheDocument();
  });

  it("opens the twelve names and times from the summary bar", async () => {
    await open();
    expect(screen.queryByTestId("meet-present-list")).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId("meet-summary"));
    const list = screen.getByTestId("meet-present-list");
    expect(within(list).getAllByRole("listitem")).toHaveLength(12);
    expect(list).toHaveTextContent("Student 1");
    expect(list).toHaveTextContent("att.meet.times");
  });

  it("«اختاري طالبة»: only the students not accounted for; one tap assigns, the counter drops to 2, the card goes, «تراجع» calls not-her", async () => {
    await open();
    fireEvent.click(within(screen.getByTestId("meet-participant-p-fatma")).getByText("att.meet.choose"));
    const chooser = await screen.findByTestId("meet-chooser");
    // Three names, not fifteen.
    expect(within(chooser).getAllByRole("button")).toHaveLength(3);
    expect(chooser).toHaveTextContent("Student 13");
    expect(chooser).not.toHaveTextContent("Student 1 ");
    // A signed-in account: the box is there, ticked.
    const box = within(screen.getByTestId("meet-remember")).getByRole("checkbox");
    expect(box).toBeChecked();
    expect(screen.getByTestId("meet-remember")).toHaveTextContent("att.meet.remember");

    answer = afterAssign();
    fireEvent.click(screen.getByTestId("meet-choose-s14"));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("sessions/sess-1/meet-attendance/assign", {
        participant_id: "p-fatma",
        student_id: "s14",
        remember: true,
      }),
    );
    await waitFor(() => expect(screen.getByTestId("meet-left")).toHaveTextContent("att.meet.left 2 | 15"));
    expect(screen.queryByTestId("meet-participant-p-fatma")).not.toBeInTheDocument();
    expect(screen.queryByTestId("meet-student-s14")).not.toBeInTheDocument();
    expect(screen.queryByTestId("meet-chooser")).not.toBeInTheDocument();
    expect(screen.getByTestId("meet-summary")).toHaveTextContent("att.meet.summary 13 | 15");

    // «تراجع» for a few seconds: it undoes through not-her for that student.
    answer = base();
    fireEvent.click(within(screen.getByTestId("meet-undo")).getByText("att.meet.undo"));
    await waitFor(() =>
      expect(post).toHaveBeenLastCalledWith("sessions/sess-1/meet-attendance/not-her", { student_id: "s14" }),
    );
    await waitFor(() => expect(screen.getByTestId("meet-left")).toHaveTextContent("att.meet.left 3 | 15"));
  });

  it("«تراجع» goes away after a few seconds", async () => {
    await open();
    vi.useFakeTimers();
    try {
      fireEvent.click(within(screen.getByTestId("meet-participant-p-fatma")).getByText("att.meet.choose"));
      answer = afterAssign();
      fireEvent.click(screen.getByTestId("meet-choose-s14"));
      await act(async () => {
        await vi.advanceTimersByTimeAsync(50);
      });
      expect(screen.getByTestId("meet-undo")).toBeInTheDocument();
      await act(async () => {
        await vi.advanceTimersByTimeAsync(8_100);
      });
      expect(screen.queryByTestId("meet-undo")).not.toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it("unticking the box assigns for this حلقة only", async () => {
    await open();
    fireEvent.click(within(screen.getByTestId("meet-participant-p-fatma")).getByText("att.meet.choose"));
    fireEvent.click(within(screen.getByTestId("meet-remember")).getByRole("checkbox"));
    fireEvent.click(screen.getByTestId("meet-choose-s15"));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("sessions/sess-1/meet-attendance/assign", {
        participant_id: "p-fatma",
        student_id: "s15",
        remember: false,
      }),
    );
  });

  it("no remember box for a guest nor for another Afifa user (row 5); both assign with remember false", async () => {
    sheet = base({ meet: meet({ participants: [guest, fatma, otherUser] }) });
    await open();
    expect(screen.getByTestId("meet-participant-p-other")).toHaveTextContent("att.meet.otherUser");
    expect(screen.getByTestId("meet-participant-p-other")).toHaveTextContent("Huda Salim");

    fireEvent.click(within(screen.getByTestId("meet-participant-p-guest")).getByText("att.meet.choose"));
    await screen.findByTestId("meet-chooser");
    expect(screen.queryByTestId("meet-remember")).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId("meet-choose-s13"));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("sessions/sess-1/meet-attendance/assign", {
        participant_id: "p-guest",
        student_id: "s13",
        remember: false,
      }),
    );
    await waitFor(() => expect(screen.queryByTestId("meet-chooser")).not.toBeInTheDocument());

    fireEvent.click(within(screen.getByTestId("meet-participant-p-other")).getByText("att.meet.choose"));
    await screen.findByTestId("meet-chooser");
    expect(screen.queryByTestId("meet-remember")).not.toBeInTheDocument();
  });

  it("«هذه أنا» comes first only when her own account was not recognised, for a signed-in account, and only for her", async () => {
    // Recognised: no «هذه أنا».
    await open();
    fireEvent.click(within(screen.getByTestId("meet-participant-p-fatma")).getByText("att.meet.choose"));
    await screen.findByTestId("meet-chooser");
    expect(screen.queryByTestId("meet-this-is-me")).not.toBeInTheDocument();
    cleanup();

    // Not recognised: first row of the sheet.
    sheet = base({ meet: meet({ teacher_recognised: false }) });
    await open();
    fireEvent.click(within(screen.getByTestId("meet-participant-p-fatma")).getByText("att.meet.choose"));
    const chooser = await screen.findByTestId("meet-chooser");
    const buttons = within(chooser).getAllByRole("button");
    expect(buttons[0]).toHaveTextContent("att.meet.thisIsMe");
    fireEvent.click(buttons[0]);
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("sessions/sess-1/meet-attendance/this-is-me", { participant_id: "p-fatma" }),
    );
  });

  it("«هذه أنا» is not offered for a guest card, nor to her مشرفة", async () => {
    sheet = base({ meet: meet({ teacher_recognised: false }) });
    await open();
    fireEvent.click(within(screen.getByTestId("meet-participant-p-guest")).getByText("att.meet.choose"));
    await screen.findByTestId("meet-chooser");
    expect(screen.queryByTestId("meet-this-is-me")).not.toBeInTheDocument();
    cleanup();

    sheet = base({ editor: "supervisor", meet: meet({ teacher_recognised: false }) });
    await open();
    fireEvent.click(within(screen.getByTestId("meet-participant-p-fatma")).getByText("att.meet.choose"));
    await screen.findByTestId("meet-chooser");
    expect(screen.queryByTestId("meet-this-is-me")).not.toBeInTheDocument();
  });

  it("«ربما: …» only when the server sends one fit; «نعم، هي» assigns her (remember only for a rememberable account)", async () => {
    await open();
    const g = screen.getByTestId("meet-participant-p-guest");
    expect(within(g).getByTestId("meet-suggestion")).toHaveTextContent("att.meet.maybe");
    expect(within(g).getByTestId("meet-suggestion")).toHaveTextContent("Student 13");
    expect(within(screen.getByTestId("meet-participant-p-fatma")).queryByTestId("meet-suggestion")).not.toBeInTheDocument();
    fireEvent.click(within(g).getByText("att.meet.yesHer"));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("sessions/sess-1/meet-attendance/assign", {
        participant_id: "p-guest",
        student_id: "s13",
        remember: false,
      }),
    );
  });

  it("«ليست من طالباتي» records the participant as not one of hers", async () => {
    await open();
    fireEvent.click(within(screen.getByTestId("meet-participant-p-fatma")).getByText("att.meet.notMine"));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("sessions/sess-1/meet-attendance/not-mine", { participant_id: "p-fatma" }),
    );
  });

  it("«اعتماد» is enabled with people left, and sends the remaining students with the status shown", async () => {
    await open();
    fireEvent.click(radioIn("meet-student-s14", "excused"));
    const confirm = screen.getByTestId("meet-confirm");
    expect(confirm).toBeEnabled();
    fireEvent.click(confirm);
    await waitFor(() => expect(put).toHaveBeenCalledTimes(1));
    expect(put).toHaveBeenCalledWith("sessions/sess-1/attendance-sheet", {
      rows: [
        { student_id: "s13", status: "absent" },
        { student_id: "s14", status: "excused" },
        { student_id: "s15", status: "absent" },
      ],
      confirm: true,
    });
  });

  it("reads «اعتماد (لا شيء متبقٍّ)» when nothing is left", async () => {
    const s = base();
    s.rows = s.rows.map((r) => (r.status === null ? { ...r, status: "absent" } : r));
    s.meet = meet({ participants: [], students: [], summary: { recognised: 12, total: 15 } });
    sheet = s;
    await open();
    expect(screen.getByTestId("meet-left")).toHaveTextContent("att.meet.left 0 | 15");
    expect(screen.getByTestId("meet-confirm")).toHaveTextContent("att.meet.confirmNothingLeft");
  });

  it("no «اعتماد» for a reader who may not write; staff visitors and the unregistered count show", async () => {
    sheet = base({
      can_edit: false,
      editor: null,
      meet: meet({ staff_visitors: [{ name: "Mona", kind: "supervisor" }], unregistered_count: 1 }),
    });
    await open();
    expect(screen.queryByTestId("meet-confirm")).not.toBeInTheDocument();
    expect(within(screen.getByTestId("meet-participant-p-fatma")).getByText("att.meet.choose").closest("button")).toBeDisabled();
    expect(screen.getByTestId("meet-footnotes")).toHaveTextContent("att.meet.staffVisitors");
    expect(screen.getByTestId("meet-footnotes")).toHaveTextContent("Mona");
    expect(screen.getByTestId("meet-footnotes")).toHaveTextContent("att.meet.unregisteredCount 1");
  });

  it("«كل الكشف ›» opens the full sheet and comes back", async () => {
    await open();
    fireEvent.click(screen.getByTestId("meet-full-sheet"));
    expect(screen.queryByTestId("meet-leftovers")).not.toBeInTheDocument();
    expect(screen.getByTestId("attendance-row-s1")).toBeInTheDocument();
    expect(screen.getByTestId("attendance-row-s15")).toBeInTheDocument();
    // Google's own list is read: AF-030's "a redirect proves a click" warning is not shown.
    expect(screen.queryByTestId("attendance-meet-proposal")).not.toBeInTheDocument();
    fireEvent.click(screen.getByTestId("meet-back-to-leftovers"));
    expect(screen.getByTestId("meet-leftovers")).toBeInTheDocument();
  });

  it("a pick survives «كل الكشف» and back; the full sheet starts a remaining student from «غائبة» too", async () => {
    await open();
    fireEvent.click(radioIn("meet-student-s14", "excused"));
    fireEvent.click(screen.getByTestId("meet-full-sheet"));
    const full = (id: string, st: string) =>
      within(screen.getByTestId(`attendance-row-${id}`)).getByRole("radio", { name: `attendance.status.${st}` });
    expect(full("s14", "excused")).toHaveAttribute("aria-checked", "true");
    // The row has no AF-024 proposal; the leftovers' proposal is used.
    expect(full("s13", "absent")).toHaveAttribute("aria-checked", "true");
    fireEvent.click(full("s15", "late"));
    fireEvent.click(screen.getByTestId("meet-back-to-leftovers"));
    expect(radioIn("meet-student-s14", "excused")).toHaveAttribute("aria-checked", "true");
    expect(radioIn("meet-student-s15", "late")).toHaveAttribute("aria-checked", "true");
    fireEvent.click(screen.getByTestId("meet-confirm"));
    await waitFor(() => expect(put).toHaveBeenCalledTimes(1));
    expect(put.mock.calls[0]![1]).toEqual({
      rows: [
        { student_id: "s13", status: "absent" },
        { student_id: "s14", status: "excused" },
        { student_id: "s15", status: "late" },
      ],
      confirm: true,
    });
  });

  it("is laid out for 360 px: no fixed widths or unbreakable rows", async () => {
    sheet = base({ meet: meet({ participants: [guest, fatma, otherUser] }) });
    const view = await open();
    const html = view.outerHTML;
    // The cards and the student rows wrap (the full-width «اعتماد» may keep one line).
    for (const section of Array.from(view.querySelectorAll("section"))) {
      expect(section.outerHTML).not.toMatch(/whitespace-nowrap/);
    }
    expect(html).not.toMatch(/\bw-\[\d{3,}px\]|\bmin-w-\[\d{3,}px\]|\bw-(96|80|72)\b/);
    expect(view.className).toContain("min-w-0");
    // Two buttons side by side share the card, and wrap their words.
    const buttons = within(screen.getByTestId("meet-participant-p-fatma")).getAllByRole("button");
    for (const b of buttons) expect(b.className).toContain("whitespace-normal");
    expect(buttons[0].parentElement?.className).toContain("grid-cols-2");
  });
});

describe("W4: a free حلقة on the leftovers screen (tracked: false)", () => {
  beforeEach(() => {
    put.mockClear();
    post.mockClear();
  });

  it("has no «اعتماد» and no «بعد بداية الحلقة» line, one quiet line instead; the row actions stay", async () => {
    sheet = base({ tracked: false, course_id: null, can_confirm_now: false, due: false });
    await open();
    expect(screen.queryByTestId("meet-confirm")).not.toBeInTheDocument();
    expect(screen.getByTestId("meet-leftovers")).not.toHaveTextContent("attendance.confirmAfterStart");
    expect(screen.getByTestId("meet-free-halaqa")).toHaveTextContent("attendance.freeHalaqa");
    const guestCard = screen.getByTestId("meet-participant-p-guest");
    expect(within(guestCard).getByText("att.meet.yesHer").closest("button")).toBeEnabled();
    const fatma = screen.getByTestId("meet-participant-p-fatma");
    expect(within(fatma).getByText("att.meet.choose").closest("button")).toBeEnabled();
    expect(within(fatma).getByText("att.meet.notMine").closest("button")).toBeEnabled();
    // Nothing picked: nothing to save.
    expect(screen.queryByTestId("meet-save")).not.toBeInTheDocument();
  });

  it("a pick for a remaining student is saved without confirming", async () => {
    sheet = base({ tracked: false, course_id: null, can_confirm_now: false, due: false });
    await open();
    fireEvent.click(radioIn("meet-student-s14", "excused"));
    fireEvent.click(screen.getByTestId("meet-save"));
    await waitFor(() => expect(put).toHaveBeenCalledTimes(1));
    expect(put).toHaveBeenCalledWith("sessions/sess-1/attendance-sheet", {
      rows: [{ student_id: "s14", status: "excused" }],
      confirm: false,
    });
  });

  it("a tracked حلقة keeps «اعتماد» and no free line", async () => {
    sheet = base();
    await open();
    expect(screen.getByTestId("meet-confirm")).toBeInTheDocument();
    expect(screen.queryByTestId("meet-free-halaqa")).not.toBeInTheDocument();
  });
});

describe("AF-035 sheet states and full-sheet lines", () => {
  beforeEach(() => {
    sheet = base();
    answer = null;
    postError = null;
    post.mockClear();
    put.mockClear();
  });

  it("waiting: «ننتظر قائمة الحضور من Google…» with the next try, and the sheet below", async () => {
    sheet = base({ meet: meet({ state: "waiting", next_try_at: "2030-02-02T13:35:00Z", participants: [], students: [] }) });
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    const line = await screen.findByTestId("meet-waiting");
    expect(line).toHaveTextContent("att.meet.waiting");
    expect(line).toHaveTextContent("att.meet.nextTry");
    expect(screen.queryByTestId("meet-leftovers")).not.toBeInTheDocument();
    expect(screen.getByTestId("attendance-row-s1")).toBeInTheDocument();
  });

  it("none: AF-030's sheet with «لم تصل قائمة من Google؛ هذا ما سجّله رابط عفيفة»", async () => {
    sheet = base({ meet: meet({ state: "none", participants: [], students: [], can_refetch: false }) });
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    expect(await screen.findByTestId("meet-none")).toHaveTextContent("att.meet.none");
    expect(screen.queryByTestId("meet-leftovers")).not.toBeInTheDocument();
    expect(screen.getByTestId("attendance-row-s13")).toBeInTheDocument();
    // AF-030's warning stays: what is shown is the link's log.
    expect(screen.getByTestId("attendance-meet-proposal")).toBeInTheDocument();
    expect(screen.queryByTestId("meet-refetch")).not.toBeInTheDocument();
  });

  it("confirmed automatically: «اعتُمد تلقائيًا من Google Meet», the full sheet", async () => {
    sheet = base({
      state: "confirmed",
      confirmed_at: "2030-02-02T13:05:00Z",
      meet: meet({ confirmed_how: "auto_matched", participants: [], students: [] }),
    });
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    expect(await screen.findByTestId("meet-auto-confirmed")).toHaveTextContent("att.meet.autoConfirmed");
    expect(screen.queryByTestId("meet-leftovers")).not.toBeInTheDocument();
    expect(screen.queryByTestId("meet-auto-closed")).not.toBeInTheDocument();
  });

  it("closed automatically: «أُغلق تلقائيًا دون مراجعة»", async () => {
    sheet = base({
      state: "confirmed",
      confirmed_at: "2030-02-04T13:00:00Z",
      meet: meet({ confirmed_how: "auto_closed", participants: [], students: [] }),
    });
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    expect(await screen.findByTestId("meet-auto-closed")).toHaveTextContent("att.meet.autoClosed");
    expect(screen.queryByTestId("meet-auto-confirmed")).not.toBeInTheDocument();
  });

  it("«أعيدي الجلب من Google» posts refetch; after the 30 days the refusal is said in words", async () => {
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    fireEvent.click(await screen.findByTestId("meet-refetch"));
    await waitFor(() => expect(post).toHaveBeenCalledWith("sessions/sess-1/meet-attendance/refetch", {}));
    expect(await screen.findByText("att.meet.refetched")).toBeInTheDocument();

    postError = new AxiosError("conflict", "409", undefined, undefined, {
      status: 409,
      statusText: "Conflict",
      headers: {},
      config: { headers: new AxiosHeaders() },
      data: { error: "records_expired", code: "records_expired" },
    });
    fireEvent.click(screen.getByTestId("meet-refetch"));
    expect(await screen.findByText("attendance.errors.records_expired")).toBeInTheDocument();
  });

  it("no refetch button when the server says no", async () => {
    sheet = base({ meet: meet({ can_refetch: false }) });
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    await screen.findByTestId("meet-leftovers");
    expect(screen.queryByTestId("meet-refetch")).not.toBeInTheDocument();
  });

  it("full sheet: the source, Google's times, «عدّلتها الأميرة» over a Google row, «بحساب آخر أكّدتِه» with «ليست هي»", async () => {
    const s = base();
    s.rows = s.rows.map((r) => {
      if (r.student_id === "s2") return { ...r, status: "excused", marked_by_name: "T1", marked_at: "2030-02-02T14:00:00Z" };
      if (r.student_id === "s3") return { ...r, matched_by: "remembered" };
      if (r.student_id === "s13") return { ...r, status: "present", attendance_source: "livekit", joined_at: T0 };
      return r;
    });
    sheet = s;
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    fireEvent.click(await screen.findByTestId("meet-full-sheet"));

    const r1 = screen.getByTestId("attendance-row-s1");
    expect(within(r1).getByTestId("meet-row-source")).toHaveTextContent("att.meet.source.meet");
    expect(within(r1).getByTestId("meet-row-in-meet")).toHaveTextContent("att.meet.inMeet");
    expect(within(r1).getByTestId("meet-row-in-meet")).toHaveTextContent("| 57");

    const r2 = screen.getByTestId("attendance-row-s2");
    expect(within(r2).getByTestId("meet-row-edited")).toHaveTextContent("att.meet.editedByName");
    expect(within(r2).getByTestId("meet-row-edited")).toHaveTextContent("T1");
    // Google's facts stay visible under the change.
    expect(within(r2).getByTestId("meet-row-in-meet")).toBeInTheDocument();
    expect(within(r2).queryByTestId("meet-row-source")).not.toBeInTheDocument();

    expect(within(screen.getByTestId("attendance-row-s13")).getByTestId("meet-row-source")).toHaveTextContent(
      "att.meet.source.room",
    );

    const r3 = screen.getByTestId("attendance-row-s3");
    expect(within(r3).getByTestId("meet-row-remembered")).toHaveTextContent("att.meet.viaRemembered");
    expect(within(r1).queryByTestId("meet-row-remembered")).not.toBeInTheDocument();
    fireEvent.click(within(r3).getByText("att.meet.notHer"));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("sessions/sess-1/meet-attendance/not-her", { student_id: "s3" }),
    );
  });

  it("a sheet without `meet` (AF-024/AF-030) has none of these lines", async () => {
    sheet = base({ meet: null, kind: "live" });
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    await screen.findByTestId("attendance-sheet");
    expect(screen.queryByTestId("meet-state-lines")).not.toBeInTheDocument();
    expect(screen.queryByTestId("meet-leftovers")).not.toBeInTheDocument();
    expect(screen.queryByTestId("meet-row-facts-s1")).not.toBeInTheDocument();
  });
});
