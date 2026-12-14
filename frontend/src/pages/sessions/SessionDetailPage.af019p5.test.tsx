// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 5 fix-up (browser pass): on a session in progress, an observer
// (`live_observe`, not her own halaqah: a supervisor on her teacher's session,
// the admin) gets her own wording. Before, a supervisor read the teacher's
// sentence («ادخل الحلقة المباشرة لتسجيل التسميعات، أو أنهِ الحصة») and the
// student's («ستظهر تلاواتك هنا فور تقييمها من الأميرة»). The teacher and the
// student keep theirs.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { User } from "../../types";

let sessionAnswer: Record<string, unknown> = {};
const get = vi.fn(async (url: string) => {
  const path = url.replace(/^\/+/, "");
  if (path === "sessions/s-1") return { data: sessionAnswer };
  if (path === "rooms/r-1") {
    return { data: { id: "r-1", name: "Halaqah One", teacher_id: "t-1", is_active: true, timezone: "Asia/Muscat" } };
  }
  return { data: { items: [], total: 0, limit: 50, offset: 0 } };
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    post: vi.fn(),
    put: vi.fn(),
    patch: vi.fn(),
    delete: vi.fn(),
  },
  userFacingApiError: () => "generic error",
}));

let currentUser: User | null = null;
vi.mock("../../stores/authStore", () => ({
  useAuthStore: (select: (s: { user: unknown; token: string }) => unknown) =>
    select({ user: currentUser, token: "tok" }),
}));
// AF-007 (AF-027): the recordings card reads the public config; recording is
// off here, as on production.
vi.mock("../../lib/publicConfig", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../lib/publicConfig")>()),
  usePublicConfig: () => null,
}));
vi.mock("../../components/session/SessionRecordingsCard", () => ({ SessionRecordingsCard: () => null }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
    i18n: { language: "ar" },
  }),
  initReactI18next: { type: "3rdParty", init: () => {} },
  Trans: ({ i18nKey }: { i18nKey: string }) => i18nKey,
}));

import { SessionDetailPage } from "./SessionDetailPage";

const session = (capabilities: string[]) => ({
  id: "s-1",
  room_id: "r-1",
  room_name: "Halaqah One",
  teacher_id: "t-1",
  title: "Session",
  scheduled_at: new Date(Date.now() - 10 * 60_000).toISOString(),
  duration_minutes: 60,
  status: "in_progress",
  notes: null,
  recurrence_group_id: null,
  recurrence_rule: null,
  schedule_id: null,
  created_at: new Date().toISOString(),
  room_timezone: "Asia/Muscat",
  venue: "livekit",
  attendance: [],
  capabilities,
});

const supervisor = {
  id: "s-1",
  name: "Supervisor One",
  role: "supervisor",
  permissions: ["supervision_view", "live_observe"],
  timezone: "Asia/Muscat",
} as User;
const admin = {
  id: "a-1",
  name: "Admin",
  role: "admin",
  permissions: ["scope_all", "session_run", "sessions_manage", "records_write", "live_observe"],
  timezone: "Asia/Muscat",
} as User;
const teacher = {
  id: "t-1",
  name: "Teacher One",
  role: "teacher",
  permissions: ["session_run", "sessions_manage", "records_write"],
  timezone: "Asia/Muscat",
} as User;
const student = {
  id: "st-1",
  name: "Student One",
  role: "student",
  permissions: ["room_join"],
  timezone: "Asia/Muscat",
} as User;

async function renderAs(user: User, capabilities: string[]) {
  currentUser = user;
  sessionAnswer = session(capabilities);
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/sessions/s-1"]}>
        <Routes>
          <Route path="/sessions/:id" element={<SessionDetailPage />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  await screen.findByText("sessions.inProgress");
}

beforeEach(() => {
  get.mockClear();
});

describe("SessionDetailPage: wording for an observer (AF-019 phase 5 fix-up)", () => {
  it("a supervisor on her teacher's session: listening wording, not the teacher's or the student's", async () => {
    await renderAs(supervisor, ["enrollments_view", "live_observe"]);
    expect(screen.getByText("sessions.primaryLiveHelperObserver")).toBeInTheDocument();
    expect(screen.queryByText("sessions.primaryLiveHelper")).not.toBeInTheDocument();
    expect(await screen.findByText("sessions.recitationsEmptyObserver")).toBeInTheDocument();
    expect(screen.queryByText("roomDetail.recitationsEmptyDescriptionStudent")).not.toBeInTheDocument();
    expect(screen.getByTestId("session-live-entry")).toHaveTextContent("liveSession.listen");
  });

  it("the admin on a teacher's session: listening wording, and she may still end it", async () => {
    await renderAs(admin, ["sessions_manage", "session_run", "records_write", "live_observe"]);
    expect(screen.getByText("sessions.primaryLiveHelperObserverCanEnd")).toBeInTheDocument();
    expect(screen.queryByText("sessions.primaryLiveHelper")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "liveSession.listen" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "liveSession.enterLive" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "sessions.complete" })).toBeInTheDocument();
  });

  it("the teacher keeps her wording", async () => {
    await renderAs(teacher, ["sessions_manage", "session_run", "records_write"]);
    expect(screen.getByText("sessions.primaryLiveHelper")).toBeInTheDocument();
    expect(screen.queryByText("sessions.primaryLiveHelperObserver")).not.toBeInTheDocument();
    expect(screen.queryByText("sessions.primaryLiveHelperObserverCanEnd")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "liveSession.enterLive" })).toBeInTheDocument();
  });

  it("a student keeps her recitations wording", async () => {
    await renderAs(student, []);
    expect(await screen.findByText("roomDetail.recitationsEmptyDescriptionStudent")).toBeInTheDocument();
    expect(screen.queryByText("sessions.recitationsEmptyObserver")).not.toBeInTheDocument();
    expect(screen.queryByText("sessions.primaryLiveHelperObserver")).not.toBeInTheDocument();
    expect(screen.getByTestId("session-live-entry")).toHaveTextContent("liveSession.enterLive");
  });
});
