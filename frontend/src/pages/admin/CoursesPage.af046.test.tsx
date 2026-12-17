// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 phase W1 (build notes 1.8 W1, D7): «المقررات» grouped by academic
// year (newest first) with totals and the year's actions, «نسخ داخل العام» on
// each مقرر, and the card «إعدادات المقررات» per role.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";
import type { AcademicYear, Course, CourseSettings } from "../../data/courses";

function course(id: string, name: string, yearId: string, yearName: string, over: Partial<Course> = {}): Course {
  return {
    id,
    name_ar: name,
    name_en: null,
    academic_year: yearName,
    academic_year_id: yearId,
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
    state: "registration",
    last_day_to_add: "2027-01-09",
    breaks: [{ starts_on: "2027-03-01", ends_on: "2027-03-07", label: "عيد" }],
    ...over,
  };
}

const year = (id: string, name: string, n: number): AcademicYear => ({
  id,
  name,
  courses_count: n,
  series_count: n * 3,
  enrolled_count: n * 20,
  created_at: "2026-12-01T00:00:00Z",
});

let courses: Course[];
let years: AcademicYear[] | null;
let settings: CourseSettings | null;

const get = vi.fn(async (url: string) => {
  if (url === "admin/courses") return { data: courses };
  if (url === "admin/academic-years" && years) return { data: years };
  if (url === "admin/course-settings" && settings) return { data: settings };
  return Promise.reject(new Error(`unexpected ${url}`));
});
type Write = (url: string, body: Record<string, unknown>) => Promise<{ data: unknown }>;
const post = vi.fn<Write>(async (url) => {
  if (url.endsWith("/archive")) return { data: { archived: 2, skipped: 1 } };
  if (url.endsWith("/copy")) return { data: { year: { id: "y3", name: "1449" }, courses: [courses[0], courses[1]] } };
  if (url.endsWith("/clone"))
    return { data: { ...courses[0], id: "c9", name_ar: "سورة الحج", drafts: 0, skipped: [], needs_place: [] } };
  return { data: {} };
});
const put = vi.fn<Write>(async (url, body) => {
  if (url === "admin/course-settings") return { data: { ...settings, ...body, approved_now: 4 } };
  return { data: { id: "y2", name: body.name } };
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    post: (url: string, body: Record<string, unknown>) => post(url, body),
    put: (url: string, body: Record<string, unknown>) => put(url, body),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { CoursesPage, groupByYear } from "./CoursesPage";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/admin/courses"]}>
        <Routes>
          <Route path="/admin/courses" element={<CoursesPage />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const admin = { id: "a1", role: "admin", permissions: ["courses_manage", "operations_settings", "app_settings"] } as unknown as User;
const staff = { id: "p1", role: "platform_staff", permissions: ["courses_manage", "operations_settings"] } as unknown as User;
const refusal = (code: string, extra: Record<string, unknown> = {}) => ({
  isAxiosError: true,
  response: { status: 409, data: { error: code, code, ...extra } },
});

describe("«المقررات» by academic year (AF-046)", () => {
  beforeEach(() => {
    get.mockClear();
    post.mockClear();
    put.mockClear();
    courses = [
      course("c1", "سورة مريم", "y2", "1448"),
      course("c2", "سورة الحج", "y2", "1448", { sort_order: 1 }),
      course("c0", "سورة النور", "y1", "1447", { state: "finished" }),
    ];
    years = [year("y2", "1448", 2), year("y1", "1447", 1)];
    settings = null;
    useAuthStore.setState({ user: admin });
  });
  afterEach(() => vi.restoreAllMocks());

  it("groups the مقررات by year, newest first, with the year's totals", async () => {
    renderPage();
    const groups = await screen.findAllByTestId("year-group");
    expect(groups).toHaveLength(2);
    expect(within(groups[0]!).getByTestId("year-heading")).toHaveTextContent("courses.years.heading 1448");
    expect(within(groups[0]!).getByTestId("year-totals")).toHaveTextContent("courses.years.totals 2 | 6 | 40");
    expect(within(groups[0]!).getAllByTestId("course-row").map((r) => r.textContent)).toEqual([
      expect.stringContaining("سورة مريم"),
      expect.stringContaining("سورة الحج"),
    ]);
    expect(within(groups[1]!).getByTestId("year-heading")).toHaveTextContent("1447");
    expect(within(groups[1]!).getAllByTestId("course-row")).toHaveLength(1);
  });

  it("groups by the year's text without the years list (older server), no actions", () => {
    const g = groupByYear(
      [course("a", "أ", "", "١٤٤٧هـ", { academic_year_id: undefined }), course("b", "ب", "", "1448", { academic_year_id: undefined }), course("c", "ج", "", "1447", { academic_year_id: undefined })],
      null,
    );
    expect(g.map((x) => [x.name, x.courses.map((c) => c.id)])).toEqual([
      ["1448", ["b"]],
      ["١٤٤٧هـ", ["a", "c"]],
    ]);
    expect(g.every((x) => x.year === null)).toBe(true);
  });

  it("copies a year into a new year with the weeks and its name", async () => {
    renderPage();
    const group = (await screen.findAllByTestId("year-group"))[0]!;
    fireEvent.click(within(group).getByTestId("year-copy"));
    const form = within(group).getByTestId("year-copy-form");
    expect(within(form).getByLabelText("courses.years.copyWeeks")).toHaveValue(52);
    fireEvent.submit(form);
    expect(await within(form).findByRole("alert")).toHaveTextContent("courses.years.nameRequired");
    fireEvent.change(within(form).getByLabelText("courses.years.copyName"), { target: { value: "1449" } });
    fireEvent.change(within(form).getByLabelText("courses.years.copyWeeks"), { target: { value: "105" } });
    fireEvent.submit(form);
    expect(await within(form).findByRole("alert")).toHaveTextContent("courses.years.weeksInvalid");
    fireEvent.change(within(form).getByLabelText("courses.years.copyWeeks"), { target: { value: "51" } });
    fireEvent.submit(form);
    await waitFor(() => expect(post).toHaveBeenCalledWith("admin/academic-years/y2/copy", { name: "1449", weeks: 51 }));
    expect(await within(group).findByRole("status")).toHaveTextContent("courses.years.copyDone 1449 | 2");
  });

  it("copies into an existing year by its id", async () => {
    renderPage();
    const group = (await screen.findAllByTestId("year-group"))[1]!;
    fireEvent.click(within(group).getByTestId("year-copy"));
    const form = within(group).getByTestId("year-copy-form");
    fireEvent.change(within(form).getByLabelText("courses.years.copyTarget"), { target: { value: "y2" } });
    expect(within(form).queryByLabelText("courses.years.copyName")).toBeNull();
    fireEvent.submit(form);
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("admin/academic-years/y1/copy", { academic_year_id: "y2", weeks: 52 }),
    );
  });

  it("archives the finished مقررات of a year after a confirmation and says what it did", async () => {
    const confirm = vi.spyOn(window, "confirm").mockReturnValueOnce(false).mockReturnValueOnce(true);
    renderPage();
    const group = (await screen.findAllByTestId("year-group"))[1]!;
    fireEvent.click(within(group).getByTestId("year-archive"));
    expect(post).not.toHaveBeenCalled();
    fireEvent.click(within(group).getByTestId("year-archive"));
    expect(confirm).toHaveBeenLastCalledWith("courses.years.archiveConfirm 1447");
    await waitFor(() => expect(post).toHaveBeenCalledWith("admin/academic-years/y1/archive", {}));
    expect(await within(group).findByRole("status")).toHaveTextContent("courses.years.archiveDone 2 | 1");
  });

  it("renames a year; a name that exists is refused in words", async () => {
    put.mockRejectedValueOnce(refusal("year_exists", { id: "y1" }));
    renderPage();
    const group = (await screen.findAllByTestId("year-group"))[0]!;
    fireEvent.click(within(group).getByTestId("year-rename"));
    const form = within(group).getByTestId("year-rename-form");
    fireEvent.change(within(form).getByLabelText("courses.years.renameLabel"), { target: { value: "1447" } });
    fireEvent.submit(form);
    expect(await within(form).findByRole("alert")).toHaveTextContent("courses.errors.year_exists");
    fireEvent.change(within(form).getByLabelText("courses.years.renameLabel"), { target: { value: "١٤٤٨هـ" } });
    fireEvent.submit(form);
    await waitFor(() => expect(put).toHaveBeenLastCalledWith("admin/academic-years/y2", { name: "١٤٤٨هـ" }));
    expect(await within(group).findByRole("status")).toHaveTextContent("courses.years.renameDone");
  });

  it("merges a year into another after a confirmation naming both; two seats are refused with the count", async () => {
    vi.spyOn(window, "confirm").mockReturnValue(true);
    post.mockRejectedValueOnce(refusal("two_seats_in_year", { count: 3 }));
    renderPage();
    const group = (await screen.findAllByTestId("year-group"))[1]!;
    fireEvent.click(within(group).getByTestId("year-merge"));
    const form = within(group).getByTestId("year-merge-form");
    fireEvent.change(within(form).getByLabelText("courses.years.mergeInto"), { target: { value: "y2" } });
    fireEvent.submit(form);
    expect(window.confirm).toHaveBeenCalledWith("courses.years.mergeConfirm 1447 | 1448");
    await waitFor(() => expect(post).toHaveBeenCalledWith("admin/academic-years/y1/merge", { into_id: "y2" }));
    expect(await within(form).findByRole("alert")).toHaveTextContent(
      "courses.errors.two_seats_in_year courses.years.twoSeatsCount 3",
    );
  });

  it("«نسخ داخل العام»: a new name, the same year and dates, no series", async () => {
    renderPage();
    const row = (await screen.findAllByTestId("course-row"))[0]!;
    const li = row.closest("li")!;
    fireEvent.click(within(li).getByTestId("clone-in-year"));
    const form = within(li).getByTestId("clone-in-year-form");
    fireEvent.change(within(form).getByLabelText("courses.fields.nameAr"), { target: { value: "سورة الحج" } });
    fireEvent.submit(form);
    await waitFor(() => expect(post).toHaveBeenCalledWith("admin/courses/c1/clone", expect.anything()));
    expect(post.mock.calls[0]![1]).toMatchObject({
      name_ar: "سورة الحج",
      academic_year_id: "y2",
      academic_year: "1448",
      registration_opens_at: "2027-01-10T04:00:00Z",
      teaching_starts_on: "2027-01-24",
      breaks: [{ starts_on: "2027-03-01", ends_on: "2027-03-07", label: "عيد" }],
      copy_series: false,
    });
    const done = await within(li).findByRole("status");
    expect(done).toHaveTextContent("courses.cloneInYear.done سورة الحج");
    expect(within(done).getByRole("link")).toHaveAttribute("href", "/admin/courses/c9");
  });
});

describe("«إعدادات المقررات» (AF-046)", () => {
  beforeEach(() => {
    get.mockClear();
    put.mockClear();
    courses = [course("c1", "سورة مريم", "y2", "1448")];
    years = [year("y2", "1448", 1)];
  });
  afterEach(() => vi.restoreAllMocks());

  it("the super admin changes all three; only the changed keys are sent", async () => {
    settings = { parallel_courses: false, teacher_course_limit: 1, series_approval: false, can_change_parallel: true };
    useAuthStore.setState({ user: admin });
    renderPage();
    const card = await screen.findByTestId("course-settings");
    expect(within(card).getByTestId("setting-parallel")).not.toBeDisabled();
    expect(within(card).queryByTestId("parallel-read-only")).toBeNull();
    fireEvent.click(within(card).getByTestId("setting-parallel"));
    fireEvent.change(within(card).getByTestId("setting-limit"), { target: { value: "2" } });
    fireEvent.click(within(card).getByTestId("settings-save"));
    await waitFor(() =>
      expect(put).toHaveBeenCalledWith("admin/course-settings", { parallel_courses: true, teacher_course_limit: 2 }),
    );
  });

  it("platform staff: parallel is read-only and never sent; a limit out of 1..10 is refused before sending", async () => {
    // AF-049 (D25, M20): the limit shows under "several" only, so the stored setting is several here.
    settings = { parallel_courses: true, teacher_course_limit: 1, series_approval: false, can_change_parallel: false };
    useAuthStore.setState({ user: staff });
    renderPage();
    const card = await screen.findByTestId("course-settings");
    expect(within(card).getByTestId("setting-parallel")).toBeDisabled();
    expect(within(card).getByTestId("parallel-read-only")).toHaveTextContent("courses.settings.parallelReadOnly");
    fireEvent.change(within(card).getByTestId("setting-limit"), { target: { value: "11" } });
    fireEvent.click(within(card).getByTestId("settings-save"));
    expect(await within(card).findByRole("alert")).toHaveTextContent("courses.settings.limitInvalid");
    expect(put).not.toHaveBeenCalled();
    fireEvent.change(within(card).getByTestId("setting-limit"), { target: { value: "3" } });
    fireEvent.click(within(card).getByTestId("setting-approval"));
    fireEvent.click(within(card).getByTestId("settings-save"));
    await waitFor(() =>
      expect(put).toHaveBeenCalledWith("admin/course-settings", { teacher_course_limit: 3, series_approval: true }),
    );
  });

  it("turning approval off asks first, then says how many series it approved", async () => {
    settings = { parallel_courses: true, teacher_course_limit: 1, series_approval: true, can_change_parallel: false };
    useAuthStore.setState({ user: staff });
    const confirm = vi.spyOn(window, "confirm").mockReturnValueOnce(false).mockReturnValueOnce(true);
    renderPage();
    const card = await screen.findByTestId("course-settings");
    fireEvent.click(within(card).getByTestId("setting-approval"));
    fireEvent.click(within(card).getByTestId("settings-save"));
    expect(confirm).toHaveBeenCalledWith("courses.settings.approvalOffConfirm");
    expect(put).not.toHaveBeenCalled();
    fireEvent.click(within(card).getByTestId("settings-save"));
    await waitFor(() => expect(put).toHaveBeenCalledWith("admin/course-settings", { series_approval: false }));
    expect(await screen.findByTestId("settings-message")).toHaveTextContent("courses.settings.approvedNow 4");
  });

  it("turning approval off with nothing waiting still says 0 were approved", async () => {
    settings = { parallel_courses: true, teacher_course_limit: 1, series_approval: true, can_change_parallel: false };
    useAuthStore.setState({ user: staff });
    vi.spyOn(window, "confirm").mockReturnValue(true);
    put.mockResolvedValueOnce({ data: { ...settings, series_approval: false, approved_now: 0 } });
    renderPage();
    const card = await screen.findByTestId("course-settings");
    fireEvent.click(within(card).getByTestId("setting-approval"));
    fireEvent.click(within(card).getByTestId("settings-save"));
    expect(await screen.findByTestId("settings-message")).toHaveTextContent("courses.settings.approvedNow 0");
  });

  it("a save that does not turn approval off says only saved (the server answers approved_now: 0)", async () => {
    // AF-049 (D25, M20): the limit shows under "several" only.
    settings = { parallel_courses: true, teacher_course_limit: 1, series_approval: false, can_change_parallel: false };
    useAuthStore.setState({ user: staff });
    put.mockResolvedValueOnce({ data: { ...settings, teacher_course_limit: 2, approved_now: 0 } });
    renderPage();
    const card = await screen.findByTestId("course-settings");
    fireEvent.change(within(card).getByTestId("setting-limit"), { target: { value: "2" } });
    fireEvent.click(within(card).getByTestId("settings-save"));
    await waitFor(() => expect(put).toHaveBeenCalledWith("admin/course-settings", { teacher_course_limit: 2 }));
    expect(await screen.findByTestId("settings-message")).toHaveTextContent("courses.settings.saved");
    expect(screen.getByTestId("settings-message")).not.toHaveTextContent("approvedNow");
  });

  it("without operations_settings the card is read-only with no save button", async () => {
    // AF-049 (D25, M20): the limit shows under "several" only.
    settings = { parallel_courses: true, teacher_course_limit: 1, series_approval: false, can_change_parallel: false };
    useAuthStore.setState({ user: { id: "x", role: "supervisor", permissions: ["courses_manage"] } as unknown as User });
    renderPage();
    const card = await screen.findByTestId("course-settings");
    expect(card).toHaveTextContent("courses.settings.readOnly");
    expect(within(card).getByTestId("setting-limit")).toBeDisabled();
    expect(within(card).getByTestId("setting-approval")).toBeDisabled();
    expect(within(card).queryByTestId("settings-save")).toBeNull();
  });

  it("shows app_settings_required in words", async () => {
    settings = { parallel_courses: false, teacher_course_limit: 1, series_approval: false, can_change_parallel: true };
    useAuthStore.setState({ user: admin });
    put.mockRejectedValueOnce(refusal("app_settings_required"));
    renderPage();
    const card = await screen.findByTestId("course-settings");
    fireEvent.click(within(card).getByTestId("setting-parallel"));
    fireEvent.click(within(card).getByTestId("settings-save"));
    expect(await within(card).findByRole("alert")).toHaveTextContent("courses.errors.app_settings_required");
  });
});
