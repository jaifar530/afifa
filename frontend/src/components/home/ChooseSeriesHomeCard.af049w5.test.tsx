// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W5 (SM5, M5): the student's home card with two years open under one
// مقرر a year reads «اختاري حلقتك» for the مقرر the page lands on, never
// «اختاري مقرركِ وحلقتكِ» / «مقرركِ وسلسلتكِ»; its link carries no مقرر.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { OpenCourse, OpenCourses } from "../../data/courses";

let open: OpenCourses;
const get = vi.fn(async (url: string) => {
  if (url === "courses/open") return { data: open };
  return { data: { course: null, teacher_add_closed: false } };
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { ChooseSeriesHomeCard } from "./ChooseSeriesHomeCard";

function course(id: string, over: Partial<OpenCourse> = {}): OpenCourse {
  return {
    id,
    name_ar: "سورة الملك",
    name_en: null,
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
    ...over,
  };
}
const yasin = (over: Partial<OpenCourse> = {}) =>
  course("yasin", {
    name_ar: "سورة يس",
    academic_year_id: "y1449",
    academic_year: "1449",
    state: "preparing",
    registration_opens_at: "2027-06-10T04:00:00Z",
    ...over,
  });

const list = (parallel: boolean, courses: OpenCourse[]): OpenCourses => ({
  courses,
  parallel_courses: parallel,
  teacher_course_limit: 1,
  series_approval: false,
  now: "2027-05-01T00:00:00Z",
});

function draw() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <ChooseSeriesHomeCard />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

beforeEach(() => get.mockClear());

describe("ChooseSeriesHomeCard, two years open under one مقرر a year (AF-049 SM5)", () => {
  it("next year preparing, no seat: «اختاري حلقتك» for it, a plain link", async () => {
    open = list(false, [course("mulk"), yasin()]);
    draw();
    const card = await screen.findByTestId("choose-series-home");
    expect(card).toHaveTextContent("courses.choose.home.title");
    expect(card).toHaveTextContent("courses.choose.home.notOpen سورة يس");
    expect(card).not.toHaveTextContent("courses.choose.home.pickTitle");
    expect(card).not.toHaveTextContent("courses.choose.home.mineTitle");
    expect(within(card).getByRole("link")).toHaveAttribute("href", "/choose-series");
    expect(get).not.toHaveBeenCalledWith("courses/current");
  });

  it("next year's registration open: the open wording", async () => {
    open = list(false, [course("mulk"), yasin({ state: "registration" })]);
    draw();
    expect(await screen.findByTestId("choose-series-home")).toHaveTextContent("courses.choose.home.open سورة يس");
  });

  it("seated in this year's مقرر (teaching): the page lands there, so the home card is quiet like today's", async () => {
    open = list(false, [course("mulk", { my_seat: { room_id: "r1", room_name: "سلسلة", status: "approved" } }), yasin()]);
    draw();
    await waitFor(() => expect(get).toHaveBeenCalledWith("courses/open"));
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByTestId("choose-series-home")).toBeNull();
  });

  it("under several: today's AF-046 card («اختاري مقرركِ وحلقتكِ»)", async () => {
    open = list(true, [course("mulk", { state: "registration" }), yasin()]);
    draw();
    const card = await screen.findByTestId("choose-series-home");
    expect(card).toHaveTextContent("courses.choose.home.pickTitle");
  });
});
