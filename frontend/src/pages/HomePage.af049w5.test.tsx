// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 WZ3 on the staff home (contract 7, AF-050 addendum 5.1): «ابدئي من
// هنا» first; the card «مقرر العام» under it. While the start card is shown
// the card's "none" and draft states are not drawn; its later states are.
// Folded (or gone), the card says "none" itself.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { Course } from "../data/courses";
import type { GuidanceFacts } from "../data/guidance";
import { useAuthStore } from "../stores/authStore";
import { course as guidanceCourse, emptyFacts, roleUser, zeroPlatform, zeroScope } from "../test/guidanceFixture";

let facts: GuidanceFacts | undefined;
let courses: Course[] = [];
const get = vi.fn(async (url: string) => {
  if (url === "admin/courses") return { data: courses };
  if (url === "admin/course-settings") return { data: { parallel_courses: false, teacher_course_limit: 1, series_approval: false } };
  return Promise.reject({ isAxiosError: true, response: { status: 404, data: { error: "not_found" } } });
});
vi.mock("../lib/api", () => ({
  api: { get: (url: string) => get(url), post: async () => ({ data: {} }) },
  userFacingApiError: () => "generic error",
}));
vi.mock("../data/guidance", () => ({ useGuidance: () => ({ data: facts, isPending: false }) }));
vi.mock("../data/users", () => ({
  useUsersStats: () => ({
    data: { total: 3, students: 0, teachers: 0, supervisors: 0, platform_staff: 2, admins: 1 },
    isPending: false,
  }),
  useStudentProgress: () => ({ data: undefined, isPending: true }),
  useStudentRecitations: () => ({ data: [], isPending: false }),
}));
vi.mock("../contexts/LiveSessionsContext", () => ({ useLiveSessions: () => ({ sessions: [] }) }));
vi.mock("../components/home/WhatsNewStrip", () => ({ WhatsNewStrip: () => null }));
vi.mock("../components/home/LiveNowDashboardCard", () => ({ LiveNowDashboardCard: () => null }));
vi.mock("../components/sessions/UpcomingSessionsWidget", () => ({ UpcomingSessionsWidget: () => <div data-testid="upcoming" /> }));
vi.mock("../components/help/VideoGuideButton", () => ({ VideoGuideButton: () => null }));
vi.mock("../components/layout/PageShell", () => ({
  PageShell: ({ children }: { children: React.ReactNode }) => <div>{children}</div>,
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

function adminCourse(over: Partial<Course> = {}): Course {
  return {
    id: "c1",
    name_ar: "سورة الملك",
    name_en: null,
    surah: 67,
    academic_year: "1448",
    academic_year_id: "y1",
    timezone: "Asia/Muscat",
    registration_opens_at: "2027-01-10T04:00:00Z",
    registration_closes_at: "2027-01-20T19:59:00Z",
    teaching_starts_on: "2027-01-24",
    teaching_ends_on: "2027-05-30",
    default_capacity: 15,
    default_duration_minutes: 60,
    late_after_minutes: 10,
    attendance_reminder_after_minutes: 60,
    attendance_notice_hour: 8,
    teacher_attendance_edit_days: 7,
    attendance_certificate_percent: 75,
    published_at: "2026-12-01T00:00:00Z",
    archived_at: null,
    state: "preparing",
    last_day_to_add: "2027-01-09",
    breaks: [],
    totals: { teachers_total: 4, teachers_confirmed: 1, series_confirmed: 1, series_draft: 0, seats_total: 15, enrolled_total: 0 },
    ...over,
  };
}

function draw() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <HomePage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  vi.stubGlobal("localStorage", memoryStorage());
  get.mockClear();
  courses = [];
  useAuthStore.setState({ user: roleUser("platform_staff"), isLoading: false });
});

describe("staff home: «مقرر العام» under «ابدئي من هنا»", () => {
  it("empty platform: the start card says «جهّزي مقرر العام»; the card draws no «none» state", async () => {
    facts = emptyFacts("platform_staff");
    draw();
    expect(screen.getByTestId("start-here")).toBeInTheDocument();
    await waitFor(() => expect(get).toHaveBeenCalledWith("admin/course-settings"));
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByTestId("year-course-card")).toBeNull();
  });

  it("a draft and the start card: the draft row waits", async () => {
    facts = emptyFacts("platform_staff", { platform: { ...zeroPlatform(), courses_draft: 1, draft_course_id: "c1" } });
    courses = [adminCourse({ state: "draft", published_at: null })];
    draw();
    expect(screen.getByTestId("start-here")).toBeInTheDocument();
    await waitFor(() => expect(get).toHaveBeenCalledWith("admin/course-settings"));
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByTestId("year-course-card")).toBeNull();
  });

  it("the start card folded: the card itself says «لم يُعدّ مقرر هذا العام بعد.»", async () => {
    facts = emptyFacts("platform_staff");
    localStorage.setItem(`afifa.startHere.v1.${roleUser("platform_staff").id}`, "none");
    draw();
    expect(screen.getByTestId("start-here").dataset.folded).toBe("true");
    const card = await screen.findByTestId("year-course-card");
    expect(within(card).getByTestId("year-course-none")).toBeInTheDocument();
  });

  it("the أميرات adding their series: the card renders under the start card", async () => {
    facts = emptyFacts("platform_staff", {
      open_courses: 1,
      course: guidanceCourse({ state: "preparing" }),
      platform: { ...zeroPlatform(), teachers: 4 },
      scope: { ...zeroScope(), teachers: 4, teachers_with_series: 1 },
    });
    courses = [adminCourse()];
    draw();
    const start = screen.getByTestId("start-here");
    const card = await screen.findByTestId("year-course-card");
    expect(within(card).getByTestId("year-course-row").dataset.kind).toBe("preparing");
    // Under it, in the page order.
    expect(start.compareDocumentPosition(card) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  });
});
