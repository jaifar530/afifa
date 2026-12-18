// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W4 (ST2; contract 5): her progress page with `course_focus`.
// Without it (the key absent, or null) the page is exactly as before AF-049:
// the snapshots below were taken on the code before W4.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { RecitationPublic, User } from "../../types";
import { roleUser } from "../../test/guidanceFixture";
import { focusComplete, focusNoSurah, focusNotStarted, focusPartly } from "../../test/courseFocusFixture";

let currentUser: User = roleUser("student");
let progress: Record<string, unknown> = {};
let recent: RecitationPublic[] = [];

const q = <T,>(data: T) => ({ data, isPending: false, isError: false, error: null });

vi.mock("../../stores/authStore", () => ({
  useAuthStore: (select: (s: { user: unknown; isLoading: boolean }) => unknown) =>
    select({ user: currentUser, isLoading: false }),
}));
vi.mock("../../lib/api", () => ({
  api: { get: async () => ({ data: [] }), post: async () => ({ data: {} }) },
  userFacingApiError: () => "generic error",
}));
vi.mock("../../hooks/useLocaleDate", () => ({
  useLocaleDate: () => ({
    medium: (d: string) => `medium(${d})`,
    mediumTime: (d: string) => `mediumTime(${d})`,
    timeShort: (d: string) => `timeShort(${d})`,
    shortWeekdayDate: (d: string) => `shortWeekdayDate(${d})`,
    weekdayDate: (d: string) => `weekdayDate(${d})`,
    full: (d: string) => `full(${d})`,
  }),
}));
vi.mock("../../data/users", () => ({
  useStudentProgress: () => q(progress),
  useStudentRecitations: () => q(recent),
}));
vi.mock("../../components/recitations/AyahRangeAudioButton", () => ({
  AyahRangeAudioButton: () => <span data-testid="audio" />,
}));
vi.mock("../../components/layout/PageShell", () => ({
  PageShell: ({
    children,
    title,
    description,
  }: {
    children: React.ReactNode;
    title?: React.ReactNode;
    description?: React.ReactNode;
  }) => (
    <div>
      <h1>{title}</h1>
      <p data-testid="description">{description}</p>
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

import { StudentProgressPage } from "./StudentProgressPage";

const STUDENT_ID = "student-1";

const draw = (id = STUDENT_ID) =>
  render(
    <MemoryRouter initialEntries={[`/students/${id}/progress`]}>
      <Routes>
        <Route path="/students/:id/progress" element={<StudentProgressPage />} />
      </Routes>
    </MemoryRouter>,
  );

const REC: RecitationPublic = {
  id: "rec1",
  student_id: STUDENT_ID,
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
  currentUser = roleUser("student");
  recent = [REC];
  progress = progressBefore();
});

describe("her progress page without course_focus is exactly as before AF-049", () => {
  it("with recitations: «السور المقروءة N / 114», the grades, the map, the last ten", () => {
    const absent = draw();
    expect(absent.container.innerHTML).toMatchSnapshot();
    const html = absent.container.innerHTML;
    absent.unmount();
    progress = progressBefore({ course_focus: null });
    expect(draw().container.innerHTML).toBe(html);
  });

  it("with no recitation: the empty state", () => {
    progress = progressBefore({ total_recitations: 0, surahs_covered: [], surah_best_grades: [], last_recitation_date: null });
    recent = [];
    const absent = draw();
    expect(absent.container.innerHTML).toMatchSnapshot();
    const html = absent.container.innerHTML;
    absent.unmount();
    progress = progressBefore({
      total_recitations: 0,
      surahs_covered: [],
      surah_best_grades: [],
      last_recitation_date: null,
      course_focus: null,
    });
    expect(draw().container.innerHTML).toBe(html);
  });

  it("seen by مشرفة المنصة: the same page", () => {
    currentUser = roleUser("platform_staff");
    const absent = draw();
    expect(absent.container.innerHTML).toMatchSnapshot();
  });
});

describe("«تقدّمكِ في سورة المقرر» on her progress page (ST2)", () => {
  it("her own page: the section first, the آيات tile, the ringed square, other سور", () => {
    progress = progressBefore({ course_focus: focusPartly() });
    const { container } = draw();
    const section = screen.getByTestId("course-progress");
    expect(section.dataset.stage).toBe("partly");
    expect(within(section).getByRole("heading", { name: "recitations.progressInCourse" })).toBeInTheDocument();
    expect(section).toHaveTextContent("courses.courseTitleWithYear سورة الملك | 1448");
    expect(within(section).getByTestId("course-progress-figures")).toHaveTextContent(
      "studentHome.course.progress ١٤ | ٣٠ | 30 · recitations.reachedAyah ١٤ · studentHome.course.lastGrade recitations.good",
    );
    const grades = within(section).getByTestId("course-progress-grades");
    expect(grades).toHaveTextContent("recitations.progressInCourseGrades:");
    expect(grades).toHaveTextContent("recitations.excellent: ١");
    expect(grades).toHaveTextContent("recitations.good: ٢");
    expect(grades).toHaveTextContent("recitations.needsWork: ٠");
    expect(grades).toHaveTextContent("recitations.weak: ٠");
    expect(within(section).getByTestId("course-progress-other")).toHaveTextContent("recitations.otherSurahs ١");
    expect(within(section).getByRole("progressbar")).toHaveAttribute("aria-valuenow", "14");
    expect(within(section).queryByTestId("course-progress-note")).toBeNull();
    // The tile «السور المقروءة N / 114» becomes the آيات of the سورة.
    const tile = screen.getByTestId("tile-course-ayahs");
    expect(tile).toHaveTextContent("recitations.ayahsOfSurah الملك");
    expect(tile).toHaveTextContent("14 / 30");
    expect(container.textContent).not.toContain("3 / 114");
    // The section comes before the tiles.
    expect(section.compareDocumentPosition(tile) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    // The whole-Quran figures stay below: the grades of all time and the 114 map with the مقرر's square ringed.
    expect(screen.getByText("recitations.excellent: 2")).toBeInTheDocument();
    const ringed = container.querySelectorAll("[data-course-surah]");
    expect(ringed).toHaveLength(1);
    expect(ringed[0]).toHaveTextContent("67");
  });

  it("staff open her page: «تقدّمها», the آية of the total", () => {
    currentUser = roleUser("platform_staff");
    progress = progressBefore({ course_focus: focusPartly() });
    draw();
    const section = screen.getByTestId("course-progress");
    expect(within(section).getByRole("heading", { name: "recitations.progressInCourseHers" })).toBeInTheDocument();
    expect(within(section).getByTestId("course-progress-figures")).toHaveTextContent("recitations.reachedAyahHers ١٤ | ٣٠");
  });

  it("not started, no recitation at all: the section above the empty state", () => {
    progress = progressBefore({
      total_recitations: 0,
      surahs_covered: [],
      surah_best_grades: [],
      last_recitation_date: null,
      course_focus: focusNotStarted({ state: "running" }),
    });
    recent = [];
    draw();
    const section = screen.getByTestId("course-progress");
    expect(section.dataset.stage).toBe("notStarted");
    expect(within(section).getByTestId("course-progress-note")).toHaveTextContent("recitations.progressInCourseNotStarted");
    expect(within(section).getByTestId("course-progress-figures")).toHaveTextContent("studentHome.course.progress ٠ | ٣٠");
    expect(within(section).getByTestId("course-progress-figures")).not.toHaveTextContent("reachedAyah");
    expect(screen.getByText("recitations.progressEmptyTitle")).toBeInTheDocument();
    expect(screen.getByTestId("tile-course-ayahs")).toHaveTextContent("0 / 30");
  });

  it("not started, seen by staff: her wording", () => {
    currentUser = roleUser("platform_staff");
    progress = progressBefore({ course_focus: focusNotStarted({ state: "running" }) });
    draw();
    expect(screen.getByTestId("course-progress-note")).toHaveTextContent("recitations.progressInCourseNotStartedHers");
  });

  it("complete: the whole سورة", () => {
    progress = progressBefore({ course_focus: focusComplete() });
    draw();
    const section = screen.getByTestId("course-progress");
    expect(section.dataset.stage).toBe("complete");
    expect(within(section).getByTestId("course-progress-note")).toHaveTextContent("recitations.progressInCourseDone");
    expect(screen.getByTestId("tile-course-ayahs")).toHaveTextContent("30 / 30");
  });

  it("a مقرر with no سورة: the page as before", () => {
    progress = progressBefore({ course_focus: null });
    const none = draw();
    const html = none.container.innerHTML;
    none.unmount();
    progress = progressBefore({ course_focus: focusNoSurah() });
    expect(draw().container.innerHTML).toBe(html);
  });
});

describe("ST4: «خارج المقرر» in «آخر التلاوات»", () => {
  it("marks her rows of another سورة in her series, for her and for staff", () => {
    recent = [REC, { ...REC, id: "rec2", surah: 18 }, { ...REC, id: "rec3", surah: 18, room_id: "free" }];
    progress = progressBefore({ course_focus: focusPartly() });
    const r = draw();
    expect(screen.getAllByTestId("outside-course-mark")).toHaveLength(1);
    r.unmount();
    currentUser = roleUser("platform_staff");
    draw();
    expect(screen.getAllByTestId("outside-course-mark")).toHaveLength(1);
  });

  it("no مقرر: no mark", () => {
    recent = [{ ...REC, surah: 18 }];
    draw();
    expect(screen.queryByTestId("outside-course-mark")).toBeNull();
  });
});

// AF-052 fix 3: the "N / M" tiles are LTR isolates so an RTL page shows
// «24 / 30», covered first. jsdom cannot lay out bidi text: these tests pin
// the markup; only a browser confirms the visual order.
describe("the tiles' N / M figures are LTR isolates (AF-052 fix 3)", () => {
  it("«آيات سورة …»: covered / total inside <bdi dir=ltr>", () => {
    progress = progressBefore({ course_focus: focusPartly() });
    draw();
    const fraction = within(screen.getByTestId("tile-course-ayahs")).getByTestId("fraction");
    expect(fraction.tagName).toBe("BDI");
    expect(fraction).toHaveAttribute("dir", "ltr");
    expect(fraction.textContent).toBe("14 / 30");
  });

  it("«السور المقروءة … / 114» too", () => {
    progress = progressBefore({ course_focus: null });
    draw();
    const fraction = screen.getByTestId("fraction");
    expect(fraction.tagName).toBe("BDI");
    expect(fraction).toHaveAttribute("dir", "ltr");
    expect(fraction.textContent).toMatch(/^\d+ \/ 114$/);
  });
});
