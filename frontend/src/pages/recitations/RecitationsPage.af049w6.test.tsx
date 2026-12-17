// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W6 (T8): «سجل التلاوات» offers a one-tap «سورة المقرر فقط» when the
// user's series share one سورة: the أميرة's own series, the مشرفة's series in
// scope (the rooms list), the student's own مقرر (her progress, already
// loaded). It sets the list's سورة filter; a second tap clears it. With
// several سور, or none, there is no chip.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import type { User } from "../../types";
import { roleUser } from "../../test/guidanceFixture";

/** The role with `students_list`, as the server grants it to أميرات and مشرفات (authz matrix). */
const staff = (role: "teacher" | "supervisor"): User => {
  const u = roleUser(role);
  return { ...u, permissions: [...(u.permissions ?? []), "students_list"] } as User;
};
import { focusNoSurah, focusPartly } from "../../test/courseFocusFixture";

let currentUser: User = roleUser("student");
let rooms: { id: string; course_surah?: number | null; is_active?: boolean }[] = [];
let progress: Record<string, unknown> | undefined;
const listCalls: { surah?: number }[] = [];
const roomsCalls: { key: string; enabled?: boolean }[] = [];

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
  useRecitationsList: (params: { surah?: number }) => {
    listCalls.push(params);
    return q([]);
  },
  useRecitationsStats: () => q(null),
  useDeleteRecitation: () => ({ mutate: () => {}, isPending: false }),
}));
vi.mock("../../data/users", () => ({
  useStudentProgress: (_id: string | undefined, enabled?: boolean) => q(enabled ? progress : undefined),
}));
vi.mock("../../data/rooms", () => ({
  useTeacherScopedStudents: () => q([]),
  useRoomsList: (key: string, _params: unknown, opts?: { enabled?: boolean }) => {
    roomsCalls.push({ key, enabled: opts?.enabled });
    return q(opts?.enabled === false ? undefined : rooms);
  },
}));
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

const draw = () =>
  render(
    <MemoryRouter>
      <RecitationsPage />
    </MemoryRouter>,
  );

const lastSurah = () => listCalls[listCalls.length - 1]?.surah;

beforeEach(() => {
  currentUser = staff("teacher");
  rooms = [];
  progress = undefined;
  listCalls.length = 0;
  roomsCalls.length = 0;
});

describe("«سورة المقرر فقط» (T8)", () => {
  it("the أميرة's series all of سورة الملك: one tap filters by 67, a second clears", () => {
    rooms = [
      { id: "r1", course_surah: 67 },
      { id: "r2", course_surah: 67 },
      { id: "free", course_surah: null },
    ];
    draw();
    const chip = screen.getByTestId("only-course-surah");
    expect(chip).toHaveTextContent("recitations.onlyCourseSurah");
    expect(chip).toHaveAttribute("aria-pressed", "false");
    expect(lastSurah()).toBeUndefined();
    fireEvent.click(chip);
    expect(lastSurah()).toBe(67);
    expect(screen.getByTestId("only-course-surah")).toHaveAttribute("aria-pressed", "true");
    fireEvent.click(screen.getByTestId("only-course-surah"));
    expect(lastSurah()).toBeUndefined();
    // Her scope's rooms, under the recitation form's key.
    expect(roomsCalls.some((c) => c.key === `teacher:${currentUser.id}` && c.enabled === true)).toBe(true);
  });

  it("series of two سور (this year's and an older one still active): no chip", () => {
    rooms = [
      { id: "r1", course_surah: 67 },
      { id: "r2", course_surah: 36 },
    ];
    draw();
    expect(screen.queryByTestId("only-course-surah")).toBeNull();
  });

  it("an archived series of another سورة does not count; only free series: no chip", () => {
    rooms = [
      { id: "r1", course_surah: 67 },
      { id: "old", course_surah: 36, is_active: false },
    ];
    const r = draw();
    expect(screen.getByTestId("only-course-surah")).toBeInTheDocument();
    r.unmount();
    rooms = [{ id: "free", course_surah: null }];
    draw();
    expect(screen.queryByTestId("only-course-surah")).toBeNull();
  });

  it("a مشرفة: her أميرات' series in scope (the rooms list) decide it", () => {
    currentUser = staff("supervisor");
    rooms = [
      { id: "a", course_surah: 67 },
      { id: "b", course_surah: 67 },
    ];
    draw();
    fireEvent.click(screen.getByTestId("only-course-surah"));
    expect(lastSurah()).toBe(67);
  });

  it("a student: from her own مقرر (no rooms request); none with no مقرر or a مقرر with no سورة", () => {
    currentUser = roleUser("student");
    progress = { course_focus: focusPartly() };
    const r = draw();
    fireEvent.click(screen.getByTestId("only-course-surah"));
    expect(lastSurah()).toBe(67);
    expect(roomsCalls.every((c) => c.enabled === false)).toBe(true);
    r.unmount();
    progress = { course_focus: focusNoSurah() };
    const r2 = draw();
    expect(screen.queryByTestId("only-course-surah")).toBeNull();
    r2.unmount();
    progress = { course_focus: null };
    draw();
    expect(screen.queryByTestId("only-course-surah")).toBeNull();
  });
});
