// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W6 (A4): the staff card «مقرر العام» adds, once teaching starts
// (running, ending, finished), «أتممن السورة: N من M» and «متوسط التقدّم في
// السورة: P٪» from the مقرر's totals (B3). Nothing when the مقرر has no سورة
// (null keys), with no student yet, on an older server, or before teaching.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { Course, CourseSettings, CourseTotals } from "../../data/courses";
import { useAuthStore } from "../../stores/authStore";
import { roleUser } from "../../test/guidanceFixture";
import { formatLocaleNumber } from "../../lib/formatLocaleNumber";

let courses: Course[] = [];
const get = vi.fn(async (url: string) => {
  if (url === "admin/courses") return { data: courses };
  if (url === "admin/course-settings") return { data: settings };
  return Promise.reject({ isAxiosError: true, response: { status: 404, data: { error: "not_found" } } });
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

import { YearCourseCard } from "./YearCourseCard";

const settings: CourseSettings = { parallel_courses: false, teacher_course_limit: 1, series_approval: false } as CourseSettings;
const ar = (n: number) => formatLocaleNumber(n, "ar");

const baseTotals: CourseTotals = {
  teachers_total: 12,
  teachers_confirmed: 3,
  series_confirmed: 4,
  series_draft: 1,
  seats_total: 60,
  enrolled_total: 41,
};

function course(over: Partial<Course> = {}, totals: Partial<CourseTotals> = {}): Course {
  return {
    id: "c1",
    name_ar: "سورة الملك",
    name_en: null,
    surah: 67,
    academic_year: "1448",
    academic_year_id: "y1448",
    timezone: "Asia/Muscat",
    registration_opens_at: "2027-01-10T04:00:00Z",
    registration_closes_at: "2027-01-20T19:59:00Z",
    teaching_starts_on: "2027-01-24",
    teaching_ends_on: "2027-05-30",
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
    last_day_to_add: "2027-01-09",
    breaks: [],
    totals: { ...baseTotals, ...totals },
    ...over,
  };
}

const figures = { surah_students: 41, surah_done: 5, surah_average_percent: 37 };

function draw() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <YearCourseCard hideSetup={false} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const row = async () => within(await screen.findByTestId("year-course-card")).getByTestId("year-course-row");

beforeEach(() => {
  get.mockClear();
  courses = [];
  useAuthStore.setState({ user: roleUser("platform_staff"), isLoading: false });
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date("2027-03-01T05:00:00Z"));
});
afterEach(() => vi.useRealTimers());

describe("YearCourseCard, the مقرر's figures in its سورة (A4)", () => {
  it("teaching: «أتممن السورة: ٥ من ٤١» and «متوسط التقدّم في السورة: ٣٧٪» under the line", async () => {
    courses = [course({}, figures)];
    draw();
    const r = await row();
    expect(r.dataset.kind).toBe("running");
    const line = within(r).getByTestId("year-course-surah");
    expect(line).toHaveTextContent(`home.yearCourse.surahDone ${ar(5)} | ${ar(41)}`);
    expect(line).toHaveTextContent(`home.yearCourse.surahAverage ${ar(37)}`);
  });

  it("ending soon and finished: the same figures beside the call to set up next year", async () => {
    vi.setSystemTime(new Date("2027-05-01T05:00:00Z"));
    courses = [course({}, figures)];
    const first = draw();
    let r = await row();
    expect(r.dataset.kind).toBe("ending");
    expect(within(r).getByTestId("year-course-surah")).toHaveTextContent("home.yearCourse.surahDone");
    first.unmount();

    vi.setSystemTime(new Date("2027-06-10T05:00:00Z"));
    courses = [course({ state: "finished" }, { ...figures, surah_done: 41, surah_average_percent: 100 })];
    draw();
    r = await row();
    expect(r.dataset.kind).toBe("finished");
    expect(within(r).getByTestId("year-course-surah")).toHaveTextContent(`home.yearCourse.surahDone ${ar(41)} | ${ar(41)}`);
    expect(within(r).getByTestId("year-course-surah")).toHaveTextContent(`home.yearCourse.surahAverage ${ar(100)}`);
  });

  it("a مقرر with no سورة (null figures): nothing", async () => {
    courses = [
      course(
        { surah: null, name_ar: "مقرر الربيع" },
        { surah_students: null, surah_done: null, surah_average_percent: null },
      ),
    ];
    draw();
    const r = await row();
    expect(r).toHaveTextContent("home.yearCourse.running");
    expect(within(r).queryByTestId("year-course-surah")).toBeNull();
  });

  it("no student seated yet (0, 0, null): nothing, never «٠ من ٠»", async () => {
    courses = [course({}, { surah_students: 0, surah_done: 0, surah_average_percent: null })];
    draw();
    expect(within(await row()).queryByTestId("year-course-surah")).toBeNull();
  });

  it("an older server (no keys): nothing", async () => {
    courses = [course()];
    draw();
    expect(within(await row()).queryByTestId("year-course-surah")).toBeNull();
  });

  it("before teaching (registration open): nothing, even with figures", async () => {
    vi.setSystemTime(new Date("2027-01-15T05:00:00Z"));
    courses = [course({ state: "registration" }, figures)];
    draw();
    const r = await row();
    expect(r.dataset.kind).toBe("registration");
    expect(within(r).queryByTestId("year-course-surah")).toBeNull();
  });
});
