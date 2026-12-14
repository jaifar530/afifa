// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-039 / AF-035 on the حلقة page: the notice after a start that ended her
// earlier حلقة, the open-failed line kept from the join page, «العودة إلى
// Google Meet» for a Google-made room, and no Meet address for a student.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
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
const sheetAnswer: unknown = null;
let sessionVenue: Record<string, unknown> = {};
let roomVenue: Record<string, unknown> = {};
const request = vi.fn();

const get = vi.fn(async (raw: string) => {
  const url = raw.replace(/^\//, "");
  if (url === "sessions/s1") return { data: current };
  if (url === "sessions/s1/attendance-sheet") {
    if (!sheetAnswer) throw { isAxiosError: true, response: { status: 403, data: { error: "forbidden" } } };
    return { data: sheetAnswer };
  }
  if (url === "rooms/r1") return { data: { id: "r1", name: "حلقة الأحد", is_active: true, teacher_id: "t1", timezone: "Asia/Muscat" } };
  if (url === "sessions/s1/venue") return { data: sessionVenue };
  if (url === "rooms/r1/venue") return { data: roomVenue };
  return { data: [] };
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    post: vi.fn(async () => ({ data: {} })),
    put: vi.fn(async () => ({ data: {} })),
    patch: vi.fn(async () => ({ data: {} })),
    delete: vi.fn(async () => ({ data: {} })),
    request: (cfg: unknown) => request(cfg),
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

const MADE = "https://meet.google.com/xyz-mnop-qrs";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const view = render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/sessions/s1"]}>
        <Routes>
          <Route path="/sessions/:id" element={<SessionDetailPage />} />
          <Route path="/sessions/:id/live" element={<p data-testid="live-page">live</p>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  return view;
}

const teacher = { id: "t1", name: "Amal", role: "teacher", permissions: ["series_manage"], timezone: "Asia/Muscat" } as User;

describe("SessionDetailPage, AF-039 / AF-035", () => {
  beforeEach(() => {
    window.sessionStorage.clear();
    get.mockClear();
    request.mockReset();
    current = detail({ delivery_mode: "online", place_name: null, scheduled_at: new Date(Date.now() + 5 * 60_000).toISOString() });
    sessionVenue = {
      session_id: "s1",
      status: "in_progress",
      venue_override: null,
      venue: "google_meet",
      meet_link: null,
      room_meet_link: MADE,
      venue_changed_at: null,
      join_code: "k7m2-p9xd",
      meet_link_source: null,
      meet_space: null,
    };
    roomVenue = {
      room_id: "r1",
      venue: "google_meet",
      delivery_mode: "online",
      meet_link: MADE,
      meet_delivery_enabled: true,
      meet_link_source: "google",
      meet_space: null,
    };
    useAuthStore.setState({ user: teacher });
  });

  it("an Afifa-room start that ended her earlier حلقة: she stays and reads the notice", async () => {
    const started = {
      ...detail({ delivery_mode: "online", place_name: null, status: "in_progress" }),
      ended_previous: { id: "s0", title: "حلقة الفجر", scheduled_at: "2026-12-14T05:00:00Z" },
    };
    request.mockResolvedValue({ data: started });
    renderPage();
    fireEvent.click(await screen.findByRole("button", { name: "liveSession.startSession" }));
    expect(await screen.findByTestId("start-notice-previous-ended")).toHaveTextContent("session.previousEnded حلقة الفجر");
    expect(screen.queryByTestId("live-page")).toBeNull();
    // The way in stays one press away.
    expect(screen.getByRole("button", { name: "liveSession.enterLive" })).toBeInTheDocument();
  });

  it("a plain start goes straight into the room", async () => {
    request.mockResolvedValue({ data: detail({ delivery_mode: "online", place_name: null, status: "in_progress" }) });
    renderPage();
    fireEvent.click(await screen.findByRole("button", { name: "liveSession.startSession" }));
    expect(await screen.findByTestId("live-page")).toBeInTheDocument();
  });

  it("back from Meet: the open-failed line kept from the join page; «العودة إلى Google Meet»", async () => {
    current = detail({
      delivery_mode: "online",
      place_name: null,
      status: "in_progress",
      venue: "google_meet",
      has_meet_link: true,
      join_code: "k7m2-p9xd",
    });
    window.sessionStorage.setItem(
      "afifa.startNotice.s1",
      JSON.stringify({ endedPrevious: null, meetOpenFailed: true, at: Date.now() }),
    );
    renderPage();
    expect(await screen.findByTestId("start-notice-open-failed")).toHaveTextContent("meetLink.openFailed");
    await waitFor(() => expect(screen.getByTestId("session-meet-entry")).toHaveTextContent("meetLink.backToMeet"));
    fireEvent.click(screen.getByTestId("start-notices-close"));
    expect(screen.queryByTestId("start-notices")).toBeNull();
    expect(window.sessionStorage.getItem("afifa.startNotice.s1")).toBeNull();
  });

  it("W3: back from Meet after a start on a room Afifa no longer manages: the unmanaged line; an older stored notice still reads", async () => {
    current = detail({
      delivery_mode: "online",
      place_name: null,
      status: "in_progress",
      venue: "google_meet",
      has_meet_link: true,
      join_code: "k7m2-p9xd",
    });
    window.sessionStorage.setItem(
      "afifa.startNotice.s1",
      JSON.stringify({ endedPrevious: null, meetOpenFailed: false, meetOpenUnmanaged: true, at: Date.now() }),
    );
    const view = renderPage();
    expect(await screen.findByTestId("start-notice-unmanaged")).toHaveTextContent("meetLink.openUnmanaged");
    expect(screen.getByTestId("start-notice-reconnect")).not.toHaveAttribute("target");
    expect(screen.queryByTestId("start-notice-open-failed")).toBeNull();
    view.unmount();
    // The shape W1 stored (no `meetOpenUnmanaged`) is read as before.
    window.sessionStorage.setItem(
      "afifa.startNotice.s1",
      JSON.stringify({ endedPrevious: null, meetOpenFailed: true, at: Date.now() }),
    );
    renderPage();
    expect(await screen.findByTestId("start-notice-open-failed")).toBeInTheDocument();
    expect(screen.queryByTestId("start-notice-unmanaged")).toBeNull();
  });

  it("a pasted link keeps AF-030's «الانتقال إلى Google Meet»", async () => {
    roomVenue = { ...roomVenue, meet_link_source: "pasted" };
    current = detail({
      delivery_mode: "online",
      place_name: null,
      status: "in_progress",
      venue: "google_meet",
      has_meet_link: true,
      join_code: "k7m2-p9xd",
    });
    renderPage();
    await waitFor(() => expect(get).toHaveBeenCalledWith("rooms/r1/venue"));
    expect(screen.getByTestId("session-meet-entry")).toHaveTextContent("join.goMeet");
  });

  it("a student's view of a running Google-made حلقة: no meet.google.com address, no staff calls", async () => {
    useAuthStore.setState({
      user: { id: "st1", name: "Sara", role: "student", permissions: ["room_join"], timezone: "Asia/Muscat" } as User,
    });
    current = detail({
      delivery_mode: "online",
      place_name: null,
      status: "in_progress",
      venue: "google_meet",
      has_meet_link: true,
      join_code: "k7m2-p9xd",
      capabilities: [],
      attendance: [{ student_id: "st1", student_name: "Sara", attended: false, attendance_note: null }],
    });
    window.sessionStorage.setItem(
      "afifa.startNotice.s1",
      JSON.stringify({ endedPrevious: null, meetOpenFailed: true, at: Date.now() }),
    );
    const { container } = renderPage();
    await screen.findByTestId("session-student-join");
    expect(container.innerHTML).not.toContain("meet.google.com");
    expect(screen.queryByTestId("start-notices")).toBeNull();
    expect(get).not.toHaveBeenCalledWith("sessions/s1/venue");
    expect(get).not.toHaveBeenCalledWith("rooms/r1/venue");
  });
});
