// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W4 (ST2; contract 5): her progress page with `course_focus`.
// Without it (the key absent, or null) the page is exactly as before AF-049:
// the snapshots below were taken on the code before W4.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { RecitationPublic, User } from "../../types";
import { roleUser } from "../../test/guidanceFixture";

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
