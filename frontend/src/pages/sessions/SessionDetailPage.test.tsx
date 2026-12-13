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

const get = vi.fn(async (raw: string) => {
  const url = raw.replace(/^\//, "");
  if (url === "sessions/s1") return { data: current };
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
