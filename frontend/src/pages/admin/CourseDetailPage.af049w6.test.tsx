// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W6 (A4): the مقرر page shows «أتممن السورة» (N من M) and «متوسط
// التقدّم في السورة» (P٪) from the totals B3 adds. Nothing when the مقرر has
// no سورة, when no student is seated yet, or on an older server.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";

const totals = {
  teachers_total: 2,
  teachers_confirmed: 2,
  series_confirmed: 2,
  series_draft: 0,
  seats_total: 30,
  enrolled_total: 2,
  sessions_confirmed: 0,
  attendance_attended: 0,
  attendance_counted: 0,
  attendance_percent: null,
  attendance_open: 0,
  requests_pending: 0,
  requests_total: 0,
  series_pending_approval: 0,
};
const base = {
  id: "c1",
  name_ar: "سورة الملك",
  name_en: "Surah Al-Mulk",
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
  published_at: "2027-01-01T00:00:00Z",
  archived_at: null,
  state: "running",
  last_day_to_add: "2027-01-19",
  breaks: [],
  totals: totals as Record<string, unknown>,
};
let course = { ...base };

const get = vi.fn(async (url: string) => {
  if (url === "admin/courses/c1") return { data: course };
  if (url === "admin/courses") return { data: [course] };
  if (url === "admin/course-settings") {
    return { data: { parallel_courses: false, teacher_course_limit: 1, series_approval: false, can_change_parallel: false } };
  }
  if (url === "admin/courses/c1/teachers") return { data: [] };
  if (url === "courses/c1/series") return { data: [] };
  if (url === "admin/academic-years") return { data: [] };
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
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("the مقرر page, its figures in the سورة (AF-049 A4)", () => {
  beforeEach(() => {
    course = { ...base, totals: { ...totals } };
    useAuthStore.setState({ user: { id: "a1", name: "Admin", role: "admin", permissions: ["courses_manage"] } as User });
  });

  it("shows «أتممن السورة» 1 من 2 and «متوسط التقدّم في السورة» 70٪ (B3's example)", async () => {
    course.totals = { ...totals, surah_students: 2, surah_done: 1, surah_average_percent: 70 };
    renderPage();
    const box = await screen.findByTestId("course-surah-figures");
    expect(within(box).getByTestId("figure-surah-done")).toHaveTextContent("courses.totals.surahDone");
    expect(within(box).getByTestId("figure-surah-done")).toHaveTextContent("courses.totals.surahDoneValue 1 | 2");
    expect(within(box).getByTestId("figure-surah-average")).toHaveTextContent("courses.totals.surahAverage");
    expect(within(box).getByTestId("figure-surah-average")).toHaveTextContent("courses.totals.surahAverageValue 70");
    // The older figures keep their places.
    expect(screen.getByTestId("course-totals")).toHaveTextContent("courses.totals.enrolled");
    expect(screen.getByTestId("course-figures")).toHaveTextContent("courses.totals.attendanceRate");
  });

  it("an average the server leaves null reads «—»", async () => {
    course.totals = { ...totals, surah_students: 3, surah_done: 0, surah_average_percent: null };
    renderPage();
    const box = await screen.findByTestId("course-surah-figures");
    expect(within(box).getByTestId("figure-surah-average")).toHaveTextContent("—");
  });

  it("a مقرر with no سورة (null figures): nothing", async () => {
    course = { ...base, surah: null, ayahs_total: null, name_ar: "مقرر الربيع" };
    course.totals = { ...totals, surah_students: null, surah_done: null, surah_average_percent: null };
    renderPage();
    await screen.findByTestId("course-totals");
    expect(screen.queryByTestId("course-surah-figures")).toBeNull();
  });

  it("with a سورة and no student yet (0, 0, null): nothing", async () => {
    course.totals = { ...totals, surah_students: 0, surah_done: 0, surah_average_percent: null };
    renderPage();
    await screen.findByTestId("course-totals");
    expect(screen.queryByTestId("course-surah-figures")).toBeNull();
  });

  it("an older server (no keys): nothing", async () => {
    renderPage();
    await screen.findByTestId("course-totals");
    expect(screen.queryByTestId("course-surah-figures")).toBeNull();
  });
});
