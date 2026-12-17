// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 WZ3: the staff home card «مقرر العام» in each state, from the admin
// list and the setting «المقررات» already loads; its set-up states ("none",
// a draft) step aside while «ابدئي من هنا» is shown (AF-050, contract 7).

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { Course, CourseSettings } from "../../data/courses";
import { useAuthStore } from "../../stores/authStore";
import { roleUser } from "../../test/guidanceFixture";

let courses: Course[] = [];
let settings: CourseSettings | null = null;
const get = vi.fn(async (url: string) => {
  if (url === "admin/courses") return { data: courses };
  if (url === "admin/course-settings" && settings) return { data: settings };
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

const one: CourseSettings = { parallel_courses: false, teacher_course_limit: 1, series_approval: false } as CourseSettings;
const several: CourseSettings = { ...one, parallel_courses: true };

function course(id: string, over: Partial<Course> = {}): Course {
  return {
    id,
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
    totals: {
      teachers_total: 12,
      teachers_confirmed: 3,
      series_confirmed: 4,
      series_draft: 1,
      seats_total: 60,
      enrolled_total: 41,
    },
    ...over,
  };
}

function draw(hideSetup = false) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <YearCourseCard hideSetup={hideSetup} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const card = () => screen.findByTestId("year-course-card");
/** Let both answers arrive, then expect no card. */
async function expectNoCard() {
  await waitFor(() => expect(get).toHaveBeenCalledWith("admin/course-settings"));
  await new Promise((r) => setTimeout(r, 20));
  expect(screen.queryByTestId("year-course-card")).toBeNull();
}

beforeEach(() => {
  get.mockClear();
  courses = [];
  settings = one;
  useAuthStore.setState({ user: roleUser("platform_staff"), isLoading: false });
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date("2027-03-01T05:00:00Z"));
});
afterEach(() => vi.useRealTimers());

describe("YearCourseCard, one مقرر a year", () => {
  it("none: «لم يُعدّ مقرر هذا العام بعد.» with the wizard", async () => {
    draw();
    const c = await card();
    expect(c).toHaveTextContent("home.yearCourse.title");
    expect(within(c).getByTestId("year-course-none")).toHaveTextContent("home.yearCourse.none");
    expect(within(c).getByRole("link", { name: "courses.admin.startSetup" })).toHaveAttribute("href", "/admin/courses/setup");
  });

  it("none while «ابدئي من هنا» is shown: nothing", async () => {
    draw(true);
    await expectNoCard();
  });

  it("a draft: «مقرر سورة الملك مسودة لم تُنشر.» with «أكملي المراجعة والنشر» to its page; hidden under «ابدئي من هنا»", async () => {
    courses = [course("c1", { state: "draft", published_at: null })];
    const { unmount } = draw();
    const c = await card();
    const row = within(c).getByTestId("year-course-row");
    expect(row.dataset.kind).toBe("draft");
    expect(row).toHaveTextContent("home.yearCourse.draft courses.courseTitle سورة الملك");
    expect(within(row).getByRole("link", { name: "home.yearCourse.continue" })).toHaveAttribute("href", "/admin/courses/c1");
    unmount();
    draw(true);
    await expectNoCard();
  });

  it("preparing: «تضيف الأميرات سلاسلهن حتى … · أضافت ٣ من ١٢», also under «ابدئي من هنا»", async () => {
    courses = [course("c1", { state: "preparing" })];
    draw(true);
    const row = within(await card()).getByTestId("year-course-row");
    expect(row.dataset.kind).toBe("preparing");
    expect(within(row).getByRole("link", { name: "courses.courseTitleWithYear سورة الملك | 1448" })).toHaveAttribute(
      "href",
      "/admin/courses/c1",
    );
    expect(row).toHaveTextContent(/home\.yearCourse\.preparing .+ \| ٣ \| ١٢$/);
  });

  it("registration open: «التسجيل مفتوح حتى … · المسجّلات: ٤١»", async () => {
    courses = [course("c1", { state: "registration" })];
    draw(true);
    const row = within(await card()).getByTestId("year-course-row");
    expect(row.dataset.kind).toBe("registration");
    expect(row).toHaveTextContent(/home\.yearCourse\.registration .+ \| ٤١$/);
  });

  it("teaching: «قيد التدريس حتى …», no call", async () => {
    courses = [course("c1")];
    draw();
    const row = within(await card()).getByTestId("year-course-row");
    expect(row.dataset.kind).toBe("running");
    expect(row).toHaveTextContent("home.yearCourse.running");
    expect(within(row).queryByRole("link", { name: "courses.years.setupNext" })).toBeNull();
  });

  it("ending soon (30 days before the last teaching day): the call to set up next year from this مقرر", async () => {
    vi.setSystemTime(new Date("2027-05-01T05:00:00Z"));
    courses = [course("c1")];
    draw(true);
    const row = within(await card()).getByTestId("year-course-row");
    expect(row.dataset.kind).toBe("ending");
    expect(row).toHaveTextContent("home.yearCourse.ending");
    expect(within(row).getByRole("link", { name: "courses.years.setupNext" })).toHaveAttribute(
      "href",
      "/admin/courses/setup?from=c1",
    );
  });

  it("finished: the same call", async () => {
    vi.setSystemTime(new Date("2027-06-10T05:00:00Z"));
    courses = [course("c1", { state: "finished" })];
    draw(true);
    const row = within(await card()).getByTestId("year-course-row");
    expect(row.dataset.kind).toBe("finished");
    expect(row).toHaveTextContent("home.yearCourse.finished");
    expect(within(row).getByRole("link", { name: "courses.years.setupNext" })).toHaveAttribute(
      "href",
      "/admin/courses/setup?from=c1",
    );
  });

  it("this year ending with next year's draft: the running row and the draft, no call; the draft waits under «ابدئي من هنا»", async () => {
    vi.setSystemTime(new Date("2027-05-10T05:00:00Z"));
    const next = course("c2", {
      state: "draft",
      published_at: null,
      name_ar: "سورة يس",
      surah: 36,
      academic_year: "1449",
      academic_year_id: "y1449",
      teaching_starts_on: "2027-09-01",
      teaching_ends_on: "2027-12-30",
    });
    courses = [next, course("c1")];
    const { unmount } = draw();
    let rows = within(await card()).getAllByTestId("year-course-row");
    expect(rows.map((r) => r.dataset.kind)).toEqual(["running", "draft"]);
    expect(screen.queryByRole("link", { name: "courses.years.setupNext" })).toBeNull();
    unmount();
    draw(true);
    rows = within(await card()).getAllByTestId("year-course-row");
    expect(rows.map((r) => r.dataset.kind)).toEqual(["running"]);
  });
});

describe("YearCourseCard, several and access", () => {
  it("several: the year's مقررات count and a link to «المقررات»", async () => {
    settings = several;
    courses = [course("a", { state: "registration" }), course("b", { state: "preparing", name_ar: "سورة الحج", surah: 22 })];
    draw();
    const s = within(await card()).getByTestId("year-course-several");
    expect(s).toHaveTextContent("home.yearCourse.several 1448 | ٢");
    expect(within(s).getByRole("link", { name: "home.yearCourse.openCourses" })).toHaveAttribute("href", "/admin/courses");
  });

  it("a year holding two (D18) reads as several even with the setting on one", async () => {
    courses = [course("a", { state: "registration" }), course("b", { state: "preparing", name_ar: "سورة الحج", surah: 22 })];
    draw();
    expect(within(await card()).getByTestId("year-course-several")).toHaveTextContent("home.yearCourse.several 1448 | ٢");
  });

  it("without courses_manage: nothing, and nothing asked", async () => {
    useAuthStore.setState({ user: roleUser("supervisor"), isLoading: false });
    draw();
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByTestId("year-course-card")).toBeNull();
    expect(get).not.toHaveBeenCalled();
  });

  it("the list failing: nothing (the home keeps its other blocks)", async () => {
    get.mockImplementationOnce(async () => Promise.reject({ isAxiosError: true, response: { status: 500, data: {} } }));
    draw();
    await waitFor(() => expect(get).toHaveBeenCalledWith("admin/courses"));
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByTestId("year-course-card")).toBeNull();
  });
});
