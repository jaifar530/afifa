// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-052 fix 1: one next-year path on the مقرر page. Under one مقرر a year the
// button reads «إعداد العام القادم» and opens the wizard from this مقرر, on the
// same مقرر «المقررات» offers it (the newest year's مقرر once it is
// published). Under several the in-page copy form is unchanged.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";

const base = {
  id: "c1",
  name_ar: "سورة الملك",
  name_en: "Surah Al-Mulk" as string | null,
  surah: 67 as number | null,
  ayahs_total: 30 as number | null,
  academic_year: "1448",
  academic_year_id: "y1",
  timezone: "Asia/Muscat",
  registration_opens_at: "2027-01-20T04:00:00Z",
  registration_closes_at: "2027-01-30T19:59:00Z",
  teaching_starts_on: "2027-02-01",
  teaching_ends_on: "2027-04-30",
  default_capacity: 15,
  default_duration_minutes: 60,
  late_after_minutes: 10,
  attendance_reminder_after_minutes: 60,
  attendance_notice_hour: 8,
  teacher_attendance_edit_days: 7,
  attendance_certificate_percent: 75,
  published_at: "2027-01-01T00:00:00Z" as string | null,
  archived_at: null,
  state: "preparing",
  last_day_to_add: "2027-01-19",
  breaks: [],
  totals: { teachers_total: 0, teachers_confirmed: 0, series_confirmed: 0, series_draft: 0, seats_total: 0, enrolled_total: 0 },
};
let course = { ...base };
/** The admin list of مقررات (this one and, per test, others). */
let list: (typeof base)[] = [];
let years = [{ id: "y1", name: "1448", courses_count: 1, series_count: 0, enrolled_count: 0, created_at: "" }];
let parallel: boolean | "error" = false;
const teacher = (id: string, invites: number, series: number) => ({
  teacher_id: id,
  name: id,
  email: `${id}@example.com`,
  role: "teacher",
  institution_code: null,
  institution_name: null,
  supervisor_id: null,
  supervisor_name: null,
  invited_first_at: null,
  invited_last_at: null,
  invite_count: invites,
  confirmed_series: series,
  draft_series: 0,
});
let teachers: ReturnType<typeof teacher>[] = [];

const get = vi.fn(async (url: string) => {
  if (url === "admin/courses/c1") return { data: course };
  if (url === "admin/courses") return { data: list };
  if (url === "admin/course-settings") {
    if (parallel === "error") return Promise.reject(new Error("no settings"));
    return { data: { parallel_courses: parallel, teacher_course_limit: 1, series_approval: false, can_change_parallel: false } };
  }
  if (url === "admin/courses/c1/teachers") return { data: teachers };
  if (url === "courses/c1/series") return { data: [] };
  if (url === "admin/academic-years") return { data: years };
  return Promise.reject(new Error(`unexpected ${url}`));
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url), post: vi.fn(), put: vi.fn(), delete: vi.fn() },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { CourseDetailPage } from "./CourseDetailPage";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/admin/courses/c1"]}>
        <Routes>
          <Route path="/admin/courses/:id" element={<CourseDetailPage />} />
          <Route path="/admin/courses/setup" element={<p>wizard</p>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const y1447 = { id: "y0", name: "1447", courses_count: 1, series_count: 0, enrolled_count: 0, created_at: "" };
const y1448 = { id: "y1", name: "1448", courses_count: 1, series_count: 0, enrolled_count: 0, created_at: "" };
const y1449 = { id: "y2", name: "1449", courses_count: 1, series_count: 0, enrolled_count: 0, created_at: "" };

describe("the مقرر page's next-year button (AF-052 fix 1)", () => {
  beforeEach(() => {
    course = { ...base };
    list = [course];
    years = [y1448];
    parallel = false;
    teachers = [];
    useAuthStore.setState({ user: { id: "a1", name: "Admin", role: "admin", permissions: ["courses_manage"] } as User });
  });

  it("under one, on the newest year's published مقرر: «إعداد العام القادم» to the wizard from it", async () => {
    renderPage();
    const link = await screen.findByTestId("clone-to-wizard");
    expect(link).toHaveTextContent("courses.years.setupNext");
    expect(link).not.toHaveTextContent("courses.clone.action");
    expect(link).toHaveAttribute("href", "/admin/courses/setup?from=c1");
    expect(screen.queryByRole("button", { name: "courses.clone.action" })).toBeNull();
  });

  it("under one, a finished or archived newest مقرر still offers it (as «المقررات»)", async () => {
    for (const state of ["finished", "archived"]) {
      course = { ...base, state, archived_at: state === "archived" ? ("2027-05-01T00:00:00Z" as never) : null };
      list = [course];
      renderPage();
      expect(await screen.findByTestId("clone-to-wizard"), state).toHaveAttribute("href", "/admin/courses/setup?from=c1");
      cleanup();
    }
  });

  it("under one, not on last year's مقرر once next year has one, nor on a draft", async () => {
    // Next year (1449) already has its مقرر: «المقررات» offers it there, not here.
    years = [y1449, y1448];
    list = [course, { ...base, id: "c2", academic_year: "1449", academic_year_id: "y2", state: "draft", published_at: null }];
    renderPage();
    await screen.findByRole("heading", { name: /courseTitleWithYear/ });
    await screen.findByRole("button", { name: "common.edit" });
    expect(screen.queryByTestId("clone-to-wizard")).toBeNull();
    expect(screen.queryByText("courses.years.setupNext")).toBeNull();
    expect(screen.queryByText("courses.clone.action")).toBeNull();
    cleanup();

    // This مقرر is the newest but a draft (unpublished): no button.
    years = [y1448, y1447];
    course = { ...base, state: "draft", published_at: null };
    list = [course, { ...base, id: "c0", academic_year: "1447", academic_year_id: "y0", state: "finished" }];
    renderPage();
    await screen.findByRole("heading", { name: /courseTitleWithYear/ });
    await screen.findByRole("button", { name: "courses.admin.publish" });
    expect(screen.queryByTestId("clone-to-wizard")).toBeNull();
  });

  it("under several: the copy form as before, no «إعداد العام القادم»", async () => {
    parallel = true;
    list = [course, { ...base, id: "c2" }];
    renderPage();
    fireEvent.click(await screen.findByRole("button", { name: "courses.clone.action" }));
    expect(screen.getByTestId("clone-form")).toBeInTheDocument();
    expect(screen.queryByTestId("clone-to-wizard")).toBeNull();
    expect(screen.queryByText("courses.years.setupNext")).toBeNull();
  });
});
