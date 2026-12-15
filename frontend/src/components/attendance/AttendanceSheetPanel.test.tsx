// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase D: the attendance sheet (four statuses, proposals, «الكل
// حاضرات», «اعتماد الحضور» only when every student has a status, «لم تُعقد»
// with a reason, the banners and the server's refusals).

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";
import type { AttendanceSheet } from "../../data/attendance";

let sheet: AttendanceSheet;
let getError: unknown = null;
const get = vi.fn(async () => {
  if (getError) throw getError;
  return { data: sheet };
});
type Write = (url: string, body: unknown) => Promise<{ data: AttendanceSheet }>;
const put = vi.fn<Write>(async () => ({ data: sheet }));
const post = vi.fn<Write>(async () => ({ data: sheet }));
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

import { AttendanceSheetCard, AttendanceSheetPanel } from "./AttendanceSheetPanel";

function row(id: string, over: Partial<AttendanceSheet["rows"][number]> = {}): AttendanceSheet["rows"][number] {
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
    session_status: "scheduled",
    timezone: "Asia/Muscat",
    kind: "live",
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
      row("1", { proposed: "present", joined_at: "2030-02-02T14:05:00Z" }),
      row("2", { proposed: "late", joined_at: "2030-02-02T14:20:00Z" }),
      row("3", { proposed: "absent" }),
    ],
    ...over,
  };
}

function renderPanel(node: ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<QueryClientProvider client={qc}>{node}</QueryClientProvider>);
}

function radio(studentId: string, status: string) {
  const r = screen.getByTestId(`attendance-row-${studentId}`);
  return within(r).getByRole("radio", { name: `attendance.status.${status}` });
}

describe("AttendanceSheetPanel", () => {
  beforeEach(() => {
    sheet = base();
    getError = null;
    get.mockClear();
    put.mockClear();
    post.mockClear();
  });

  it("starts from the proposals, marks them «مقترح», and confirms with every status", async () => {
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    await screen.findByTestId("attendance-sheet");
    expect(radio("1", "present")).toHaveAttribute("aria-checked", "true");
    expect(radio("2", "late")).toHaveAttribute("aria-checked", "true");
    expect(radio("3", "absent")).toHaveAttribute("aria-checked", "true");
    expect(within(screen.getByTestId("attendance-row-1")).getByText("attendance.proposed")).toBeInTheDocument();
    expect(screen.getByTestId("attendance-row-1")).toHaveTextContent("attendance.evidence.joinedAt");
    // The teacher is told her مشرفة hears of it next morning.
    expect(screen.getByTestId("attendance-banner-open")).toHaveTextContent("attendance.state.willTellYours");

    fireEvent.click(radio("3", "excused"));
    const confirm = screen.getByTestId("attendance-confirm");
    expect(confirm).toBeEnabled();
    fireEvent.click(confirm);
    await waitFor(() => expect(put).toHaveBeenCalledTimes(1));
    expect(put).toHaveBeenCalledWith("sessions/sess-1/attendance-sheet", {
      rows: [
        { student_id: "1", status: "present" },
        { student_id: "2", status: "late" },
        { student_id: "3", status: "excused" },
      ],
      confirm: true,
    });
    expect(await screen.findByRole("status")).toHaveTextContent("attendance.saved.confirmed");
  });

  it("saves only the rows she chose; untouched proposals are not stored", async () => {
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    await screen.findByTestId("attendance-sheet");
    expect(screen.getByRole("button", { name: "attendance.save" })).toBeDisabled();
    fireEvent.click(radio("2", "excused"));
    fireEvent.click(screen.getByRole("button", { name: "attendance.save" }));
    await waitFor(() =>
      expect(put).toHaveBeenCalledWith("sessions/sess-1/attendance-sheet", {
        rows: [{ student_id: "2", status: "excused" }],
        confirm: false,
      }),
    );
    expect(await screen.findByRole("status")).toHaveTextContent("attendance.saved.saved");
  });

  it("keeps «اعتماد الحضور» off until every student has a status; «الكل حاضرات» fills them", async () => {
    sheet = base({ kind: "in_person", rows: [row("1"), row("2", { status: "late" })] });
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    await screen.findByTestId("attendance-sheet");
    expect(screen.getByTestId("attendance-confirm")).toBeDisabled();
    expect(screen.getByText("attendance.confirmNeedsAll")).toBeInTheDocument();
    expect(screen.getByTestId("attendance-row-1")).not.toHaveTextContent("attendance.evidence");

    fireEvent.click(screen.getByRole("button", { name: "attendance.allPresent" }));
    expect(radio("1", "present")).toHaveAttribute("aria-checked", "true");
    expect(radio("2", "present")).toHaveAttribute("aria-checked", "true");
    expect(screen.getByTestId("attendance-confirm")).toBeEnabled();
  });

  it("saves «لم تُعقد» with its reason", async () => {
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    await screen.findByTestId("attendance-sheet");
    const submit = () => screen.getByRole("button", { name: "attendance.notHeld.submit" });
    fireEvent.click(screen.getByRole("button", { name: "attendance.notHeld.button" }));
    expect(submit()).toBeDisabled();
    fireEvent.change(screen.getByLabelText("attendance.notHeld.reasonLabel"), { target: { value: "  عطلة  " } });
    fireEvent.click(submit());
    await waitFor(() => expect(post).toHaveBeenCalledWith("sessions/sess-1/attendance-sheet/not-held", { reason: "عطلة" }));
  });

  it("shows the confirmed sheet with the edit window, and says when the مشرفة was told", async () => {
    sheet = base({
      state: "confirmed",
      confirmed_at: "2030-02-02T16:00:00Z",
      confirmed_by_name: "T1",
      edit_until: "2030-02-09T20:00:00Z",
      rows: [row("1", { status: "present" }), row("2", { status: "absent" })],
    });
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    const banner = await screen.findByTestId("attendance-banner-confirmed");
    expect(banner).toHaveTextContent("attendance.state.confirmedBy");
    expect(banner).toHaveTextContent("attendance.state.editUntil");
    expect(screen.queryByTestId("attendance-confirm")).toBeNull();
    expect(screen.getByRole("button", { name: "attendance.saveChanges" })).toBeDisabled();
    fireEvent.click(radio("2", "excused"));
    fireEvent.click(screen.getByRole("button", { name: "attendance.saveChanges" }));
    await waitFor(() =>
      expect(put).toHaveBeenCalledWith("sessions/sess-1/attendance-sheet", {
        rows: [{ student_id: "2", status: "excused" }],
        confirm: false,
      }),
    );
  });

  it("tells a مشرفة the notice went out, in the third person", async () => {
    sheet = base({ editor: "supervisor", supervisor_told_at: "2030-02-03T04:00:00Z" });
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    const banner = await screen.findByTestId("attendance-banner-open");
    expect(banner).toHaveTextContent("attendance.state.told");
    expect(banner).not.toHaveTextContent("toldYours");
  });

  it("says the admins are told when the أميرة has no مشرفة", async () => {
    sheet = base({ notice_to: "admins" });
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    const banner = await screen.findByTestId("attendance-banner-open");
    expect(banner).toHaveTextContent("attendance.state.willTellAdmins");
    expect(banner).not.toHaveTextContent("willTellYours");
  });

  it("locks the sheet when the server refuses, with the reason", async () => {
    sheet = base({
      state: "confirmed",
      confirmed_at: "2030-02-02T16:00:00Z",
      can_edit: false,
      refusal: "attendance_edit_window_closed",
      rows: [row("1", { status: "present" })],
    });
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    expect(await screen.findByTestId("attendance-refusal")).toHaveTextContent(
      "attendance.refusal.attendance_edit_window_closed",
    );
    expect(radio("1", "absent")).toBeDisabled();
    expect(screen.queryByRole("button", { name: "attendance.allPresent" })).toBeNull();
  });

  it("shows the server's refusal when a write fails", async () => {
    put.mockImplementationOnce(async () => {
      throw { isAxiosError: true, response: { status: 409, data: { error: "attendance_incomplete", code: "attendance_incomplete" } } };
    });
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    await screen.findByTestId("attendance-sheet");
    fireEvent.click(screen.getByTestId("attendance-confirm"));
    expect(await screen.findByRole("alert")).toHaveTextContent("attendance.errors.attendance_incomplete");
  });

  it("draws nothing on the حلقة page when the viewer may not see the sheet", async () => {
    getError = { isAxiosError: true, response: { status: 403, data: { error: "forbidden" } } };
    const { container } = renderPanel(<AttendanceSheetCard sessionId="sess-1" />);
    await waitFor(() => expect(get).toHaveBeenCalled());
    await new Promise((r) => setTimeout(r, 0));
    expect(container).toBeEmptyDOMElement();
  });
});

describe("W4: «يُعتمد الحضور بعد بداية الحلقة» only for a tracked sheet not yet confirmable", () => {
  beforeEach(() => {
    getError = null;
  });

  it("a tracked sheet before the start shows the line", async () => {
    sheet = base({ can_confirm_now: false, due: false });
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    await screen.findByTestId("attendance-sheet");
    expect(screen.getByTestId("attendance-sheet")).toHaveTextContent("attendance.confirmAfterStart");
    expect(screen.getByTestId("attendance-confirm")).toBeDisabled();
  });

  it("a free حلقة (no مقرر) never shows it, nor a «اعتماد الحضور» that can never be pressed", async () => {
    sheet = base({ tracked: false, course_id: null, can_confirm_now: false, due: false, session_status: "completed" });
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    await screen.findByTestId("attendance-sheet");
    expect(screen.getByTestId("attendance-sheet")).not.toHaveTextContent("attendance.confirmAfterStart");
    expect(screen.queryByTestId("attendance-confirm")).toBeNull();
    expect(screen.getByTestId("attendance-free-halaqa")).toHaveTextContent("attendance.freeHalaqa");
  });

  it("an untracked sheet with a مقرر keeps «اعتماد الحضور» once it can be confirmed", async () => {
    sheet = base({ tracked: false, can_confirm_now: true });
    renderPanel(<AttendanceSheetPanel sessionId="sess-1" />);
    await screen.findByTestId("attendance-sheet");
    expect(screen.getByTestId("attendance-confirm")).toBeInTheDocument();
    expect(screen.queryByTestId("attendance-free-halaqa")).toBeNull();
  });
});
