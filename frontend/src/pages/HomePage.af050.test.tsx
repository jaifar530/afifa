// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-050 (plan 4.4, addendum 5.1, D4, D22): the home pages with «ابدئي من هنا».
// The card leads; while it is shown (unfolded) the set-up blocks step aside;
// folded, gone or without facts, every block is as on `main`.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import type { GuidanceFacts } from "../data/guidance";
import type { Room, User } from "../types";
import { course, emptyFacts, roleUser, zeroScope } from "../test/guidanceFixture";

let currentUser: User = roleUser("teacher");
let facts: GuidanceFacts | undefined;
let rooms: Room[] = [];
let sessionStats = { total: 0, completed: 0, avg_attendance_pct: 0 };

const q = <T,>(data: T) => ({ data, isPending: false, isError: false });

vi.mock("../stores/authStore", () => ({
  useAuthStore: (select: (s: { user: unknown; isLoading: boolean }) => unknown) =>
    select({ user: currentUser, isLoading: false }),
}));
vi.mock("../lib/api", () => ({
  api: { get: async () => ({ data: [] }), post: async () => ({ data: {} }) },
  userFacingApiError: () => "generic error",
}));
vi.mock("../data/guidance", () => ({ useGuidance: () => ({ data: facts }) }));
vi.mock("../data/rooms", () => ({
  useRoomsList: () => q(rooms),
  useRoomsStats: () => q({ active: rooms.length }),
}));
vi.mock("../data/sessions", () => ({
  useUpcomingSessions: () => q([]),
  useMyUpcomingSessions: () => q([]),
  useSessionStats: () => q(sessionStats),
  useSessionsList: () => q({ items: [] }),
  useCreateInstantSession: () => ({ mutate: () => {}, isPending: false }),
}));
vi.mock("../data/recitations", () => ({
  useRecitationsFeed: () => q([]),
  useSessionRecitations: () => q([]),
  useRecitationsStats: () => q({ by_grade: { excellent: 0, good: 0, needs_work: 0, weak: 0 }, recent_count: 0 }),
  useMyNextTarget: () => q(null),
}));
vi.mock("../data/users", () => ({
  useUsersStats: () =>
    q({ total: 3, students: 0, teachers: 0, supervisors: 0, platform_staff: 2, admins: 1 }),
  useStudentProgress: () =>
    q({ total_recitations: 0, surahs_covered: [], surah_best_grades: [], streak_days: 0, grade_distribution: null }),
  useStudentRecitations: () => q([]),
}));
vi.mock("../data/annotations", () => ({ useOpenErrorAnnotations: () => q([]) }));
vi.mock("../contexts/LiveSessionsContext", () => ({ useLiveSessions: () => ({ sessions: [] }) }));
vi.mock("../components/sessions/NewSessionMenu", () => ({ NewSessionMenu: () => <div data-testid="new-session" /> }));
vi.mock("../components/home/TodayAgenda", () => ({ TodayAgenda: () => <div data-testid="agenda" /> }));
vi.mock("../components/home/DemoEntry", () => ({
  DemoEntry: ({ variant }: { variant: string }) => <div data-testid={`demo-${variant}`} />,
}));
vi.mock("../components/home/TeacherActionCard", () => ({
  TeacherActionCard: ({ state }: { state: { kind: string } }) => <div data-testid={`action-${state.kind}`} />,
}));
vi.mock("../components/home/ChooseSeriesHomeCard", () => ({ ChooseSeriesHomeCard: () => <div data-testid="choose-card" /> }));
vi.mock("../components/home/StudentEmptyHero", () => ({ StudentEmptyHero: () => <div data-testid="student-hero" /> }));
vi.mock("../components/home/WhatsNewStrip", () => ({ WhatsNewStrip: () => null }));
vi.mock("../components/home/LiveNowDashboardCard", () => ({ LiveNowDashboardCard: () => null }));
// AF-049 WZ3: the staff card «مقرر العام» reads the admin list (react-query); tested in YearCourseCard.test.tsx.
vi.mock("../components/home/YearCourseCard", () => ({ YearCourseCard: () => null }));
vi.mock("../components/sessions/UpcomingSessionsWidget", () => ({ UpcomingSessionsWidget: () => <div data-testid="upcoming" /> }));
vi.mock("../components/attendance/TeachingRemindersBanner", () => ({ TeachingRemindersBanner: () => null }));
vi.mock("../components/help/VideoGuideButton", () => ({ VideoGuideButton: () => null }));
vi.mock("../components/layout/PageShell", () => ({
  PageShell: ({ children, actions }: { children: React.ReactNode; actions?: React.ReactNode }) => (
    <div>
      <div data-testid="header-actions">{actions}</div>
      {children}
    </div>
  ),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { HomePage } from "./HomePage";

function memoryStorage(): Storage {
  const m = new Map<string, string>();
  return {
    get length() {
      return m.size;
    },
    clear: () => m.clear(),
    getItem: (k) => m.get(k) ?? null,
    key: (i) => [...m.keys()][i] ?? null,
    removeItem: (k) => void m.delete(k),
    setItem: (k, v) => void m.set(k, String(v)),
  };
}

const draw = () =>
  render(
    <MemoryRouter>
      <HomePage />
    </MemoryRouter>,
  );

beforeEach(() => {
  vi.stubGlobal("localStorage", memoryStorage());
  rooms = [];
  sessionStats = { total: 0, completed: 0, avg_attendance_pct: 0 };
});

describe("أميرة's home", () => {
  beforeEach(() => {
    currentUser = roleUser("teacher");
  });

  it("brand-new: the card leads; no «حلقة جديدة», no agenda, no demo card", () => {
    facts = emptyFacts("teacher", { open_courses: 1, course: course() });
    draw();
    expect(screen.getByTestId("start-here")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "guidance.steps.teacher.series.action" })).toHaveAttribute("href", "/my-series");
    expect(screen.queryByTestId("new-session")).toBeNull();
    expect(screen.queryByTestId("agenda")).toBeNull();
    expect(screen.queryByTestId("demo-card")).toBeNull();
  });

  it("the same أميرة with the card folded: the blocks are back", () => {
    facts = emptyFacts("teacher", { open_courses: 1, course: course() });
    localStorage.setItem(`afifa.startHere.v1.${currentUser.id}`, "y1");
    draw();
    expect(screen.getByTestId("start-here").dataset.folded).toBe("true");
    expect(screen.getByTestId("new-session")).toBeInTheDocument();
    expect(screen.getByTestId("agenda")).toBeInTheDocument();
    expect(screen.getByTestId("demo-card")).toBeInTheDocument();
  });

  it("an أميرة who already has a series (a free حلقة) keeps every block, with the card", () => {
    facts = emptyFacts("teacher", { open_courses: 1, course: course() });
    rooms = [{ id: "r1", teacher_id: currentUser.id, is_active: true, enrolled_count: 0, name: "free" } as Room];
    draw();
    expect(screen.getByTestId("start-here")).toBeInTheDocument();
    expect(screen.getByTestId("new-session")).toBeInTheDocument();
    expect(screen.getByTestId("agenda")).toBeInTheDocument();
    expect(screen.getByTestId("action-invite")).toBeInTheDocument();
  });

  it("no facts (the request failed): today's page, every block present", () => {
    facts = undefined;
    draw();
    expect(screen.queryByTestId("start-here")).toBeNull();
    expect(screen.getByTestId("new-session")).toBeInTheDocument();
    expect(screen.getByTestId("agenda")).toBeInTheDocument();
    expect(screen.getByTestId("demo-card")).toBeInTheDocument();
  });

  it("upstream's session-first checklist is gone in every case (D10)", () => {
    facts = undefined;
    rooms = [{ id: "r1", teacher_id: currentUser.id, is_active: true, enrolled_count: 0, name: "free" } as Room];
    sessionStats = { total: 2, completed: 0, avg_attendance_pct: 0 };
    draw();
    expect(screen.queryByText("home.gettingStartedTitle")).toBeNull();
  });
});

describe("student's home", () => {
  beforeEach(() => {
    currentUser = roleUser("student");
  });

  it("no مقرر: the card, no hero and no choose card", () => {
    facts = emptyFacts("student");
    draw();
    expect(screen.getByTestId("start-here")).toBeInTheDocument();
    expect(screen.getByText("guidance.steps.student.choose.noCourse")).toBeInTheDocument();
    expect(screen.queryByTestId("student-hero")).toBeNull();
    expect(screen.queryByTestId("choose-card")).toBeNull();
  });

  it("no facts: today's hero and choose card", () => {
    facts = undefined;
    draw();
    expect(screen.getByTestId("student-hero")).toBeInTheDocument();
    expect(screen.getByTestId("choose-card")).toBeInTheDocument();
  });
});

describe("staff home", () => {
  it("empty platform: the card first, no zero tiles, no empty «الحلقات القادمة»", () => {
    currentUser = roleUser("platform_staff");
    facts = emptyFacts("platform_staff");
    draw();
    expect(screen.getByTestId("start-here")).toBeInTheDocument();
    // AF-049 (contract 7): the set-up wizard.
    expect(screen.getByRole("link", { name: "guidance.steps.staff.year.actionCreate" })).toHaveAttribute(
      "href",
      "/admin/courses/setup",
    );
    expect(screen.queryByText("home.students")).toBeNull();
    expect(screen.getByText("home.platformStaff")).toBeInTheDocument();
    expect(screen.queryByTestId("upcoming")).toBeNull();
  });

  it("set up (no card): every tile and the coming حلقات, as on main", () => {
    currentUser = roleUser("admin");
    facts = emptyFacts("admin", {
      open_courses: 1,
      course: course({ state: "registration" }),
      platform: { courses_draft: 0, draft_course_id: null, teachers: 4, supervisors: 1, students: 0, teachers_unassigned: 0, certificate_templates: 1 },
      scope: { ...zeroScope(), teachers: 4, series_offered: 2, sessions: 20 },
    });
    draw();
    expect(screen.queryByTestId("start-here")).toBeNull();
    expect(screen.getByText("home.students")).toBeInTheDocument();
    expect(screen.getByTestId("upcoming")).toBeInTheDocument();
  });
});
