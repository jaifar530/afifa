// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: a حضوري حلقة shows where it is held and offers no start,
// join or Meet button; an untitled course حلقة is «الحلقة N».

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";

const DAY = 24 * 60 * 60 * 1000;

function detail(over: Record<string, unknown> = {}) {
  return {
    id: "s1",
    room_id: "r1",
    room_name: "حلقة الأحد",
    teacher_id: "t1",
    title: null,
    scheduled_at: new Date(Date.now() + 2 * DAY).toISOString(),
    duration_minutes: 60,
    status: "scheduled",
    notes: null,
    recurrence_group_id: "r1",
    recurrence_rule: "weekly:6",
    schedule_id: null,
    created_at: "2027-01-01T00:00:00Z",
    room_timezone: "Asia/Muscat",
    venue: "livekit",
    sequence_no: 4,
    delivery_mode: "in_person",
    course_id: "c1",
    place_name: "قاعة ٣",
    attendance: [],
    capabilities: ["session_run", "sessions_manage", "attendance_mark"],
    ...over,
  };
}
let current = detail();
let sheetAnswer: unknown = null;

const get = vi.fn(async (raw: string) => {
  const url = raw.replace(/^\//, "");
  if (url === "sessions/s1") return { data: current };
  if (url === "sessions/s1/attendance-sheet") {
    if (!sheetAnswer) throw { isAxiosError: true, response: { status: 403, data: { error: "forbidden" } } };
    return { data: sheetAnswer };
  }
  if (url === "rooms/r1") return { data: { id: "r1", name: "حلقة الأحد", is_active: true, teacher_id: "t1", timezone: "Asia/Muscat" } };
  return { data: [] };
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    post: vi.fn(async () => ({ data: {} })),
    put: vi.fn(async () => ({ data: {} })),
    patch: vi.fn(async () => ({ data: {} })),
    delete: vi.fn(async () => ({ data: {} })),
    request: vi.fn(async () => ({ data: {} })),
  },
  userFacingApiError: () => "generic error",
}));
// AF-007 (AF-027): the recordings card reads the public config; recording is
// off here, as on production.
vi.mock("../../lib/publicConfig", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../lib/publicConfig")>()),
  usePublicConfig: () => null,
}));
vi.mock("../../components/session/SessionRecordingsCard", () => ({ SessionRecordingsCard: () => null }));
vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => {} },
  Trans: ({ i18nKey }: { i18nKey: string }) => i18nKey,
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { SessionDetailPage } from "./SessionDetailPage";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/sessions/s1"]}>
        <Routes>
          <Route path="/sessions/:id" element={<SessionDetailPage />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("SessionDetailPage, AF-024 in-person حلقة", () => {
  beforeEach(() => {
    current = detail();
    get.mockClear();
    useAuthStore.setState({
      user: { id: "t1", name: "Amal", role: "teacher", permissions: ["series_manage"], timezone: "Asia/Muscat" } as User,
    });
  });

  it("shows the place, «الحلقة N» and no start button", async () => {
    renderPage();
    const box = await screen.findByTestId("session-in-person");
    expect(box).toHaveTextContent("courses.inPerson.at قاعة ٣");
    expect(box).toHaveTextContent("courses.inPerson.noJoin");
    expect(screen.getByRole("heading", { name: "courses.sessionN 4" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "liveSession.startSession" })).toBeNull();
    expect(screen.queryByRole("button", { name: "liveSession.enterLive" })).toBeNull();
  });

  it("an online course حلقة keeps its start button and its own title", async () => {
    current = detail({ delivery_mode: "online", place_name: null, title: "البقرة ١-٥" });
    renderPage();
    expect(await screen.findByRole("button", { name: "liveSession.startSession" })).toBeInTheDocument();
    expect(screen.queryByTestId("session-in-person")).toBeNull();
    expect(screen.getByRole("heading", { name: "البقرة ١-٥" })).toBeInTheDocument();
  });
});

// AF-024 phase D: a course حلقة shows the four-status sheet (with its banner)
// instead of the old one; a student sees her own status; a free room keeps
// the old sheet.
describe("SessionDetailPage, AF-024 attendance", () => {
  const row = {
    student_id: "st1",
    student_name: "Huda",
    student_full_name: "Huda Salim",
    attended: true,
    attendance_note: null,
    joined_at: null,
    left_at: null,
    status: "late",
  };
  const sheet = {
    session_id: "s1", room_id: "r1", room_name: "حلقة الأحد", teacher_id: "t1", teacher_name: "Amal",
    title: null, sequence_no: 4, scheduled_at: "2030-02-02T14:00:00Z", duration_minutes: 60,
    session_status: "scheduled", timezone: "Asia/Muscat", kind: "in_person", course_id: "c1",
    late_after_minutes: 10, tracked: true, due: true, due_at: "2030-02-02T15:00:00Z",
    notice_at: "2030-02-03T04:00:00Z", state: "open", confirmed_at: null, confirmed_by_name: null,
    not_held_reason: null, reminder_sent_at: null, supervisor_told_at: null, editor: "teacher",
    can_edit: true, refusal: null, edit_until: null, can_confirm_now: true,
    rows: [{ ...row, status: null, proposed: null, join_clicks: 0, attendance_source: null, marked_by_name: null, marked_at: null }],
  };
  const sheetCalls = () => get.mock.calls.filter(([u]) => String(u).includes("attendance-sheet")).length;

  beforeEach(() => {
    get.mockClear();
    sheetAnswer = sheet;
    useAuthStore.setState({
      user: { id: "t1", name: "Amal", role: "teacher", permissions: ["series_manage", "attendance_edit"], timezone: "Asia/Muscat" } as User,
    });
  });

  it("a course حلقة has the new sheet with its banner, not the old one", async () => {
    current = detail({ attendance: [row] });
    renderPage();
    expect(await screen.findByTestId("attendance-sheet")).toBeInTheDocument();
    expect(screen.getByTestId("attendance-banner-open")).toHaveTextContent("attendance.state.willTellYours");
    expect(screen.queryByText("sessions.markAttendance")).toBeNull();
  });

  it("a student sees her own status and never asks for the sheet", async () => {
    current = detail({ attendance: [row], capabilities: [] });
    useAuthStore.setState({
      user: { id: "st1", name: "Huda", role: "student", permissions: [] as string[], timezone: "Asia/Muscat" } as unknown as User,
    });
    renderPage();
    expect(await screen.findByTestId("my-attendance")).toHaveTextContent("attendance.mine attendance.status.late");
    expect(sheetCalls()).toBe(0);
  });

  it("a free room keeps the old sheet", async () => {
    current = detail({ course_id: null, delivery_mode: "online", place_name: null, sequence_no: null, attendance: [row] });
    renderPage();
    expect(await screen.findByText("sessions.markAttendance")).toBeInTheDocument();
    expect(screen.queryByTestId("attendance-sheet")).toBeNull();
    expect(sheetCalls()).toBe(0);
  });
});
