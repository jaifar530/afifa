// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 phase W2 (build notes 1.7, 1.8 W2): «حلقات الأميرات». A مشرفة gets
// the server's default year (no years list); staff who manage مقررات pick
// another. Per أميرة her series with مقرر, day, time, seats and approval;
// course chips only when the year has more than one مقرر; «بانتظار الموافقة»
// filter; approve / return inline; the gaps panel names the أميرات without a
// series; a pending series whose مقرر is teaching is red.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";
import type { OverviewSeries, SeriesOverview } from "../../data/seriesOverview";

function s(id: string, courseId: string, over: Partial<OverviewSeries> = {}): OverviewSeries {
  return {
    id,
    name: `سلسلة ${id}`,
    course_id: courseId,
    course_name: courseId === "maryam" ? "سورة مريم" : "سورة الحج",
    weekday: 6,
    start_minute: 20 * 60,
    duration_minutes: 60,
    approval: null,
    approval_note: null,
    enrolled_count: 4,
    max_students: 15,
    can_approve: true,
    ...over,
  };
}

function overview(over: Partial<SeriesOverview> = {}): SeriesOverview {
  return {
    year: { id: "y1", name: "1448" },
    courses: [{ id: "maryam", name_ar: "سورة مريم", state: "preparing" }],
    teachers: [
      {
        id: "t1",
        name: "أمل",
        supervisor_name: "هدى",
        courses_count: 1,
        series: [s("r1", "maryam", { approval: "pending" }), s("r2", "maryam", { approval: "approved" })],
      },
      { id: "t2", name: "سارة", supervisor_name: "هدى", courses_count: 0, series: [] },
    ],
    gaps: { no_series: ["t2"], pending: 1, returned: 0 },
    ...over,
  };
}

const twoCourses = (): SeriesOverview =>
  overview({
    courses: [
      { id: "maryam", name_ar: "سورة مريم", state: "running" },
      { id: "hajj", name_ar: "سورة الحج", state: "preparing" },
    ],
    teachers: [
      {
        id: "t1",
        name: "أمل",
        supervisor_name: "هدى",
        courses_count: 2,
        series: [s("r1", "maryam", { approval: "pending" }), s("r3", "hajj", { approval: "returned", approval_note: "غيّري الساعة" })],
      },
      { id: "t3", name: "منى", supervisor_name: "ريم", courses_count: 1, series: [s("r4", "hajj", { approval: "approved" })] },
      { id: "t2", name: "سارة", supervisor_name: null, courses_count: 0, series: [] },
    ],
    gaps: { no_series: ["t2"], pending: 1, returned: 1 },
  });

let openCourses: { id: string; academic_year_id: string; academic_year: string; state: string }[] | null = null;
let answer: () => SeriesOverview | Promise<never>;
const years = [
  { id: "y2", name: "1449", courses_count: 1, series_count: 0, enrolled_count: 0, created_at: "" },
  { id: "y1", name: "1448", courses_count: 2, series_count: 3, enrolled_count: 9, created_at: "" },
];

const get = vi.fn<(url: string, opts?: { params?: Record<string, string> }) => Promise<unknown>>(async (url) => {
  if (url === "supervision/series-overview") return { data: await answer() };
  if (url === "admin/academic-years") return { data: years };
  if (url === "courses/open" && openCourses) return { data: { courses: openCourses } };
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

import { SeriesOverviewPage } from "./SeriesOverviewPage";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <SeriesOverviewPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

function as(role: User["role"], permissions: string[]) {
  useAuthStore.setState({ user: { id: `${role}-1`, name: role, role, permissions } as User });
}

const SUPERVISOR = ["supervision_view", "series_manage", "series_add_for_teacher"];
const ADMIN = ["supervision_view", "series_manage", "series_add_for_teacher", "courses_manage", "users_manage"];

describe("SeriesOverviewPage", () => {
  beforeEach(() => {
    as("supervisor", SUPERVISOR);
    answer = () => overview();
    openCourses = null;
    get.mockClear();
    post.mockClear();
  });

  it("shows a مشرفة her أميرات' series for the default year, without course chips for one مقرر", async () => {
    renderPage();
    expect(await screen.findByTestId("overview-year")).toHaveTextContent("courses.overview.year 1448");
    expect(get).toHaveBeenCalledWith("supervision/series-overview", expect.not.objectContaining({ params: expect.anything() }));
    expect(get).not.toHaveBeenCalledWith("admin/academic-years", expect.anything());
    const row = screen.getByTestId("overview-series-r1");
    expect(row).toHaveTextContent("سلسلة r1");
    expect(row).toHaveTextContent("courses.weekdays.sun 20:00");
    expect(row).toHaveTextContent("courses.series.seats 4 | 15");
    expect(within(row).getByTestId("approval-badge")).toHaveTextContent("courses.approval.pending");
    expect(within(screen.getByTestId("overview-series-r2")).getByTestId("approval-badge")).toHaveTextContent(
      "courses.approval.approved",
    );
    // One مقرر: no chips, no مقرر on the rows.
    expect(screen.queryByRole("button", { name: "courses.overview.allCourses" })).toBeNull();
    expect(screen.queryByTestId("course-chip")).toBeNull();
    // Gaps: names resolved from the list, counts.
    const gaps = screen.getByTestId("overview-gaps");
    expect(within(gaps).getByTestId("gap-pending")).toHaveTextContent("courses.overview.pendingCount 1");
    expect(within(gaps).getByTestId("gap-returned")).toHaveTextContent("courses.overview.returnedCount 0");
    expect(within(gaps).getByRole("link", { name: "سارة" })).toHaveAttribute("href", "/supervision/teachers/t2");
    // Her أميرات share one مشرفة: not named on each card.
    expect(screen.queryByText(/courses.overview.supervisor/)).toBeNull();
    expect(screen.getByTestId("overview-teacher-t2")).toHaveTextContent("courses.overview.teacherNone");
  });

  it("filters by مقرر with chips when the year has several, and names the مقرر on each row", async () => {
    answer = () => twoCourses();
    renderPage();
    const group = await screen.findByRole("group", { name: "courses.overview.filterLabel" });
    expect(within(group).getByRole("button", { name: "courses.overview.allCourses" })).toHaveAttribute("aria-pressed", "true");
    expect(within(screen.getByTestId("overview-series-r3")).getByTestId("course-chip")).toHaveTextContent("سورة الحج");
    fireEvent.click(within(group).getByRole("button", { name: "سورة الحج" }));
    expect(screen.queryByTestId("overview-series-r1")).toBeNull();
    expect(screen.getByTestId("overview-series-r3")).toBeInTheDocument();
    expect(screen.getByTestId("overview-series-r4")).toBeInTheDocument();
    // A أميرة with no series in that مقرر leaves the list while filtering.
    expect(screen.queryByTestId("overview-teacher-t2")).toBeNull();
    // Several مشرفات in the list: each card names hers.
    expect(screen.getByTestId("overview-teacher-t3")).toHaveTextContent("courses.overview.supervisor ريم");
  });

  it("shows only the series waiting for approval with «بانتظار الموافقة»", async () => {
    answer = () => twoCourses();
    renderPage();
    fireEvent.click(await screen.findByTestId("filter-pending"));
    expect(screen.getByTestId("filter-pending")).toHaveAttribute("aria-pressed", "true");
    expect(screen.getByTestId("overview-series-r1")).toBeInTheDocument();
    expect(screen.queryByTestId("overview-series-r3")).toBeNull();
    expect(screen.queryByTestId("overview-teacher-t3")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "سورة الحج" }));
    expect(screen.getByText("courses.overview.emptyFiltered")).toBeInTheDocument();
  });

  it("marks a pending series red once its مقرر teaches, and shows a returned note", async () => {
    answer = () => twoCourses();
    renderPage();
    const r1 = await screen.findByTestId("overview-series-r1");
    expect(within(r1).getByTestId("approval-overdue")).toHaveTextContent("courses.approval.overdue");
    expect(screen.getByTestId("overview-series-r3")).toHaveTextContent("courses.approval.note غيّري الساعة");
    expect(within(screen.getByTestId("overview-series-r3")).queryByTestId("approval-overdue")).toBeNull();
  });

  it("approves inline and says so", async () => {
    renderPage();
    const row = await screen.findByTestId("overview-series-r1");
    // Only the pending series has the buttons.
    expect(within(screen.getByTestId("overview-series-r2")).queryByTestId("approval-actions")).toBeNull();
    fireEvent.click(within(row).getByRole("button", { name: "courses.approval.approve" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("series/r1/approval", { decision: "approve" }));
    expect(await screen.findByRole("status")).toHaveTextContent("courses.approval.approvedDone");
  });

  it("returns inline with a note", async () => {
    renderPage();
    const row = await screen.findByTestId("overview-series-r1");
    fireEvent.click(within(row).getByRole("button", { name: "courses.approval.return" }));
    fireEvent.change(within(row).getByLabelText("courses.approval.returnNote"), { target: { value: "وقت آخر" } });
    fireEvent.click(within(row).getByRole("button", { name: "courses.approval.returnSend" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("series/r1/approval", { decision: "return", note: "وقت آخر" }));
    expect(await screen.findByRole("status")).toHaveTextContent("courses.approval.returnedDone");
  });

  it("hides the buttons where the server says she may not decide", async () => {
    answer = () =>
      overview({
        teachers: [{ id: "t1", name: "أمل", supervisor_name: null, courses_count: 1, series: [s("r1", "maryam", { approval: "pending", can_approve: false })] }],
      });
    renderPage();
    const row = await screen.findByTestId("overview-series-r1");
    expect(within(row).queryByTestId("approval-actions")).toBeNull();
  });

  it("lets staff who manage مقررات pick another year", async () => {
    as("admin", ADMIN);
    renderPage();
    const select = await screen.findByLabelText("courses.overview.yearLabel");
    expect(select).toHaveValue("y1");
    fireEvent.change(select, { target: { value: "y2" } });
    await waitFor(() =>
      expect(get).toHaveBeenCalledWith("supervision/series-overview", expect.objectContaining({ params: { academic_year_id: "y2" } })),
    );
  });

  // AF-069: next year's حلقات looked lost to a مشرفة: the page shows one year.
  it("tells a مشرفة that it shows one year, and lets her pick next year's open مقرر", async () => {
    openCourses = [
      { id: "maryam", academic_year_id: "y1", academic_year: "1448", state: "running" },
      { id: "next", academic_year_id: "y2", academic_year: "1449", state: "preparing" },
    ];
    renderPage();
    const select = await screen.findByLabelText("courses.overview.yearLabel");
    expect(screen.getByTestId("overview-one-year")).toHaveTextContent("courses.overview.oneYearShown");
    expect(within(select).getAllByRole("option").map((o) => o.textContent)).toEqual(["1448", "1449"]);
    expect(select).toHaveValue("y1");
    fireEvent.change(select, { target: { value: "y2" } });
    await waitFor(() =>
      expect(get).toHaveBeenCalledWith("supervision/series-overview", expect.objectContaining({ params: { academic_year_id: "y2" } })),
    );
    expect(get).not.toHaveBeenCalledWith("admin/academic-years", expect.anything());
  });

  it("has no year list and no such line while one year is open", async () => {
    openCourses = [{ id: "maryam", academic_year_id: "y1", academic_year: "1448", state: "running" }];
    renderPage();
    await screen.findByTestId("overview-year");
    await waitFor(() => expect(get).toHaveBeenCalledWith("courses/open", expect.anything()));
    expect(screen.queryByLabelText("courses.overview.yearLabel")).toBeNull();
    expect(screen.queryByTestId("overview-one-year")).toBeNull();
  });

  it("counts the أميرات without a series from the server, naming those it can", async () => {
    answer = () => overview({ gaps: { no_series: ["t2", "t9"], pending: 1, returned: 0 } });
    renderPage();
    const gaps = await screen.findByTestId("overview-gaps");
    expect(gaps).toHaveTextContent("courses.overview.noSeries 2");
    expect(within(screen.getByTestId("gap-no-series")).getAllByRole("link")).toHaveLength(1);
  });

  it("says when it cannot load", async () => {
    answer = () => Promise.reject(new Error("boom"));
    renderPage();
    expect(await screen.findByRole("alert")).toHaveTextContent("courses.overview.loadError");
  });

  it("says when no year has open مقررات", async () => {
    answer = () => overview({ year: null, courses: [], teachers: [], gaps: { no_series: [], pending: 0, returned: 0 } });
    renderPage();
    expect(await screen.findByTestId("overview-year")).toHaveTextContent("courses.overview.noYear");
  });
});
