// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W4 (ST1, ST2, M8; contract 5, 7): the student's home with
// `course_focus`. Without it (the key absent, or null) the home is exactly
// as before AF-049: the snapshots below were taken on the code before W4.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import type { GuidanceFacts } from "../data/guidance";
import type { RecitationPublic, Room, User } from "../types";
import { roleUser } from "../test/guidanceFixture";

let currentUser: User = roleUser("student");
let facts: GuidanceFacts | undefined;
let rooms: Room[] = [];
let progress: Record<string, unknown> = {};
let recent: RecitationPublic[] = [];

const q = <T,>(data: T) => ({ data, isPending: false, isError: false });

vi.mock("../stores/authStore", () => ({
  useAuthStore: (select: (s: { user: unknown; isLoading: boolean }) => unknown) =>
    select({ user: currentUser, isLoading: false }),
}));
vi.mock("../lib/api", () => ({
  api: { get: async () => ({ data: [] }), post: async () => ({ data: {} }) },
  userFacingApiError: () => "generic error",
}));
vi.mock("../hooks/useLocaleDate", () => ({
  useLocaleDate: () => ({
    medium: (d: string) => `medium(${d})`,
    mediumTime: (d: string) => `mediumTime(${d})`,
    timeShort: (d: string) => `timeShort(${d})`,
    shortWeekdayDate: (d: string) => `shortWeekdayDate(${d})`,
    weekdayDate: (d: string) => `weekdayDate(${d})`,
    full: (d: string) => `full(${d})`,
  }),
}));
vi.mock("../data/guidance", () => ({ useGuidance: () => ({ data: facts }) }));
vi.mock("../data/rooms", () => ({
  useRoomsList: (key: string) => q(key === "student-home-enrolled" ? rooms : []),
  useRoomsStats: () => q({ active: rooms.length }),
}));
vi.mock("../data/sessions", () => ({
  useUpcomingSessions: () => q([]),
  useSessionStats: () => q({ total: 0, completed: 0, avg_attendance_pct: 0 }),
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
  useUsersStats: () => q({ total: 0, students: 0, teachers: 0, supervisors: 0, platform_staff: 0, admins: 0 }),
  useStudentProgress: () => q(progress),
  useStudentRecitations: () => q(recent),
}));
vi.mock("../data/annotations", () => ({ useOpenErrorAnnotations: () => q([]) }));
vi.mock("../contexts/LiveSessionsContext", () => ({ useLiveSessions: () => ({ sessions: [] }) }));
vi.mock("../components/home/ChooseSeriesHomeCard", () => ({ ChooseSeriesHomeCard: () => <div data-testid="choose-card" /> }));
vi.mock("../components/home/StudentEmptyHero", () => ({ StudentEmptyHero: () => <div data-testid="student-hero" /> }));
vi.mock("../components/home/WhatsNewStrip", () => ({ WhatsNewStrip: () => null }));
vi.mock("../components/home/LiveNowDashboardCard", () => ({ LiveNowDashboardCard: () => null }));
vi.mock("../components/help/VideoGuideButton", () => ({ VideoGuideButton: () => null }));
vi.mock("../components/recitations/AyahRangeAudioButton", () => ({ AyahRangeAudioButton: () => <span data-testid="audio" /> }));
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

const ROOM = {
  id: "r1",
  name: "سلسلة الأحد",
  teacher_id: "t1",
  teacher_name: "أميرة",
  riwaya: "hafs",
  is_active: true,
  enrolled_count: 3,
  max_students: 10,
  course_id: "c1",
  course_name: "سورة الملك",
  course_surah: 67,
} as unknown as Room;

const REC: RecitationPublic = {
  id: "rec1",
  student_id: "student-1",
  student_name: "طالبة",
  room_id: "r1",
  room_name: "سلسلة الأحد",
  session_id: null,
  surah: 67,
  ayah_start: 1,
  ayah_end: 5,
  grade: "good",
  teacher_notes: null,
  teacher_id: "t1",
  teacher_name: "أميرة",
  recording_path: null,
  created_at: "2026-12-01T12:00:00Z",
  riwaya: "hafs",
  turn_type: "dars",
  pages_count: null,
  star_rating: null,
  order_index: 0,
  plan_status: null,
};

/** The progress answer as before AF-049 (no `course_focus` key). */
function progressBefore(over: Record<string, unknown> = {}): Record<string, unknown> {
  return {
    student_name: "طالبة",
    total_recitations: 5,
    surahs_covered: [1, 67, 112],
    surah_best_grades: [
      { surah: 1, best_grade: "good" },
      { surah: 67, best_grade: "excellent" },
      { surah: 112, best_grade: null },
    ],
    grade_distribution: { excellent: 2, good: 2, needs_work: 1, weak: 0 },
    recent_recitations: 2,
    last_recitation_date: "2026-12-01T12:00:00Z",
    streak_days: 3,
    ...over,
  };
}

beforeEach(() => {
  vi.stubGlobal("localStorage", memoryStorage());
  currentUser = roleUser("student");
  facts = undefined;
  rooms = [ROOM];
  recent = [REC];
  progress = progressBefore();
});

describe("the student's home without course_focus is exactly as before AF-049", () => {
  it("with recitations: the ring out of 114, the map, the choose card", () => {
    const absent = draw();
    expect(absent.container.innerHTML).toMatchSnapshot();
    const html = absent.container.innerHTML;
    absent.unmount();
    progress = progressBefore({ course_focus: null });
    expect(draw().container.innerHTML).toBe(html);
  });

  it("with a series and no recitation yet: «خريطتك للقرآن» as today", () => {
    progress = progressBefore({ total_recitations: 0, surahs_covered: [], surah_best_grades: [] });
    recent = [];
    const absent = draw();
    expect(absent.container.innerHTML).toMatchSnapshot();
    const html = absent.container.innerHTML;
    absent.unmount();
    progress = progressBefore({ total_recitations: 0, surahs_covered: [], surah_best_grades: [], course_focus: null });
    expect(draw().container.innerHTML).toBe(html);
  });

  it("with no series: the hero and the choose card", () => {
    rooms = [];
    recent = [];
    progress = progressBefore({ total_recitations: 0, surahs_covered: [], surah_best_grades: [] });
    const absent = draw();
    expect(absent.container.innerHTML).toMatchSnapshot();
    const html = absent.container.innerHTML;
    absent.unmount();
    progress = progressBefore({ total_recitations: 0, surahs_covered: [], surah_best_grades: [], course_focus: null });
    expect(draw().container.innerHTML).toBe(html);
  });
});
