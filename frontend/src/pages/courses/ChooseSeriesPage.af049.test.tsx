// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 phase W2 (SM3: M2, M3, M6; ST3): «اختاري حلقتكِ» under one مقرر a
// year: the one-مقرر card reads «مقرر سورة الملك · عدد آياتها ٣٠» with the
// description the admin typed for the students (taken from the open list: the
// series-choice answer carries none). Under several the card is as before.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";
import type { OpenCourse, OpenCourses } from "../../data/courses";
import type { SeriesChoice } from "../../data/seriesChoice";

function openCourse(over: Partial<OpenCourse> = {}): OpenCourse {
  return {
    id: "mulk",
    name_ar: "سورة الملك",
    name_en: "Surah Al-Mulk",
    description_ar: "سطر للطالبات عن المقرر",
    description_en: null,
    academic_year_id: "y1",
    academic_year: "1448",
    state: "registration",
    registration_opens_at: "2027-01-10T04:00:00Z",
    registration_closes_at: "2027-01-20T04:00:00Z",
    teaching_starts_on: "2027-01-24",
    teaching_ends_on: "2027-05-30",
    last_day_to_add: "2027-01-09",
    teacher_add_closed: true,
    series_count: 4,
    seats_free: 30,
    my_seat: null,
    year_seat: null,
    surah: 67,
    ayahs_total: 30,
    ...over,
  };
}

function choice(over: Partial<SeriesChoice["course"] & object> = {}): SeriesChoice {
  return {
    course: {
      id: "mulk",
      name_ar: "سورة الملك",
      name_en: "Surah Al-Mulk",
      academic_year: "1448",
      timezone: "Asia/Muscat",
      registration_opens_at: "2027-01-10T04:00:00Z",
      registration_closes_at: "2027-01-20T04:00:00Z",
      teaching_starts_on: "2027-01-24",
      teaching_ends_on: "2027-05-30",
      state: "registration",
      surah: 67,
      ayahs_total: 30,
      ...over,
    },
    window: "open",
    is_student: true,
    university_email_required: false,
    mine: null,
    my_status: null,
    can_subscribe: true,
    can_switch: false,
    can_leave: false,
    series: [],
    total: 0,
    institutions: [],
    now: "2027-01-12T00:00:00Z",
  };
}

let openList: OpenCourses;
let answer: SeriesChoice;
const get = vi.fn<(url: string) => Promise<unknown>>(async (url) => {
  if (url === "courses/open") return { data: openList };
  if (url === "courses/current/series-choice") return { data: answer };
  return Promise.reject(new Error(`unexpected ${url}`));
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url), post: vi.fn() },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { ChooseSeriesPage } from "./ChooseSeriesPage";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/choose-series"]}>
        <ChooseSeriesPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const list = (parallel: boolean, courses: OpenCourse[] = [openCourse()]): OpenCourses => ({
  courses,
  parallel_courses: parallel,
  teacher_course_limit: 1,
  series_approval: false,
  now: "2027-01-12T00:00:00Z",
});

describe("«اختاري حلقتكِ» under one مقرر a year (AF-049 W2)", () => {
  beforeEach(() => {
    get.mockClear();
    useAuthStore.setState({
      user: { id: "s1", name: "Sara", role: "student", timezone: "Asia/Muscat", permissions: ["room_join"] } as User,
    });
    answer = choice();
  });

  it("the card reads «مقرر سورة الملك · عدد آياتها ٣٠», then the description and the one-series rule", async () => {
    openList = list(false);
    renderPage();
    const card = await screen.findByTestId("choose-window");
    expect(within(card).getByTestId("one-course-title")).toHaveTextContent(
      "courses.courseTitle سورة الملك · courses.oneCourse.ayahs ٣٠",
    );
    expect(within(card).getByTestId("one-course-description")).toHaveTextContent("سطر للطالبات عن المقرر");
    expect(card).toHaveTextContent("courses.choose.oneSeries");
    expect(screen.getAllByText("courses.choose.description").length).toBeGreaterThan(0);
  });

  it("a custom name stays as stored, with the سورة on a line under it", async () => {
    openList = list(false, [openCourse({ name_ar: "مقرر الربيع" })]);
    answer = choice({ name_ar: "مقرر الربيع" });
    renderPage();
    const card = await screen.findByTestId("choose-window");
    expect(within(card).getByTestId("one-course-title")).toHaveTextContent(/^مقرر الربيع$/);
    expect(within(card).getByTestId("one-course-surah")).toHaveTextContent("courses.fields.surahLine الملك | ٣٠");
  });

  it("a مقرر with no سورة shows its name only", async () => {
    openList = list(false, [openCourse({ name_ar: "مقرر قديم", surah: null, ayahs_total: null, description_ar: null })]);
    answer = choice({ name_ar: "مقرر قديم", surah: null, ayahs_total: null });
    renderPage();
    const card = await screen.findByTestId("choose-window");
    expect(within(card).getByTestId("one-course-title")).toHaveTextContent(/^مقرر قديم$/);
    expect(within(card).queryByTestId("one-course-surah")).toBeNull();
    expect(within(card).queryByTestId("one-course-description")).toBeNull();
  });

  it("under several (one open مقرر) the card is as before: the name only", async () => {
    openList = list(true);
    renderPage();
    const card = await screen.findByTestId("choose-window");
    expect(within(card).queryByTestId("one-course-title")).toBeNull();
    expect(within(card).getByRole("heading", { level: 2 })).toHaveTextContent(/^سورة الملك$/);
    expect(card).not.toHaveTextContent("سطر للطالبات عن المقرر");
  });
});
