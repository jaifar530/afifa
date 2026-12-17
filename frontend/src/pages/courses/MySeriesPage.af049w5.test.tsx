// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W5 (SM5, plan 4.2, M11): «أضيفي حلقاتكِ» with two years open under one
// مقرر a year: one block per year, titled «العام الدراسي ١٤٤٩ · مقرر سورة يس»,
// the one she can add to first; the page does not speak of choosing a مقرر.
// Under several the AF-046 blocks are as before.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";
import type { OpenCourse, OpenCourses } from "../../data/courses";

function thisYear(over: Partial<OpenCourse> = {}): OpenCourse {
  return {
    id: "mulk",
    name_ar: "سورة الملك",
    name_en: "Surah Al-Mulk",
    academic_year_id: "y1448",
    academic_year: "1448",
    state: "running",
    registration_opens_at: "2027-01-10T04:00:00Z",
    registration_closes_at: "2027-01-20T04:00:00Z",
    teaching_starts_on: "2027-01-24",
    teaching_ends_on: "2027-05-30",
    last_day_to_add: "2027-01-09",
    teacher_add_closed: true,
    series_count: 4,
    seats_free: 30,
    my_series_count: 2,
    timezone: "Asia/Muscat",
    default_duration_minutes: 60,
    surah: 67,
    ayahs_total: 30,
    ...over,
  };
}

const nextYear = (over: Partial<OpenCourse> = {}): OpenCourse =>
  thisYear({
    id: "yasin",
    name_ar: "سورة يس",
    name_en: "Surah Ya-Sin",
    academic_year_id: "y1449",
    academic_year: "1449",
    state: "preparing",
    registration_opens_at: "2027-06-10T04:00:00Z",
    registration_closes_at: "2027-06-20T04:00:00Z",
    teaching_starts_on: "2027-09-01",
    teaching_ends_on: "2027-12-30",
    last_day_to_add: "2027-06-09",
    teacher_add_closed: false,
    my_series_count: 0,
    surah: 36,
    ayahs_total: 83,
    ...over,
  });

let openList: OpenCourses;
const get = vi.fn<(url: string) => Promise<unknown>>(async (url) => {
  if (url === "courses/open") return { data: openList };
  if (url === "courses/current") return { data: { course: null, teacher_add_closed: false } };
  if (/^courses\/[^/]+\/series$/.test(url)) return { data: [] };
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

import { MySeriesPage } from "./MySeriesPage";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/my-series"]}>
        <MySeriesPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const list = (parallel: boolean, courses: OpenCourse[]): OpenCourses => ({
  courses,
  parallel_courses: parallel,
  teacher_course_limit: 1,
  series_approval: true,
  now: "2027-05-01T00:00:00Z",
});

function as(role: User["role"]) {
  useAuthStore.setState({ user: { id: "t1", name: "Amal", role, permissions: ["series_manage"] } as User });
}

const blocks = () => screen.getAllByTestId(/^course-block-/);

beforeEach(() => {
  get.mockClear();
  as("teacher");
});

describe("«أضيفي حلقاتكِ», two years open under one مقرر a year (AF-049 SM5)", () => {
  it("blocks titled by year, next year's (where she can add) first; no talk of choosing a مقرر", async () => {
    openList = list(false, [thisYear(), nextYear()]);
    renderPage();
    await screen.findByTestId("course-block-yasin");
    expect(blocks().map((b) => b.dataset.testid)).toEqual(["course-block-yasin", "course-block-mulk"]);
    expect(within(blocks()[0]!).getByRole("heading", { level: 2 })).toHaveTextContent(
      "courses.mySeries.yearBlock 1449 | courses.courseTitle سورة يس",
    );
    expect(within(blocks()[1]!).getByRole("heading", { level: 2 })).toHaveTextContent(
      "courses.mySeries.yearBlock 1448 | courses.courseTitle سورة الملك",
    );
    expect(screen.getByText("courses.mySeries.description")).toBeInTheDocument();
    expect(screen.queryByText("courses.mySeries.severalDescription")).toBeNull();
    // Her add button is on next year's block; this year's is closed for her.
    expect(within(blocks()[0]!).getByTestId("add-series-yasin")).toBeInTheDocument();
    expect(within(blocks()[1]!).getByTestId("add-closed")).toBeInTheDocument();
    // The approval note stays (M12).
    expect(screen.getByTestId("approval-on")).toBeInTheDocument();
    // No limit note: one مقرر a year never reaches it.
    expect(screen.queryByTestId(/^limit-reached-/)).toBeNull();
  });

  it("a مشرفة who teaches is not locked: the server's order is kept", async () => {
    as("supervisor");
    openList = list(false, [thisYear(), nextYear()]);
    renderPage();
    await screen.findByTestId("course-block-yasin");
    expect(blocks().map((b) => b.dataset.testid)).toEqual(["course-block-mulk", "course-block-yasin"]);
  });
});

describe("«أضيفي حلقاتكِ» under several: the AF-046 blocks as before", () => {
  it("named by the مقرر, the plural description, her series first", async () => {
    openList = list(true, [nextYear(), thisYear()]);
    renderPage();
    await screen.findByTestId("course-block-yasin");
    expect(blocks().map((b) => b.dataset.testid)).toEqual(["course-block-mulk", "course-block-yasin"]);
    expect(within(blocks()[0]!).getByRole("heading", { level: 2 })).toHaveTextContent(/^سورة الملك$/);
    expect(screen.getByText("courses.mySeries.severalDescription")).toBeInTheDocument();
  });
});
