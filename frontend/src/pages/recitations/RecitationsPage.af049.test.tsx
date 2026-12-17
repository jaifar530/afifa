// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W4 (ST4, D13): «سجل التلاوات» marks a student's own rows of another
// سورة in her مقرر's series «خارج المقرر», from one request (her progress),
// never one per row. Staff pages do not ask for it.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import type { RecitationPublic, User } from "../../types";
import { roleUser } from "../../test/guidanceFixture";
import { focusNoSurah, focusPartly } from "../../test/courseFocusFixture";

let currentUser: User = roleUser("student");
let rows: RecitationPublic[] = [];
let progress: Record<string, unknown> | undefined;
const progressCalls: [string | undefined, boolean | undefined][] = [];

const q = <T,>(data: T) => ({ data, isPending: false, isError: false, isPlaceholderData: false });

vi.mock("../../stores/authStore", () => ({
  useAuthStore: (select: (s: { user: unknown; isLoading: boolean }) => unknown) =>
    select({ user: currentUser, isLoading: false }),
}));
vi.mock("../../lib/api", () => ({
  api: { get: async () => ({ data: [] }), post: async () => ({ data: {} }) },
  userFacingApiError: () => "generic error",
}));
vi.mock("../../data/guidance", () => ({ useGuidance: () => ({ data: undefined }) }));
vi.mock("../../data/recitations", () => ({
  useRecitationsList: () => q(rows),
  useRecitationsStats: () => q(null),
  useDeleteRecitation: () => ({ mutate: () => {}, isPending: false }),
}));
vi.mock("../../data/users", () => ({
  useStudentProgress: (id: string | undefined, enabled?: boolean) => {
    progressCalls.push([id, enabled]);
    return q(enabled ? progress : undefined);
  },
}));
vi.mock("../../data/rooms", () => ({ useTeacherScopedStudents: () => q([]), useRoomsList: () => q([]) }));
vi.mock("../../components/recitations/AyahRangeAudioButton", () => ({ AyahRangeAudioButton: () => null }));
vi.mock("../../components/recitations/RecitationFormModal", () => ({ RecitationFormModal: () => null }));
vi.mock("../../components/recitations/DeleteRecitationModal", () => ({ DeleteRecitationModal: () => null }));
vi.mock("../../components/recitations/FilterSheet", () => ({ FilterSheet: () => null }));
vi.mock("../../components/recitations/SurahPicker", () => ({ SurahPicker: () => null }));
vi.mock("../../components/supervision/SupervisorViewBanner", () => ({ SupervisorRecordsBanner: () => null }));
vi.mock("../../components/layout/PageShell", () => ({
  PageShell: ({ children }: { children: React.ReactNode }) => <div>{children}</div>,
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { RecitationsPage } from "./RecitationsPage";

const row = (id: string, room_id: string | null, surah: number): RecitationPublic => ({
  id,
  student_id: "student-1",
  student_name: "طالبة",
  room_id,
  room_name: room_id,
  session_id: null,
  surah,
  ayah_start: 1,
  ayah_end: 3,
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
});

const draw = () =>
  render(
    <MemoryRouter>
      <RecitationsPage />
    </MemoryRouter>,
  );

beforeEach(() => {
  currentUser = roleUser("student");
  rows = [row("a", "r1", 67), row("b", "r1", 18), row("c", "free", 18)];
  progress = { course_focus: focusPartly() };
  progressCalls.length = 0;
});

describe("«سجل التلاوات» and «خارج المقرر» (ST4)", () => {
  it("a student: only her row of another سورة in her series is marked", () => {
    draw();
    const marks = screen.getAllByTestId("outside-course-mark");
    expect(marks.length).toBeGreaterThan(0);
    // Each mark sits under the سورة of row b (18, in her series); none under 67 or the free room's row.
    for (const m of marks) expect(m.parentElement?.textContent).toMatch(/^18\. /);
    const rowsWithMark = new Set(marks.map((m) => m.closest("tr")));
    expect(rowsWithMark.size).toBe(1);
    // One progress request for the page, for her own id.
    expect(progressCalls.every(([id, enabled]) => id === currentUser.id && enabled === true)).toBe(true);
  });

  it("a student with no مقرر, or a مقرر with no سورة: no mark", () => {
    progress = { course_focus: null };
    const r = draw();
    expect(screen.queryByTestId("outside-course-mark")).toBeNull();
    r.unmount();
    progress = { course_focus: focusNoSurah() };
    draw();
    expect(screen.queryByTestId("outside-course-mark")).toBeNull();
  });

  it("staff: the progress request stays off and nothing is marked", () => {
    currentUser = roleUser("platform_staff");
    draw();
    expect(screen.queryByTestId("outside-course-mark")).toBeNull();
    expect(progressCalls.every(([, enabled]) => enabled === false)).toBe(true);
  });
});
