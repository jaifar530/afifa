// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-069 (fault 6): a حلقة whose time has come is the first thing on the
// أميرة's home, with a «بدء الحلقة» she can press. The plain upcoming list
// drops it the minute it is due; `mine=true` keeps it until its planned end.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, cleanup, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import i18next from "i18next";
import { initReactI18next } from "react-i18next";
import ar from "../i18n/locales/ar.json";
import type { SessionPublic } from "../types";
import { roleUser } from "../test/guidanceFixture";

const NOW = new Date("2026-12-23T14:00:00");
const teacher = roleUser("teacher");
const at = (minutes: number) => new Date(NOW.getTime() + minutes * 60_000).toISOString();
const halaqah = (id: string, minutes: number, more: Partial<SessionPublic> = {}) =>
  ({
    id, room_id: "r1", room_name: "حلقات الأحد", teacher_id: teacher.id, title: null, scheduled_at: at(minutes),
    duration_minutes: 60, status: "scheduled", room_timezone: "Asia/Muscat", ...more,
  }) as SessionPublic;

let mine: SessionPublic[] = [];
vi.mock("../stores/authStore", () => ({
  useAuthStore: (select: (s: { user: unknown; isLoading: boolean }) => unknown) => select({ user: teacher, isLoading: false }),
}));
vi.mock("../lib/api", () => ({
  api: {
    // The two lists of `GET sessions/upcoming`, as the server builds them.
    get: async (url: string, opts?: { params?: { mine?: boolean } }) => {
      if (url === "sessions/stats") return { data: { total: 0, completed: 0, avg_attendance_pct: 0 } };
      if (url !== "sessions/upcoming") return { data: { items: [], total: 0 } };
      const end = (s: SessionPublic) => (opts?.params?.mine ? s.duration_minutes * 60_000 : 0);
      return { data: mine.filter((s) => new Date(s.scheduled_at).getTime() + end(s) > NOW.getTime()) };
    },
  },
  userFacingApiError: () => "generic error",
}));
const q = <T,>(data: T) => ({ data, isPending: false, isError: false });
vi.mock("../data/guidance", () => ({ useGuidance: () => ({ data: undefined }) }));
vi.mock("../data/rooms", () => ({
  useRoomsList: () => q([{ id: "r1", name: "حلقات الأحد", teacher_id: teacher.id, enrolled_count: 2, is_active: true }]),
  useRoomsStats: () => q({ active: 1 }),
}));
vi.mock("../data/recitations", () => ({
  useRecitationsFeed: () => q([]),
  useSessionRecitations: () => q([]),
  useRecitationsStats: () => q({ by_grade: { excellent: 0, good: 0, needs_work: 0, weak: 0 }, recent_count: 0 }),
  useMyNextTarget: () => q(null),
}));
vi.mock("../contexts/LiveSessionsContext", () => ({ useLiveSessions: () => ({ sessions: [] }) }));
vi.mock("../components/sessions/NewSessionMenu", () => ({ NewSessionMenu: () => null }));
vi.mock("../components/home/TodayAgenda", () => ({ TodayAgenda: () => null }));
vi.mock("../components/home/DemoEntry", () => ({ DemoEntry: () => null }));
vi.mock("../components/home/LiveNowDashboardCard", () => ({ LiveNowDashboardCard: () => null }));
vi.mock("../components/sessions/UpcomingSessionsWidget", () => ({ UpcomingSessionsWidget: () => null }));
vi.mock("../components/attendance/TeachingRemindersBanner", () => ({ TeachingRemindersBanner: () => null }));
vi.mock("../components/reminder/WhatsAppReminderButton", () => ({ WhatsAppReminderButton: () => null }));
vi.mock("../components/layout/PageShell", () => ({
  PageShell: ({ children }: { children: React.ReactNode }) => <div>{children}</div>,
}));

import { HomePage } from "./HomePage";

void i18next.use(initReactI18next).init({
  lng: "ar", fallbackLng: false, initImmediate: false, resources: { ar: { translation: ar } },
  interpolation: { escapeValue: false },
});

const Where = () => <p data-testid="where">{useLocation().pathname}</p>;
const draw = () =>
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <MemoryRouter>
        <Routes>
          <Route path="/" element={<HomePage />} />
          <Route path="*" element={<Where />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"], now: NOW });
  vi.stubGlobal("localStorage", { getItem: () => null, setItem: () => {}, removeItem: () => {} });
});
afterEach(() => {
  cleanup();
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

const WEEK = 7 * 24 * 60;

describe("the أميرة's home when a حلقة is due", () => {
  it("offers the حلقة that is ready, not next week's, and no «ابدئي حلقة الآن»", async () => {
    mine = [halaqah("due", -20), halaqah("next", WEEK - 20)];
    draw();
    const start = await screen.findByRole("button", { name: "بدء الحلقة" });
    expect(start).toBeEnabled();
    expect(screen.queryByRole("button", { name: /ابدئي حلقة الآن/ })).toBeNull();
    expect(screen.getByText("حان موعدها")).toBeInTheDocument();
    expect(screen.queryByText(/تبدأ بعد/)).toBeNull();
    fireEvent.click(start);
    expect(await screen.findByTestId("where")).toHaveTextContent("/sessions/due");
  });

  it("a حلقة still to come today keeps its countdown", async () => {
    mine = [halaqah("soon", 10)];
    draw();
    expect(await screen.findByText(/تبدأ بعد/)).toBeInTheDocument();
    expect(screen.queryByText("حان موعدها")).toBeNull();
  });

  it("after its planned end the next one takes the card, as before", async () => {
    mine = [halaqah("past", -61), halaqah("next", WEEK)];
    draw();
    expect(await screen.findByRole("button", { name: "بدء الحلقة" })).toBeDisabled();
    expect(screen.getByRole("button", { name: /ابدئي حلقة الآن/ })).toBeInTheDocument();
  });

  it("a حضوري حلقة that is due opens its page and promises no start", async () => {
    mine = [halaqah("place", -20, { delivery_mode: "in_person" } as Partial<SessionPublic>)];
    draw();
    fireEvent.click(await screen.findByRole("button", { name: "تفاصيل الحلقة" }));
    expect(await screen.findByTestId("where")).toHaveTextContent("/sessions/place");
  });

  it("a حلقة of 23:30 not started at 00:10 is still the one to start, today's date or not", async () => {
    vi.setSystemTime(new Date("2026-12-24T00:10:00"));
    mine = [
      halaqah("late", 0, { scheduled_at: new Date("2026-12-23T23:30:00").toISOString() }),
      halaqah("next", WEEK),
    ];
    draw();
    fireEvent.click(await screen.findByRole("button", { name: "بدء الحلقة" }));
    expect(await screen.findByTestId("where")).toHaveTextContent("/sessions/late");
  });

  it("the page left open past the planned end lets the next one take the card", async () => {
    vi.useRealTimers();
    vi.useFakeTimers({ toFake: ["Date", "setInterval", "clearInterval"], now: NOW });
    mine = [halaqah("due", -50), halaqah("next", WEEK)];
    draw();
    expect(await screen.findByText("حان موعدها")).toBeInTheDocument();
    act(() => void vi.advanceTimersByTime(11 * 60_000));
    expect(screen.queryByText("حان موعدها")).toBeNull();
    expect(screen.getByRole("button", { name: /ابدئي حلقة الآن/ })).toBeInTheDocument();
  });
});
