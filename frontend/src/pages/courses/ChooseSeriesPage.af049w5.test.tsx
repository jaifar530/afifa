// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W5 (SM5, plan 4.2, M4): «اختاري حلقتكِ» with two years open under one
// مقرر a year (next year's published while this year's still teaches): no
// «اختاري المقرر» step; she lands on the مقرر the server picks (the address
// without a مقرر); the card names its year; one line links to the other year
// while she may still register there. Under several: the AF-046 step as today.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";
import type { OpenCourse, OpenCourses } from "../../data/courses";
import type { SeriesChoice } from "../../data/seriesChoice";

/** This year's مقرر (1448, سورة الملك), teaching. */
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
    my_seat: null,
    year_seat: null,
    surah: 67,
    ayahs_total: 30,
    ...over,
  };
}

/** Next year's مقرر (1449, سورة يس), its أميرات adding series. */
function nextYear(over: Partial<OpenCourse> = {}): OpenCourse {
  return thisYear({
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
    surah: 36,
    ayahs_total: 83,
    ...over,
  });
}

function choiceFor(c: OpenCourse, window: SeriesChoice["window"]): SeriesChoice {
  return {
    course: {
      id: c.id,
      name_ar: c.name_ar,
      name_en: c.name_en,
      academic_year: c.academic_year,
      timezone: "Asia/Muscat",
      registration_opens_at: c.registration_opens_at,
      registration_closes_at: c.registration_closes_at,
      teaching_starts_on: c.teaching_starts_on,
      teaching_ends_on: c.teaching_ends_on,
      state: c.state,
      surah: c.surah,
      ayahs_total: c.ayahs_total,
    },
    window,
    is_student: true,
    university_email_required: false,
    mine: null,
    my_status: null,
    can_subscribe: window === "open",
    can_switch: false,
    can_leave: false,
    series: [],
    total: 0,
    institutions: [],
    now: "2027-05-01T00:00:00Z",
  };
}

let openList: OpenCourses;
let answers: Record<string, SeriesChoice>;
const get = vi.fn<(url: string) => Promise<unknown>>(async (url) => {
  if (url === "courses/open") return { data: openList };
  const answer = answers[url];
  if (answer) return { data: answer };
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

function renderPage(path = "/choose-series") {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[path]}>
        <ChooseSeriesPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const list = (parallel: boolean, courses: OpenCourse[]): OpenCourses => ({
  courses,
  parallel_courses: parallel,
  teacher_course_limit: 1,
  series_approval: false,
  now: "2027-05-01T00:00:00Z",
});

const requested = () => get.mock.calls.map(([url]) => url);

beforeEach(() => {
  get.mockClear();
  useAuthStore.setState({
    user: { id: "s1", name: "Sara", role: "student", timezone: "Asia/Muscat", permissions: ["room_join"] } as User,
  });
});

describe("«اختاري حلقتكِ», two years open under one مقرر a year (AF-049 SM5)", () => {
  it("no «اختاري المقرر» step: the مقرر the server picks, its year, and the line to next year's registration", async () => {
    openList = list(false, [thisYear({ my_seat: { room_id: "r1", room_name: "سلسلة الأحد", status: "approved" } }), nextYear()]);
    answers = { "courses/current/series-choice": choiceFor(thisYear(), "closed") };
    renderPage();
    const card = await screen.findByTestId("choose-window");
    expect(screen.queryByTestId("course-picker")).toBeNull();
    expect(screen.queryByText("courses.choose.pickCourse")).toBeNull();
    expect(requested()).toContain("courses/current/series-choice");
    expect(requested().some((u) => /^courses\/(mulk|yasin)\/series-choice$/.test(u))).toBe(false);
    expect(within(card).getByTestId("one-course-title")).toHaveTextContent("courses.courseTitle سورة الملك");
    expect(within(card).getByTestId("choose-year")).toHaveTextContent("courses.overview.year 1448");
    const line = screen.getByTestId("choose-other-year");
    expect(line).toHaveTextContent(/^courses\.choose\.otherYear 1449 \| courses\.courseTitle سورة يس \| .+$/);
    expect(within(line).getByRole("link")).toHaveAttribute("href", "/choose-series?course=yasin");
    // No back row of the AF-046 step two.
    expect(screen.queryByTestId("choose-back")).toBeNull();
  });

  it("next year's registration open: the line is a plain link to it, with its closing date", async () => {
    openList = list(false, [thisYear(), nextYear({ state: "registration" })]);
    // The server picks the one in registration; this year's (teaching) gets no line.
    answers = { "courses/current/series-choice": choiceFor(nextYear({ state: "registration" }), "open") };
    renderPage();
    const card = await screen.findByTestId("choose-window");
    expect(within(card).getByTestId("choose-year")).toHaveTextContent("courses.overview.year 1449");
    expect(screen.queryByTestId("choose-other-year")).toBeNull();

    // Seated this year (the server lands her there): the line opens next year's list.
    get.mockClear();
    document.body.innerHTML = "";
    answers = { "courses/current/series-choice": choiceFor(thisYear(), "closed") };
    renderPage();
    await screen.findByTestId("choose-window");
    const line = screen.getByTestId("choose-other-year");
    expect(line).toHaveTextContent(/^courses\.choose\.otherYearOpen 1449 \| courses\.courseTitle سورة يس \| .+$/);
    expect(within(line).getByRole("link")).toHaveAttribute("href", "/choose-series?course=yasin");
  });

  it("the link to the other year shows that مقرر's list the same way (no step, no back row)", async () => {
    openList = list(false, [thisYear(), nextYear()]);
    answers = { "courses/yasin/series-choice": choiceFor(nextYear(), "not_open") };
    renderPage("/choose-series?course=yasin");
    const card = await screen.findByTestId("choose-window");
    expect(requested()).toContain("courses/yasin/series-choice");
    expect(within(card).getByTestId("one-course-title")).toHaveTextContent("courses.courseTitle سورة يس");
    expect(within(card).getByTestId("choose-year")).toHaveTextContent("courses.overview.year 1449");
    expect(screen.queryByTestId("choose-back")).toBeNull();
    // This year's registration is over: no line back to it.
    expect(screen.queryByTestId("choose-other-year")).toBeNull();
  });

  it("an unknown ?course= lands where the server picks", async () => {
    openList = list(false, [thisYear(), nextYear()]);
    answers = { "courses/current/series-choice": choiceFor(nextYear(), "not_open") };
    renderPage("/choose-series?course=gone");
    await screen.findByTestId("choose-window");
    expect(requested()).toContain("courses/current/series-choice");
    expect(screen.queryByTestId("course-not-open")).toBeNull();
  });
});

describe("«اختاري حلقتكِ» under several: the AF-046 step as today", () => {
  it("two open مقررات: «اختاري المقرر» with a card each, and no series-choice request yet", async () => {
    openList = list(true, [thisYear({ state: "registration" }), nextYear()]);
    answers = {};
    renderPage();
    const picker = await screen.findByTestId("course-picker");
    expect(picker).toHaveTextContent("courses.choose.pickCourse");
    expect(within(picker).getAllByTestId("course-card")).toHaveLength(2);
    await waitFor(() => expect(requested()).toContain("courses/open"));
    expect(requested().some((u) => u.endsWith("series-choice"))).toBe(false);
    expect(screen.queryByTestId("choose-other-year")).toBeNull();
  });
});
