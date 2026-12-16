// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 phase W2 (build notes 1.5, 1.6, 1.8 W2): «أضيفي حلقاتكِ» with several
// مقررات. One open مقرر: today's page. Several: one block per مقرر, hers
// first, each with its own add button and series; `?course=` scrolls to its
// block; once an أميرة has confirmed series in `teacher_course_limit` مقررات
// of the year the other blocks say «بلغتِ الحدّ…» (per year; drafts do not
// count, as on the server; a مشرفة who teaches is not bound);
// approval badges; the clash and the limit refusals in words.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";
import type { OpenCourse, OpenCourses, Series } from "../../data/courses";

const NAMES: Record<string, string> = { maryam: "سورة مريم", hajj: "سورة الحج", anbiya: "سورة الأنبياء" };

function openCourse(id: string, over: Partial<OpenCourse> = {}): OpenCourse {
  return {
    id,
    name_ar: NAMES[id] ?? id,
    name_en: null,
    description_ar: `وصف ${NAMES[id] ?? id}`,
    description_en: null,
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
    my_series_count: 0,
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
  default_duration_minutes: 45,
  published_at: "2027-01-01T00:00:00Z",
  archived_at: null,
  state: "preparing",
  last_day_to_add: "2027-01-09",
  breaks: [],
};

let openList: OpenCourses;
let seriesBy: Record<string, Series[]>;
let createAnswer: () => Promise<unknown>;

function list(courses: OpenCourse[], over: Partial<OpenCourses> = {}): OpenCourses {
  return { courses, parallel_courses: true, teacher_course_limit: 1, series_approval: false, now: "2027-01-05T00:00:00Z", ...over };
}

const get = vi.fn<(url: string, opts?: unknown) => Promise<unknown>>(async (url) => {
  if (url === "courses/open") return { data: openList };
  if (url === "courses/current") return { data: { course: currentCourse, teacher_add_closed: false } };
  const m = /^courses\/([^/]+)\/series$/.exec(url);
  if (m) return { data: seriesBy[m[1]!] ?? [] };
  return Promise.reject(new Error(`unexpected ${url}`));
});
const post = vi.fn<(url: string, body: unknown) => Promise<unknown>>(async () => createAnswer());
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

import { MySeriesPage } from "./MySeriesPage";

function renderPage(at = "/my-series") {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[at]}>
        <MySeriesPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

function asTeacher(role: User["role"] = "teacher") {
  useAuthStore.setState({ user: { id: "t1", name: "Amal", role, permissions: ["series_manage"] } as User });
}

function blockOrder(): string[] {
  return screen.getAllByTestId(/^course-block-/).map((el) => el.getAttribute("data-testid")!.replace("course-block-", ""));
}

const refusal = (code: string, extra: Record<string, unknown>) => ({
  isAxiosError: true,
  response: { status: 409, data: { error: code, code, ...extra } },
});

describe("MySeriesPage (AF-046 several مقررات)", () => {
  const scrolled: string[] = [];
  const original = Element.prototype.scrollIntoView;

  beforeEach(() => {
    asTeacher();
    seriesBy = {};
    scrolled.length = 0;
    createAnswer = async () => ({ data: series("new", "hajj") });
    Element.prototype.scrollIntoView = function (this: Element) {
      scrolled.push(this.id);
    } as typeof Element.prototype.scrollIntoView;
    get.mockClear();
    post.mockClear();
  });
  afterEach(() => {
    Element.prototype.scrollIntoView = original;
  });

  it("shows today's page with one open مقرر", async () => {
    openList = list([openCourse("maryam")]);
    renderPage();
    expect(await screen.findByTestId("current-course")).toHaveTextContent("سورة مريم");
    expect(screen.queryByTestId(/^course-block-/)).toBeNull();
    expect(screen.getByRole("button", { name: "courses.series.addNew" })).toBeInTheDocument();
  });

  it("shows one block per open مقرر, hers first, each with its series and add button", async () => {
    openList = list([openCourse("maryam"), openCourse("hajj", { my_series_count: 1 }), openCourse("anbiya")], {
      teacher_course_limit: 3,
    });
    seriesBy = { hajj: [series("r1", "hajj")] };
    renderPage();
    await screen.findByTestId("course-block-hajj");
    expect(blockOrder()).toEqual(["hajj", "maryam", "anbiya"]);
    const hajj = screen.getByTestId("course-block-hajj");
    expect(hajj).toHaveTextContent("سورة الحج");
    expect(hajj).toHaveTextContent("وصف سورة الحج");
    expect(hajj).toHaveTextContent("courses.mySeries.lastDay");
    expect(await within(hajj).findByText("سلسلة r1")).toBeInTheDocument();
    expect(within(screen.getByTestId("course-block-maryam")).getByTestId("add-series-maryam")).toBeInTheDocument();
    expect(get).toHaveBeenCalledWith("courses/hajj/series", expect.objectContaining({ params: { teacher_id: "t1" } }));
    expect(get).toHaveBeenCalledWith("courses/anbiya/series", expect.objectContaining({ params: { teacher_id: "t1" } }));
    expect(screen.queryByTestId("current-course")).toBeNull();
  });

  it("scrolls to the block of ?course=", async () => {
    openList = list([openCourse("maryam"), openCourse("hajj")]);
    renderPage("/my-series?course=hajj");
    await screen.findByTestId("course-block-hajj");
    await waitFor(() => expect(scrolled).toEqual(["course-block-hajj"]));
  });

  it("says «بلغتِ الحدّ…» in the other blocks once she teaches in the limit", async () => {
    openList = list([openCourse("maryam", { my_series_count: 2 }), openCourse("hajj"), openCourse("anbiya")]);
    seriesBy = { maryam: [series("r1", "maryam"), series("r2", "maryam", { series_state: "draft" })] };
    renderPage();
    const hajj = await screen.findByTestId("course-block-hajj");
    expect(await within(hajj).findByTestId("limit-reached-hajj")).toHaveTextContent("courses.mySeries.limitReached");
    expect(within(hajj).queryByTestId("add-series-hajj")).toBeNull();
    expect(within(screen.getByTestId("course-block-anbiya")).getByTestId("limit-reached-anbiya")).toBeInTheDocument();
    // Her own مقرر keeps its add button.
    expect(within(screen.getByTestId("course-block-maryam")).getByTestId("add-series-maryam")).toBeInTheDocument();
  });

  it("counts the limit per academic year and lets a higher limit add", async () => {
    openList = list([
      openCourse("maryam", { my_series_count: 1 }),
      openCourse("hajj"),
      openCourse("anbiya", { academic_year_id: "y2", academic_year: "1449" }),
    ]);
    seriesBy = { maryam: [series("r1", "maryam")] };
    renderPage();
    await screen.findByTestId("course-block-hajj");
    expect(await screen.findByTestId("limit-reached-hajj")).toBeInTheDocument();
    // Another year: free.
    expect(screen.getByTestId("add-series-anbiya")).toBeInTheDocument();
  });

  it("does not count drafts (a copied year), as the server does not", async () => {
    openList = list([openCourse("maryam", { my_series_count: 1 }), openCourse("hajj")]);
    seriesBy = { maryam: [series("r1", "maryam", { series_state: "draft", can_confirm: true })] };
    renderPage();
    const maryam = await screen.findByTestId("course-block-maryam");
    await within(maryam).findByText("سلسلة r1");
    expect(screen.queryByTestId("limit-reached-hajj")).toBeNull();
    expect(screen.getByTestId("add-series-hajj")).toBeInTheDocument();
  });

  it("does not bind a مشرفة who teaches", async () => {
    asTeacher("supervisor");
    openList = list([openCourse("maryam", { my_series_count: 1 }), openCourse("hajj")]);
    seriesBy = { maryam: [series("r1", "maryam")] };
    renderPage();
    await screen.findByTestId("course-block-hajj");
    await within(screen.getByTestId("course-block-maryam")).findByText("سلسلة r1");
    expect(screen.queryByTestId("limit-reached-hajj")).toBeNull();
    expect(screen.getByTestId("add-series-hajj")).toBeInTheDocument();
  });

  it("shows the lock note in a block whose registration opened", async () => {
    openList = list([openCourse("maryam"), openCourse("hajj", { teacher_add_closed: true, state: "registration" })]);
    renderPage();
    const hajj = await screen.findByTestId("course-block-hajj");
    expect(within(hajj).getByTestId("add-closed")).toHaveTextContent("courses.mySeries.closed");
    expect(within(hajj).queryByTestId("add-series-hajj")).toBeNull();
    expect(within(screen.getByTestId("course-block-maryam")).queryByTestId("add-closed")).toBeNull();
  });

  it("adds a series in another مقرر's block (no length sent: the مقرر's default)", async () => {
    openList = list([openCourse("maryam"), openCourse("hajj")], { teacher_course_limit: 2 });
    renderPage();
    fireEvent.click(await screen.findByTestId("add-series-hajj"));
    const form = within(screen.getByTestId("course-block-hajj")).getByTestId("series-form");
    fireEvent.click(within(form).getByRole("button", { name: "courses.series.add" }));
    await waitFor(() => expect(post).toHaveBeenCalled());
    const [url, body] = post.mock.calls[0]!;
    expect(url).toBe("courses/hajj/series");
    expect(body).toEqual(expect.objectContaining({ weekday: 6, start_minute: 1200, delivery_mode: "online" }));
    expect(body).not.toHaveProperty("duration_minutes");
  });

  it("uses the current مقرر's default length in its own block", async () => {
    openList = list([openCourse("maryam"), openCourse("hajj")], { teacher_course_limit: 2 });
    renderPage();
    fireEvent.click(await screen.findByTestId("add-series-maryam"));
    const form = within(screen.getByTestId("course-block-maryam")).getByTestId("series-form");
    expect(within(form).getByLabelText("courses.series.duration")).toHaveValue(45);
  });

  it("takes another مقرر's default length from the open list and sends it (phase R)", async () => {
    openList = list([openCourse("maryam"), openCourse("hajj", { timezone: "Asia/Muscat", default_duration_minutes: 90 })], {
      teacher_course_limit: 2,
    });
    renderPage();
    fireEvent.click(await screen.findByTestId("add-series-hajj"));
    const form = within(screen.getByTestId("course-block-hajj")).getByTestId("series-form");
    expect(within(form).getByLabelText("courses.series.duration")).toHaveValue(90);
    fireEvent.click(within(form).getByRole("button", { name: "courses.series.add" }));
    await waitFor(() => expect(post).toHaveBeenCalled());
    expect(post.mock.calls[0]![1]).toEqual(expect.objectContaining({ duration_minutes: 90 }));
  });

  it("follows the server's limit_reached over its own count (phase R)", async () => {
    // She teaches in a finished مقرر of the year (not on the open list): the
    // server says reached in maryam; in hajj, where the lists alone would
    // count maryam's confirmed series, the server says it is not.
    openList = list([
      openCourse("maryam", { limit_reached: true }),
      openCourse("hajj", { my_series_count: 1, limit_reached: false }),
      openCourse("anbiya", { limit_reached: false }),
    ]);
    seriesBy = { hajj: [series("r1", "hajj")], anbiya: [] };
    renderPage();
    const maryam = await screen.findByTestId("course-block-maryam");
    expect(within(maryam).getByTestId("limit-reached-maryam")).toHaveTextContent("courses.mySeries.limitReached");
    expect(within(maryam).queryByTestId("add-series-maryam")).toBeNull();
    await within(screen.getByTestId("course-block-hajj")).findByText("سلسلة r1");
    expect(screen.queryByTestId("limit-reached-anbiya")).toBeNull();
    expect(screen.getByTestId("add-series-anbiya")).toBeInTheDocument();
  });

  it("names the series and the مقرر holding her hour", async () => {
    openList = list([openCourse("maryam", { my_series_count: 1 }), openCourse("hajj")], { teacher_course_limit: 2 });
    createAnswer = async () =>
      Promise.reject(
        refusal("teacher_time_clash", { series_id: "r1", series_name: "حلقة الأحد", course_id: "maryam", course_name: "سورة مريم" }),
      );
    renderPage();
    fireEvent.click(await screen.findByTestId("add-series-hajj"));
    const form = within(screen.getByTestId("course-block-hajj")).getByTestId("series-form");
    fireEvent.click(within(form).getByRole("button", { name: "courses.series.add" }));
    expect(await within(form).findByRole("alert")).toHaveTextContent("courses.refusal.timeClashOwn حلقة الأحد | سورة مريم");
  });

  it("explains the limit refusal from the server", async () => {
    openList = list([openCourse("maryam"), openCourse("hajj")], { teacher_course_limit: 2 });
    createAnswer = async () =>
      Promise.reject(refusal("teacher_course_limit", { limit: 1, courses: [{ id: "maryam", name_ar: "سورة مريم" }] }));
    renderPage();
    fireEvent.click(await screen.findByTestId("add-series-hajj"));
    const form = within(screen.getByTestId("course-block-hajj")).getByTestId("series-form");
    fireEvent.click(within(form).getByRole("button", { name: "courses.series.add" }));
    expect(await within(form).findByRole("alert")).toHaveTextContent("courses.refusal.courseLimitOwn 1 | سورة مريم");
  });

  it("shows approval badges and the approval note when approval is on", async () => {
    openList = list([openCourse("maryam", { my_series_count: 2 }), openCourse("hajj")], { series_approval: true });
    seriesBy = {
      maryam: [
        series("p1", "maryam", { approval: "pending" }),
        series("p2", "maryam", { approval: "returned", approval_note: "غيّري الساعة" }),
      ],
    };
    renderPage();
    expect(await screen.findByTestId("approval-on")).toHaveTextContent("courses.mySeries.approvalOn");
    const maryam = screen.getByTestId("course-block-maryam");
    const badges = await within(maryam).findAllByTestId("approval-badge");
    expect(badges.map((b) => b.textContent)).toEqual(["courses.approval.pending", "courses.approval.returned"]);
    expect(within(maryam).getByTestId("approval-note")).toHaveTextContent("غيّري الساعة");
  });
});
