// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 phase W2 (build notes 1.8 W2): the agenda, the next-session card,
// the calendar block and the reminders banner show a small مقرر chip only
// when the viewer's حلقات in hand span more than one مقرر; with one (or rows
// of an older server, without a مقرر) they look as today.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { SessionPublic, User } from "../../types";
import type { TeachingReminders } from "../../data/attendance";
import { useAuthStore } from "../../stores/authStore";

let reminders: TeachingReminders;
let calendar: SessionPublic[] = [];

const get = vi.fn(async (url: string) => {
  if (url === "me/teaching-reminders") return { data: reminders };
  return Promise.reject(new Error(`unexpected ${url}`));
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url), post: vi.fn() },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));
vi.mock("../../data/sessions", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../data/sessions")>()),
  useCalendarSessions: () => ({ data: calendar, isPending: false }),
}));
vi.mock("../../data/google", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../data/google")>()),
  useMeetDeliveryEnabled: () => false,
  useNowTick: () => Date.now(),
}));

import { TeachingRemindersBanner } from "../attendance/TeachingRemindersBanner";
import { SessionBlock } from "../sessions/SessionBlock";
import { StudentNextSessionCard } from "./StudentNextSessionCard";
import { TodayAgenda } from "./TodayAgenda";

const NAMES: Record<string, string> = { maryam: "سورة مريم", hajj: "سورة الحج" };

function wrap(node: React.ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>{node}</MemoryRouter>
    </QueryClientProvider>,
  );
}

function todayAt(hour: number): string {
  const d = new Date();
  d.setHours(hour, 0, 0, 0);
  return d.toISOString();
}

function session(id: string, courseId: string | null, over: Partial<SessionPublic> = {}): SessionPublic {
  return {
    id,
    room_id: `room-${id}`,
    room_name: `Series ${id}`,
    teacher_id: "t1",
    title: null,
    scheduled_at: todayAt(12),
    duration_minutes: 60,
    status: "completed",
    notes: null,
    recurrence_group_id: null,
    recurrence_rule: null,
    schedule_id: null,
    created_at: "2027-01-01T00:00:00Z",
    room_timezone: "Asia/Muscat",
    course_id: courseId,
    course_name: courseId ? NAMES[courseId] : null,
    ...over,
  };
}

const openItem = (id: string, courseId: string) => ({
  session_id: id,
  room_id: `r-${id}`,
  room_name: `Series ${id}`,
  teacher_id: "t1",
  teacher_name: "T1",
  teacher_full_name: "Teacher One",
  sequence_no: 2,
  title: null,
  scheduled_at: "2030-02-02T14:00:00Z",
  due_at: "2030-02-02T15:00:00Z",
  timezone: "Asia/Muscat",
  students: 4,
  age_minutes: 90,
  reminder_sent_at: null,
  supervisor_told_at: null,
  course_id: courseId,
  course_name: NAMES[courseId],
});

const untitled = (id: string, roomId: string, courseId: string) => ({
  session_id: id,
  room_id: roomId,
  room_name: `Series ${roomId}`,
  sequence_no: 3,
  scheduled_at: "2030-02-04T14:00:00Z",
  timezone: "Asia/Muscat",
  course_id: courseId,
  course_name: NAMES[courseId],
});

beforeEach(() => {
  useAuthStore.setState({ user: { id: "t1", name: "Amal", role: "teacher", permissions: [], timezone: "Asia/Muscat" } as unknown as User });
});

describe("reminders banner (AF-046)", () => {
  it("shows no chip when her lines are in one مقرر", async () => {
    reminders = { open_attendance: [openItem("s1", "maryam")], untitled: [untitled("u1", "rA", "maryam")] };
    wrap(<TeachingRemindersBanner role="teacher" />);
    await screen.findByTestId("teaching-reminders");
    expect(screen.queryByTestId("course-chip")).toBeNull();
  });

  it("puts a chip on each line when they span two مقررات", async () => {
    reminders = { open_attendance: [openItem("s1", "maryam")], untitled: [untitled("u1", "rB", "hajj")] };
    wrap(<TeachingRemindersBanner role="teacher" />);
    const open = await screen.findByTestId("banner-open-attendance");
    expect(within(open).getByTestId("course-chip")).toHaveTextContent("سورة مريم");
    expect(within(screen.getByTestId("banner-untitled")).getByTestId("course-chip")).toHaveTextContent("سورة الحج");
  });
});

describe("calendar block (AF-046)", () => {
  it("names the مقرر only when asked", () => {
    const { unmount } = wrap(<SessionBlock session={session("a", "maryam")} />);
    expect(screen.queryByTestId("session-course")).toBeNull();
    expect(screen.getByRole("button").getAttribute("title")).not.toContain("سورة مريم");
    unmount();
    wrap(<SessionBlock session={session("a", "maryam")} showCourse />);
    expect(screen.getByTestId("session-course")).toHaveTextContent("سورة مريم");
    expect(screen.getByRole("button").getAttribute("title")).toContain("سورة مريم");
  });
});

describe("next-session card (AF-046)", () => {
  it("names the مقرر only when asked", () => {
    const next = session("n", "hajj", { status: "scheduled", scheduled_at: "2099-01-01T10:00:00Z" });
    const { unmount } = wrap(<StudentNextSessionCard liveSession={null} nextSession={next} />);
    expect(screen.queryByTestId("course-chip")).toBeNull();
    unmount();
    wrap(<StudentNextSessionCard liveSession={null} nextSession={next} showCourse />);
    expect(screen.getByTestId("course-chip")).toHaveTextContent("سورة الحج");
  });
});

describe("agenda (AF-046)", () => {
  it("shows no chip when the حلقات are in one مقرر (or carry none)", () => {
    calendar = [session("a", "maryam"), session("b", "maryam", { scheduled_at: todayAt(13) }), session("c", null)];
    wrap(<TodayAgenda />);
    expect(screen.getByText("session.halaqahChip Series a")).toBeInTheDocument();
    expect(screen.queryByTestId("course-chip")).toBeNull();
  });

  it("names the مقرر on each حلقة when they span two", () => {
    calendar = [session("a", "maryam"), session("b", "hajj", { scheduled_at: todayAt(13) })];
    wrap(<TodayAgenda />);
    expect(screen.getAllByTestId("course-chip").map((c) => c.textContent)).toEqual(["سورة مريم", "سورة الحج"]);
  });
});
