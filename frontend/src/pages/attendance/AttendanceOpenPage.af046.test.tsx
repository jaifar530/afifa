// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 phase W2 (build notes 1.8 W2): «حضور لم يؤخذ» with several مقررات.
// One open مقرر: no chips, no مقرر on the rows, the summary from the server's
// default (no `course_id`), as today. Several: a chip per open مقرر above the
// summary (the shown one pressed), a chip asks the summary of that مقرر, and
// each open حلقة names its مقرر.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { OpenCourse } from "../../data/courses";

const NAMES: Record<string, string> = { maryam: "سورة مريم", hajj: "سورة الحج" };

function openCourse(id: string): OpenCourse {
  return {
    id,
    name_ar: NAMES[id] ?? id,
    name_en: null,
    academic_year_id: "y1",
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
  };
}

const item = (id: string, courseId: string) => ({
  session_id: id,
  room_id: `room-${id}`,
  room_name: `Series ${id}`,
  teacher_id: "t1",
  teacher_name: "t1",
  teacher_full_name: "Teacher t1",
  sequence_no: 1,
  title: null,
  scheduled_at: "2030-02-02T14:00:00Z",
  due_at: "2030-02-02T15:00:00Z",
  timezone: "Asia/Muscat",
  students: 5,
  age_minutes: 70,
  reminder_sent_at: null,
  supervisor_told_at: null,
  course_id: courseId,
  course_name: NAMES[courseId],
});

const summary = (courseId: string) => ({
  course: { id: courseId, name_ar: NAMES[courseId], timezone: "Asia/Muscat", attendance_certificate_percent: courseId === "hajj" ? 80 : 75 },
  teachers: [],
  series: [],
  absences: [],
});

let open: OpenCourse[] = [];
const get = vi.fn<(url: string, opts?: { params?: Record<string, string> }) => Promise<unknown>>(async (url, opts) => {
  if (url === "courses/open") return { data: { courses: open, parallel_courses: true, teacher_course_limit: 1, series_approval: false, now: "" } };
  if (url === "attendance/open") return { data: { items: [item("s1", "maryam"), item("s2", "hajj")] } };
  if (url === "attendance/overview") return { data: summary(opts?.params?.course_id ?? "maryam") };
  return Promise.reject(new Error(`unexpected ${url}`));
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string, opts?: { params?: Record<string, string> }) => get(url, opts) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { AttendanceOpenPage } from "./AttendanceOpenPage";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <AttendanceOpenPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("AttendanceOpenPage (AF-046)", () => {
  beforeEach(() => {
    get.mockClear();
  });

  it("is today's page with one open مقرر", async () => {
    open = [openCourse("maryam")];
    renderPage();
    await screen.findByText("attendance.overview.seriesHint 75");
    expect(screen.queryByTestId("course-chips")).toBeNull();
    expect(screen.queryByTestId("course-chip")).toBeNull();
    expect(get).toHaveBeenCalledWith("attendance/overview", expect.not.objectContaining({ params: expect.anything() }));
  });

  it("offers a chip per open مقرر and names the مقرر on each open حلقة", async () => {
    open = [openCourse("maryam"), openCourse("hajj")];
    renderPage();
    const chips = await screen.findByTestId("course-chips");
    await screen.findByText("attendance.overview.seriesHint 75");
    expect(within(chips).getByRole("button", { name: "سورة مريم" })).toHaveAttribute("aria-pressed", "true");
    const groups = screen.getByTestId("open-groups");
    expect(within(groups).getAllByTestId("course-chip").map((c) => c.textContent)).toEqual(["سورة مريم", "سورة الحج"]);
    fireEvent.click(within(chips).getByRole("button", { name: "سورة الحج" }));
    await waitFor(() =>
      expect(get).toHaveBeenCalledWith("attendance/overview", expect.objectContaining({ params: { course_id: "hajj" } })),
    );
    expect(await screen.findByText("attendance.overview.seriesHint 80")).toBeInTheDocument();
    expect(within(chips).getByRole("button", { name: "سورة الحج" })).toHaveAttribute("aria-pressed", "true");
  });
});
