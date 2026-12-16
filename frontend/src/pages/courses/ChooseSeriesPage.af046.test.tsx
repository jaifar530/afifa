// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 phase W1 (build notes 1.8 W1): «اختاري حلقتك» with several مقررات.
// One open مقرر: no picker, today's page from `courses/current/series-choice`.
// Three: step one shows a card per مقرر, hers first marked «مقرركِ», the others
// saying where she is registered; a card opens step two (`?course=`), the
// مقرر's list from `courses/{id}/series-choice` with a back row; a series of
// another مقرر offers «الانتقال إلى هذا المقرر» behind a confirmation naming
// both, or a line that her مشرفة moves her; `already_in_other_course` names her
// seat.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";
import type { OpenCourse, OpenCourses } from "../../data/courses";
import type { ChoiceSeries, SeriesChoice } from "../../data/seriesChoice";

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
    ...over,
  };
}

function row(id: string, over: Partial<ChoiceSeries> = {}): ChoiceSeries {
  return {
    id,
    name: `سلسلة ${id}`,
    teacher_id: `t-${id}`,
    teacher_name: `أميرة ${id}`,
    weekday: 6,
    start_minute: 20 * 60,
    duration_minutes: 60,
    timezone: "Asia/Muscat",
    delivery_mode: "online",
    institution_code: null,
    institution_name: null,
    place_name: null,
    max_students: 15,
    enrolled_count: 3,
    next_session_at: null,
    first_session_at: null,
    seats_left: 12,
    full: false,
    ...over,
  };
}

function choice(courseId: string, over: Partial<SeriesChoice> = {}): SeriesChoice {
  return {
    course: {
      id: courseId,
      name_ar: NAMES[courseId] ?? courseId,
      name_en: null,
      academic_year: "1448",
      timezone: "Asia/Muscat",
      registration_opens_at: "2027-01-10T04:00:00Z",
      registration_closes_at: "2027-01-20T04:00:00Z",
      teaching_starts_on: "2027-01-24",
      teaching_ends_on: "2027-05-30",
      state: "registration",
    },
    window: "open",
    is_student: true,
    university_email_required: false,
    mine: null,
    my_status: null,
    can_subscribe: true,
    can_switch: false,
    can_leave: false,
    series: [row("a"), row("b")],
    total: 2,
    institutions: [],
    now: "2027-01-12T00:00:00Z",
    other_seat: null,
    can_move_here: false,
    ...over,
  };
}

let openList: OpenCourses;
let choices: Record<string, SeriesChoice>;

const get = vi.fn<(url: string, opts?: { params?: Record<string, string> }) => Promise<unknown>>(async (url) => {
  if (url === "courses/open") return { data: openList };
  if (url in choices) return { data: choices[url] };
  return Promise.reject(new Error(`unexpected ${url}`));
});
const post = vi.fn<(url: string, body: unknown) => Promise<unknown>>(async () => ({ data: {} }));
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: { params?: Record<string, string> }) => get(url, opts),
    post: (url: string, body: unknown) => post(url, body),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { ChooseSeriesPage } from "./ChooseSeriesPage";

function Where() {
  const loc = useLocation();
  return <p data-testid="where">{`${loc.pathname}${loc.search}`}</p>;
}

function renderPage(at = "/choose-series") {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[at]}>
        <Routes>
          <Route
            path="/choose-series"
            element={
              <>
                <ChooseSeriesPage />
                <Where />
              </>
            }
          />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const list = (courses: OpenCourse[]): OpenCourses => ({
  courses,
  parallel_courses: true,
  teacher_course_limit: 1,
  series_approval: false,
  now: "2027-01-12T00:00:00Z",
});

describe("ChooseSeriesPage with several مقررات (AF-046)", () => {
  beforeEach(() => {
    get.mockClear();
    post.mockClear();
    choices = {};
    useAuthStore.setState({
      user: { id: "s1", name: "Sara", role: "student", timezone: "Asia/Muscat", permissions: ["room_join"] } as User,
    });
  });

  it("one open مقرر: no picker, today's page from the current address", async () => {
    openList = list([openCourse("maryam")]);
    choices["courses/current/series-choice"] = choice("maryam");
    renderPage("/choose-series?course=maryam");
    expect(await screen.findAllByTestId("series-row")).toHaveLength(2);
    expect(screen.queryByTestId("course-picker")).toBeNull();
    expect(screen.queryByTestId("choose-back")).toBeNull();
    expect(screen.getByTestId("choose-window")).toHaveTextContent("سورة مريم");
    expect(get.mock.calls.some(([u]) => u.endsWith("/series-choice") && u !== "courses/current/series-choice")).toBe(false);
  });

  it("three: a card each, hers first marked «مقرركِ», the others say where she is", async () => {
    const seat = { room_id: "r1", room_name: "سلسلة آمنة", status: "approved" as const };
    openList = list([
      openCourse("hajj", { year_seat: { ...seat, course_id: "maryam", course_name: "سورة مريم" } }),
      openCourse("maryam", { my_seat: seat }),
      openCourse("anbiya", { state: "preparing", year_seat: { ...seat, course_id: "maryam", course_name: "سورة مريم" } }),
    ]);
    renderPage();
    const cards = await screen.findAllByTestId("course-card");
    expect(cards).toHaveLength(3);
    expect(cards[0]).toHaveTextContent("سورة مريم");
    expect(cards[0]).toHaveAttribute("data-mine", "true");
    expect(cards[0]).toHaveTextContent("courses.choose.yourCourse");
    expect(within(cards[0]).getByTestId("course-my-seat")).toHaveTextContent("سلسلة آمنة");
    expect(cards[0]).toHaveAttribute("href", "/choose-series?course=maryam");
    expect(cards[1]).toHaveTextContent("سورة الحج");
    expect(cards[1]).toHaveTextContent("وصف سورة الحج");
    expect(within(cards[1]).getByTestId("course-year-seat")).toHaveTextContent("courses.choose.inOtherCourse سورة مريم");
    expect(within(cards[1]).getByTestId("course-state")).toHaveTextContent("courses.choose.state.registration");
    expect(within(cards[2]).getByTestId("course-state")).toHaveTextContent("courses.choose.state.preparing");
    expect(cards[1]).toHaveTextContent("courses.choose.courseCounts 4 | 30");
    expect(cards[1]).toHaveTextContent("courses.choose.courseTeaching");
    // No series list yet.
    expect(screen.queryByTestId("choose-list")).toBeNull();
  });

  it("step two lists that مقرر's series with a back row to the cards", async () => {
    openList = list([openCourse("maryam"), openCourse("hajj")]);
    choices["courses/hajj/series-choice"] = choice("hajj");
    renderPage("/choose-series?course=hajj");
    expect(await screen.findAllByTestId("series-row")).toHaveLength(2);
    const back = screen.getByTestId("choose-back");
    expect(back).toHaveTextContent("courses.choose.back · سورة الحج");
    expect(back).toHaveAttribute("href", "/choose-series");
    // Not a seat yet: the ordinary subscribe.
    fireEvent.click(within(screen.getAllByTestId("series-row")[0]!).getByRole("button", { name: "courses.choose.subscribe" }));
    fireEvent.click(await screen.findByTestId("choose-confirm-yes"));
    await waitFor(() => expect(post).toHaveBeenCalledWith("series/a/subscribe", {}));
    fireEvent.click(back);
    expect(await screen.findAllByTestId("course-card")).toHaveLength(2);
  });

  it("a series of another مقرر: «الانتقال إلى هذا المقرر» behind a confirmation naming both", async () => {
    openList = list([openCourse("maryam"), openCourse("hajj")]);
    choices["courses/hajj/series-choice"] = choice("hajj", {
      can_subscribe: false,
      other_seat: { course_id: "maryam", course_name: "سورة مريم", room_id: "r1", room_name: "سلسلة آمنة", status: "approved" },
      can_move_here: true,
    });
    renderPage("/choose-series?course=hajj");
    const other = await screen.findByTestId("other-seat");
    expect(other).toHaveTextContent("courses.choose.otherSeat.body سلسلة آمنة | سورة مريم");
    expect(within(other).getByRole("link", { name: "courses.choose.otherSeat.open" })).toHaveAttribute(
      "href",
      "/choose-series?course=maryam",
    );
    expect(screen.queryByTestId("move-by-staff")).toBeNull();
    const rows = screen.getAllByTestId("series-row");
    expect(within(rows[0]!).queryByRole("button", { name: "courses.choose.subscribe" })).toBeNull();
    fireEvent.click(within(rows[1]!).getByRole("button", { name: "courses.choose.moveCourse" }));
    const dialog = await screen.findByTestId("choose-confirm");
    expect(dialog).toHaveTextContent(
      "courses.choose.confirm.moveCourseBody سلسلة آمنة | سورة مريم | سلسلة b | أميرة b | سورة الحج",
    );
    expect(post).not.toHaveBeenCalled();
    fireEvent.click(screen.getByTestId("choose-confirm-yes"));
    await waitFor(() => expect(post).toHaveBeenCalledWith("series/b/switch", {}));
    expect(await screen.findByTestId("choose-notice")).toHaveTextContent("courses.choose.done.movedCourse");
  });

  it("where she may not move herself, no button and a line that her مشرفة moves her", async () => {
    openList = list([openCourse("maryam"), openCourse("hajj", { state: "running" })]);
    choices["courses/hajj/series-choice"] = choice("hajj", {
      can_subscribe: false,
      other_seat: { course_id: "maryam", course_name: "سورة مريم", room_id: "r1", room_name: "سلسلة آمنة", status: "approved" },
      can_move_here: false,
    });
    renderPage("/choose-series?course=hajj");
    expect(await screen.findByTestId("move-by-staff")).toHaveTextContent("courses.choose.moveByStaff");
    for (const r of screen.getAllByTestId("series-row")) expect(within(r).queryByRole("button")).toBeNull();
  });

  it("explains already_in_other_course with the seat she holds", async () => {
    openList = list([openCourse("maryam"), openCourse("hajj")]);
    choices["courses/hajj/series-choice"] = choice("hajj");
    post.mockRejectedValueOnce({
      isAxiosError: true,
      response: {
        status: 409,
        data: {
          error: "already_in_other_course",
          code: "already_in_other_course",
          room_id: "r1",
          room_name: "سلسلة آمنة",
          course_id: "maryam",
          course_name: "سورة مريم",
        },
      },
    });
    renderPage("/choose-series?course=hajj");
    fireEvent.click(within((await screen.findAllByTestId("series-row"))[0]!).getByRole("button", { name: "courses.choose.subscribe" }));
    fireEvent.click(await screen.findByTestId("choose-confirm-yes"));
    expect(await screen.findByTestId("choose-notice")).toHaveTextContent(
      "courses.choose.errors.already_in_other_course سلسلة آمنة | سورة مريم",
    );
  });

  it("phase R: without her seat in the refusal (the index backstop), the plain sentence", async () => {
    openList = list([openCourse("maryam"), openCourse("hajj")]);
    choices["courses/hajj/series-choice"] = choice("hajj");
    post.mockRejectedValueOnce({
      isAxiosError: true,
      response: { status: 409, data: { error: "already_in_other_course", code: "already_in_other_course" } },
    });
    renderPage("/choose-series?course=hajj");
    fireEvent.click(within((await screen.findAllByTestId("series-row"))[0]!).getByRole("button", { name: "courses.choose.subscribe" }));
    fireEvent.click(await screen.findByTestId("choose-confirm-yes"));
    const notice = await screen.findByTestId("choose-notice");
    expect(notice).toHaveTextContent("courses.choose.errors.already_in_other_course_plain");
    expect(notice).not.toHaveTextContent("—");
  });

  it("phase R (plan M8a): a card says the earlier year she studied that مقرر", async () => {
    openList = list([openCourse("maryam", { earlier_year: "١٤٤٧هـ" }), openCourse("hajj", { earlier_year: null })]);
    renderPage();
    const cards = await screen.findAllByTestId("course-card");
    expect(within(cards[0]!).getByTestId("course-earlier-year")).toHaveTextContent("courses.choose.earlierYear ١٤٤٧هـ");
    expect(within(cards[1]!).queryByTestId("course-earlier-year")).toBeNull();
  });

  it("a مقرر that is not open: the cards and a note", async () => {
    openList = list([openCourse("maryam"), openCourse("hajj")]);
    renderPage("/choose-series?course=قديم");
    expect(await screen.findByTestId("course-not-open")).toHaveTextContent("courses.choose.courseNotOpen");
    expect(screen.getAllByTestId("course-card")).toHaveLength(2);
  });
});
