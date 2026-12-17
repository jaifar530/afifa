// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W4 (ST1, ST2, M8; contract 5, 7): the student's home with
// `course_focus`. Without it (the key absent, or null) the home is exactly
// as before AF-049: the snapshots below were taken on the code before W4.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import type { GuidanceFacts } from "../data/guidance";
import type { RecitationPublic, Room, User } from "../types";
import { course, emptyFacts, roleUser, zeroStudent } from "../test/guidanceFixture";
import { focusComplete, focusNoSurah, focusNotStarted, focusPartly } from "../test/courseFocusFixture";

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

/** Facts of a seated student who has not attended yet: «ابدئي من هنا» is shown. */
function seatedFacts(): GuidanceFacts {
  return emptyFacts("student", {
    open_courses: 1,
    course: course({ state: "registration" }),
    student: {
      ...zeroStudent(),
      ever_seated: true,
      seat: { status: "approved", room_id: "r1", room_name: "سلسلة الأحد", course_id: "c1" },
    },
  });
}

const before = (a: Element, b: Element) => (a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0;

describe("the card «مقرركِ هذا العام» on her home (ST1)", () => {
  it("sits under «ابدئي من هنا» when that card is shown (contract 7)", () => {
    facts = seatedFacts();
    progress = progressBefore({ total_recitations: 0, surahs_covered: [], surah_best_grades: [], course_focus: focusNotStarted() });
    recent = [];
    draw();
    const start = screen.getByTestId("start-here");
    const card = screen.getByTestId("student-course-card");
    expect(before(start, card)).toBe(true);
  });

  it("leads the action zone without «ابدئي من هنا»", () => {
    progress = progressBefore({ course_focus: focusPartly() });
    draw();
    const card = screen.getByTestId("student-course-card");
    expect(card.dataset.stage).toBe("partly");
    // First block of the page body after the header actions.
    const zone = card.parentElement as HTMLElement;
    expect(zone.children[1]).toBe(card);
  });

  it("renders in each state: no سورة, not started, partly, complete", () => {
    for (const [f, stage] of [
      [focusNoSurah(), "noSurah"],
      [focusNotStarted({ state: "running" }), "notStarted"],
      [focusPartly(), "partly"],
      [focusComplete(), "complete"],
    ] as const) {
      progress = progressBefore({ course_focus: f });
      const r = draw();
      expect(screen.getByTestId("student-course-card").dataset.stage, stage).toBe(stage);
      r.unmount();
    }
  });

  it("no seat: no card", () => {
    progress = progressBefore({ course_focus: null });
    draw();
    expect(screen.queryByTestId("student-course-card")).toBeNull();
  });
});

describe("M8: the card replaces «اختاري حلقتك» while her مقرر is offered", () => {
  it("registration or preparing: no choose card", () => {
    for (const state of ["registration", "preparing"] as const) {
      progress = progressBefore({ total_recitations: 0, surahs_covered: [], surah_best_grades: [], course_focus: focusNotStarted({ state }) });
      recent = [];
      const r = draw();
      expect(screen.getByTestId("student-course-card")).toBeInTheDocument();
      expect(screen.queryByTestId("choose-card"), state).toBeNull();
      r.unmount();
    }
  });

  it("running: the choose card stays (it may speak of next year's مقرر)", () => {
    progress = progressBefore({ course_focus: focusPartly({ state: "running" }) });
    draw();
    expect(screen.getByTestId("choose-card")).toBeInTheDocument();
  });

  it("last year's finished مقرر, no series this year: the card, the hero and the choose card", () => {
    rooms = [];
    recent = [];
    progress = progressBefore({ course_focus: focusComplete({ state: "finished" }) });
    draw();
    expect(screen.getByTestId("student-course-card")).toBeInTheDocument();
    expect(screen.getByTestId("student-hero")).toBeInTheDocument();
    expect(screen.getByTestId("choose-card")).toBeInTheDocument();
  });

  it("a seat in the offered مقرر, no series in the list: the card, no hero, no choose card", () => {
    rooms = [];
    recent = [];
    progress = progressBefore({ total_recitations: 0, surahs_covered: [], surah_best_grades: [], course_focus: focusNotStarted() });
    draw();
    expect(screen.getByTestId("student-course-card")).toBeInTheDocument();
    expect(screen.queryByTestId("student-hero")).toBeNull();
    expect(screen.queryByTestId("choose-card")).toBeNull();
  });
});

describe("the ring and the map with a مقرر (ST2 on the home)", () => {
  it("the ring counts the آيات of the سورة and the map rings its square", () => {
    progress = progressBefore({ course_focus: focusPartly() });
    const { container } = draw();
    const ring = screen.getByTestId("home-course-ring");
    expect(ring).toHaveTextContent("recitations.ayahsOfSurah الملك");
    expect(ring).toHaveTextContent("studentHome.course.progress ١٤ | ٣٠");
    expect(container.querySelector("svg text")).toHaveTextContent("14/30");
    expect(screen.queryByText("home.surahsCoveredCount 3")).toBeNull();
    const ringed = container.querySelectorAll("[data-course-surah]");
    expect(ringed).toHaveLength(1);
    expect(ringed[0]).toHaveTextContent("67");
  });

  it("before her first recitation: «خريطتك للقرآن» names the ringed square", () => {
    progress = progressBefore({ total_recitations: 0, surahs_covered: [], surah_best_grades: [], course_focus: focusNotStarted({ state: "running" }) });
    recent = [];
    const { container } = draw();
    expect(screen.getByText("home.quranMapDescriptionCourse")).toBeInTheDocument();
    expect(screen.queryByText("home.quranMapDescription")).toBeNull();
    expect(container.querySelector("[data-course-surah]")).toHaveTextContent("67");
  });

  it("a مقرر with no سورة: the ring, the map and its text as before", () => {
    progress = progressBefore({ course_focus: focusNoSurah() });
    const { container } = draw();
    expect(screen.queryByTestId("home-course-ring")).toBeNull();
    expect(screen.getByText("home.surahsCoveredCount 3")).toBeInTheDocument();
    expect(container.querySelector("[data-course-surah]")).toBeNull();
    expect(within(container).queryByText("home.quranMapDescriptionCourse")).toBeNull();
  });
});

describe("ST4: «خارج المقرر» on her last recitation", () => {
  it("a recitation of another سورة in her series is marked", () => {
    recent = [{ ...REC, surah: 18 }];
    progress = progressBefore({ course_focus: focusPartly() });
    draw();
    expect(screen.getByTestId("outside-course-mark")).toHaveTextContent("recitations.outsideCourseMark");
  });

  it("the مقرر's سورة, or no مقرر: no mark", () => {
    progress = progressBefore({ course_focus: focusPartly() });
    const r = draw();
    expect(screen.queryByTestId("outside-course-mark")).toBeNull();
    r.unmount();
    recent = [{ ...REC, surah: 18 }];
    progress = progressBefore();
    draw();
    expect(screen.queryByTestId("outside-course-mark")).toBeNull();
  });
});
