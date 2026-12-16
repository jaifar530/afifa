// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 phase W2 (build notes 1.8 W2): the مشرفة's teacher page with several
// مقررات: one section per open مقرر, each with «إضافة سلسلة لها» and her
// series there; approve / return a pending one; a refused hour says
// «سلسلتها». One open مقرر: today's single section.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";
import type { OpenCourse, OpenCourses, Series } from "../../data/courses";

const NAMES: Record<string, string> = { maryam: "سورة مريم", hajj: "سورة الحج" };

function openCourse(id: string, over: Partial<OpenCourse> = {}): OpenCourse {
  return {
    id,
    name_ar: NAMES[id] ?? id,
    name_en: null,
    academic_year_id: "y1",
    academic_year: "1448",
    state: "preparing",
    registration_opens_at: "2027-01-10T04:00:00Z",
    registration_closes_at: "2027-01-20T04:00:00Z",
    teaching_starts_on: "2027-01-24",
    teaching_ends_on: "2027-05-30",
    last_day_to_add: "2027-01-09",
    teacher_add_closed: false,
    series_count: 4,
    seats_free: 30,
    ...over,
  };
}

function series(id: string, courseId: string, over: Partial<Series> = {}): Series {
  return {
    id,
    name: `سلسلة ${id}`,
    teacher_id: "t1",
    teacher_name: "Amal",
    course_id: courseId,
    delivery_mode: "online",
    institution_code: "X",
    institution_name: "X",
    place_id: null,
    place_name: null,
    series_state: "confirmed",
    weekday: 6,
    start_minute: 1200,
    duration_minutes: 60,
    max_students: 15,
    timezone: "Asia/Muscat",
    enrolled_count: 0,
    pending_count: 0,
    sessions_count: 12,
    untitled_count: 0,
    first_session_at: null,
    last_session_at: null,
    can_edit: true,
    can_delete: false,
    can_confirm: false,
    can_edit_capacity: false,
    can_change_place: false,
    can_edit_titles: false,
    ...over,
  };
}

const currentCourse = {
  id: "maryam",
  name_ar: "سورة مريم",
  name_en: null,
  academic_year: "1448",
  timezone: "Asia/Muscat",
  registration_opens_at: "2027-01-10T04:00:00Z",
  registration_closes_at: "2027-01-20T04:00:00Z",
  teaching_starts_on: "2027-01-24",
  teaching_ends_on: "2027-05-30",
  default_capacity: 15,
  default_duration_minutes: 60,
  published_at: "2027-01-01T00:00:00Z",
  archived_at: null,
  state: "preparing",
  last_day_to_add: "2027-01-09",
  breaks: [],
};

let openList: OpenCourses;
let seriesBy: Record<string, Series[]>;
let postAnswer: (url: string) => Promise<unknown>;

const get = vi.fn<(url: string, opts?: unknown) => Promise<unknown>>(async (url) => {
  if (url === "courses/open") return { data: openList };
  if (url === "courses/current") return { data: { course: currentCourse, teacher_add_closed: true } };
  const m = /^courses\/([^/]+)\/series$/.exec(url);
  if (m) return { data: seriesBy[m[1]!] ?? [] };
  return Promise.reject(new Error(`unexpected ${url}`));
});
const post = vi.fn<(url: string, body: unknown) => Promise<unknown>>(async (url) => postAnswer(url));
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: unknown) => get(url, opts),
    post: (url: string, body: unknown) => post(url, body),
    put: vi.fn(),
    delete: vi.fn(),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { TeacherSeriesSection } from "./TeacherSeriesSection";

function renderSection() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <TeacherSeriesSection teacherId="t1" teacherName="Amal" institutionCode="X" />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const list = (courses: OpenCourse[]): OpenCourses => ({
  courses,
  parallel_courses: true,
  teacher_course_limit: 1,
  series_approval: true,
  now: "2027-01-05T00:00:00Z",
});

describe("TeacherSeriesSection (AF-046)", () => {
  beforeEach(() => {
    useAuthStore.setState({
      user: { id: "s1", name: "Huda", role: "supervisor", permissions: ["series_manage", "series_add_for_teacher"] } as User,
    });
    seriesBy = {};
    postAnswer = async () => ({ data: {} });
    get.mockClear();
    post.mockClear();
  });

  it("shows today's single section with one open مقرر", async () => {
    openList = list([openCourse("maryam")]);
    renderSection();
    const sections = await screen.findAllByTestId("teacher-series");
    expect(sections).toHaveLength(1);
    expect(sections[0]).toHaveTextContent("courses.teacherSeries.title سورة مريم");
    expect(screen.queryByTestId("teacher-series-courses")).toBeNull();
  });

  it("shows one section per open مقرر, each with «إضافة سلسلة لها»", async () => {
    openList = list([openCourse("maryam"), openCourse("hajj")]);
    seriesBy = { hajj: [series("r2", "hajj")] };
    renderSection();
    await screen.findByTestId("teacher-series-courses");
    const sections = screen.getAllByTestId("teacher-series");
    expect(sections.map((s) => s.getAttribute("data-course"))).toEqual(["maryam", "hajj"]);
    expect(sections[1]).toHaveTextContent("courses.teacherSeries.title سورة الحج");
    expect(await within(sections[1]!).findByText("سلسلة r2")).toBeInTheDocument();
    for (const s of sections) expect(within(s).getByTestId("add-series-for-teacher")).toBeInTheDocument();
    expect(get).toHaveBeenCalledWith("courses/hajj/series", expect.objectContaining({ params: { teacher_id: "t1" } }));
  });

  it("approves her pending series in a section", async () => {
    openList = list([openCourse("maryam"), openCourse("hajj")]);
    seriesBy = { hajj: [series("r2", "hajj", { approval: "pending", can_approve: true })] };
    postAnswer = async () => ({ data: series("r2", "hajj", { approval: "approved" }) });
    renderSection();
    const actions = await screen.findByTestId("approval-actions");
    fireEvent.click(within(actions).getByRole("button", { name: "courses.approval.approve" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("series/r2/approval", { decision: "approve" }));
  });

  it("adds for her in another مقرر and words a refused hour as hers («سلسلتها»)", async () => {
    openList = list([openCourse("maryam"), openCourse("hajj")]);
    postAnswer = async () =>
      Promise.reject({
        isAxiosError: true,
        response: {
          status: 409,
          data: { code: "teacher_time_clash", series_id: "r1", series_name: "حلقة الأحد", course_id: "maryam", course_name: "سورة مريم" },
        },
      });
    renderSection();
    await screen.findByTestId("teacher-series-courses");
    const hajj = screen.getAllByTestId("teacher-series")[1]!;
    fireEvent.click(within(hajj).getByTestId("add-series-for-teacher"));
    const form = within(hajj).getByTestId("series-form");
    fireEvent.click(within(form).getByRole("button", { name: "courses.series.addForHer" }));
    await waitFor(() => expect(post).toHaveBeenCalled());
    expect(post.mock.calls[0]![0]).toBe("courses/hajj/series");
    expect(post.mock.calls[0]![1]).toEqual(expect.objectContaining({ teacher_id: "t1", draft: false }));
    expect(await within(form).findByRole("alert")).toHaveTextContent("courses.refusal.timeClashHer حلقة الأحد | سورة مريم");
  });
});
