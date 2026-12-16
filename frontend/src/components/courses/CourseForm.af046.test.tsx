// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 phase W1 (build notes 1.8 W1): the course form picks the year from
// the list; «عام جديد» is its own step showing the existing years and asking
// to confirm (a name of an existing year by another spelling picks it; the
// server's `year_exists` picks its id); description and display order; a
// warning, never an error, when the dates or the notice hour differ from
// another مقرر of the year; an edit keeps its year.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { AcademicYear, Course } from "../../data/courses";

const years: AcademicYear[] = [
  { id: "y2", name: "1448", courses_count: 1, series_count: 2, enrolled_count: 10, created_at: "" },
  { id: "y1", name: "1447", courses_count: 0, series_count: 0, enrolled_count: 0, created_at: "" },
];

function course(over: Partial<Course> = {}): Course {
  return {
    id: "c1",
    name_ar: "سورة مريم",
    name_en: null,
    academic_year: "1448",
    academic_year_id: "y2",
    timezone: "Asia/Muscat",
    registration_opens_at: "2027-08-01T04:00:00Z",
    registration_closes_at: "2027-08-15T19:59:00Z",
    teaching_starts_on: "2027-09-01",
    teaching_ends_on: "2027-12-31",
    default_capacity: 15,
    default_duration_minutes: 60,
    late_after_minutes: 10,
    attendance_reminder_after_minutes: 60,
    attendance_notice_hour: 8,
    teacher_attendance_edit_days: 7,
    attendance_certificate_percent: 75,
    published_at: null,
    archived_at: null,
    state: "draft",
    last_day_to_add: "2027-07-31",
    breaks: [],
    ...over,
  };
}

let adminCourses: Course[];
const answer = async (url: string) => {
  if (url === "admin/academic-years") return { data: years };
  if (url === "admin/courses") return { data: adminCourses };
  return Promise.reject(new Error(`unexpected ${url}`));
};
const get = vi.fn(answer);
type Write = (url: string, body: Record<string, unknown>) => Promise<{ data: unknown }>;
const post = vi.fn<Write>(async (url, body) => {
  if (url === "admin/academic-years")
    return { data: { id: "y3", name: body.name, courses_count: 0, series_count: 0, enrolled_count: 0, created_at: "" } };
  return { data: { ...course(), ...body, id: "c2" } };
});
const put = vi.fn<Write>(async (_url, body) => ({ data: { ...course(), ...body } }));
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

import { CourseForm } from "./CourseForm";

function renderForm(c?: Course) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <CourseForm course={c} />
    </QueryClientProvider>,
  );
}

function fillDates() {
  fireEvent.change(screen.getByLabelText("courses.fields.nameAr"), { target: { value: "سورة الحج" } });
  fireEvent.change(screen.getByLabelText("courses.fields.registrationOpens"), { target: { value: "2027-08-01T08:00" } });
  fireEvent.change(screen.getByLabelText("courses.fields.registrationCloses"), { target: { value: "2027-08-15T23:59" } });
  fireEvent.change(screen.getByLabelText("courses.fields.teachingFrom"), { target: { value: "2027-09-01" } });
  fireEvent.change(screen.getByLabelText("courses.fields.teachingTo"), { target: { value: "2027-12-31" } });
}

describe("CourseForm year and AF-046 fields", () => {
  beforeEach(() => {
    get.mockClear();
    get.mockImplementation(answer);
    post.mockClear();
    put.mockClear();
    adminCourses = [course()];
  });

  it("picks the year from the list and sends its id with its name, the description and the order", async () => {
    renderForm();
    await screen.findByText("1448", { selector: "option" });
    const select = screen.getByLabelText("courses.fields.year");
    expect(within(select).getAllByRole("option").map((o) => o.textContent)).toEqual(["courses.years.choose", "1448", "1447"]);
    expect(select).toHaveValue("");
    fillDates();
    fireEvent.change(select, { target: { value: "y2" } });
    fireEvent.change(screen.getByLabelText("courses.fields.descriptionAr"), { target: { value: "سورة الحج كاملة" } });
    fireEvent.change(screen.getByLabelText("courses.fields.sortOrder"), { target: { value: "2" } });
    fireEvent.submit(screen.getByTestId("course-form"));
    await waitFor(() => expect(post).toHaveBeenCalledWith("admin/courses", expect.anything()));
    expect(post.mock.calls[0]![1]).toMatchObject({
      academic_year_id: "y2",
      academic_year: "1448",
      description_ar: "سورة الحج كاملة",
      description_en: null,
      sort_order: 2,
    });
  });

  it("«عام جديد» shows the existing years, asks to confirm, creates it and selects it", async () => {
    renderForm();
    await screen.findByText("1448", { selector: "option" });
    fireEvent.click(screen.getByTestId("new-year-open"));
    const step = screen.getByTestId("new-year-step");
    expect(within(step).getByTestId("new-year-existing")).toHaveTextContent("courses.years.existing 1448، 1447");
    fireEvent.change(within(step).getByTestId("new-year-name"), { target: { value: "1449" } });
    fireEvent.click(within(step).getByTestId("new-year-next"));
    expect(within(step).getByTestId("new-year-confirm")).toHaveTextContent("courses.years.newConfirm 1449");
    expect(post).not.toHaveBeenCalled();
    fireEvent.click(within(step).getByTestId("new-year-create"));
    await waitFor(() => expect(post).toHaveBeenCalledWith("admin/academic-years", { name: "1449" }));
    expect(await screen.findByTestId("year-note")).toHaveTextContent("courses.years.created 1449");
    expect(screen.queryByTestId("new-year-step")).toBeNull();
    expect(screen.getByLabelText("courses.fields.year")).toHaveValue("y3");
  });

  it("Enter in the new year's name goes to the confirm step and never sends the مقرر", async () => {
    renderForm();
    await screen.findByText("1448", { selector: "option" });
    fillDates();
    fireEvent.change(screen.getByLabelText("courses.fields.year"), { target: { value: "y2" } });
    fireEvent.click(screen.getByTestId("new-year-open"));
    const input = screen.getByTestId("new-year-name");
    fireEvent.change(input, { target: { value: "1449" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(screen.getByTestId("new-year-confirm")).toHaveTextContent("courses.years.newConfirm 1449");
    expect(post).not.toHaveBeenCalled();
  });

  it("a name of an existing year by another spelling picks that year without asking the server", async () => {
    renderForm();
    await screen.findByText("1448", { selector: "option" });
    fireEvent.click(screen.getByTestId("new-year-open"));
    fireEvent.change(screen.getByTestId("new-year-name"), { target: { value: "١٤٤٨ هـ" } });
    fireEvent.click(screen.getByTestId("new-year-next"));
    expect(await screen.findByTestId("year-note")).toHaveTextContent("courses.years.exists 1448");
    expect(screen.getByLabelText("courses.fields.year")).toHaveValue("y2");
    expect(post).not.toHaveBeenCalled();
  });

  it("year_exists from the server selects the year it names", async () => {
    post.mockRejectedValueOnce({
      isAxiosError: true,
      response: { status: 409, data: { error: "year_exists", code: "year_exists", id: "y1" } },
    });
    renderForm();
    await screen.findByText("1448", { selector: "option" });
    fireEvent.click(screen.getByTestId("new-year-open"));
    fireEvent.change(screen.getByTestId("new-year-name"), { target: { value: "AY-1447" } });
    fireEvent.click(screen.getByTestId("new-year-next"));
    fireEvent.click(screen.getByTestId("new-year-create"));
    expect(await screen.findByTestId("year-note")).toHaveTextContent("courses.years.exists 1447");
    expect(screen.getByLabelText("courses.fields.year")).toHaveValue("y1");
  });

  it("warns (not an error) when the dates differ from another مقرر of the year, and still sends", async () => {
    renderForm();
    await screen.findByText("1448", { selector: "option" });
    fillDates();
    fireEvent.change(screen.getByLabelText("courses.fields.year"), { target: { value: "y2" } });
    await waitFor(() => expect(get).toHaveBeenCalledWith("admin/courses"));
    expect(screen.queryByTestId("year-differs")).toBeNull();
    fireEvent.change(screen.getByLabelText("courses.fields.teachingTo"), { target: { value: "2028-01-15" } });
    expect(await screen.findByTestId("year-differs")).toHaveTextContent("courses.years.differs سورة مريم");
    expect(screen.queryByRole("alert")).toBeNull();
    fireEvent.submit(screen.getByTestId("course-form"));
    await waitFor(() => expect(post).toHaveBeenCalledWith("admin/courses", expect.anything()));
  });

  it("warns on an edit when the notice hour differs from another مقرر of the year", async () => {
    adminCourses = [course(), course({ id: "c2", name_ar: "سورة النور", attendance_notice_hour: 20 })];
    renderForm(course());
    expect(await screen.findByTestId("year-differs")).toHaveTextContent("courses.years.differs سورة النور");
  });

  it("an edit keeps its year by id", async () => {
    renderForm(course({ description_en: "Maryam", sort_order: 3 }));
    await screen.findByText("1448", { selector: "option" });
    expect(screen.getByLabelText("courses.fields.year")).toHaveValue("y2");
    expect(screen.getByLabelText("courses.fields.descriptionEn")).toHaveValue("Maryam");
    fireEvent.submit(screen.getByTestId("course-form"));
    await waitFor(() => expect(put).toHaveBeenCalledTimes(1));
    expect(put.mock.calls[0]![1]).toMatchObject({ academic_year_id: "y2", academic_year: "1448", sort_order: 3 });
  });

  it("an edit without the years list (older server) keeps its year's name", async () => {
    get.mockImplementation(async () => Promise.reject(new Error("no years")));
    renderForm(course({ academic_year_id: undefined }));
    expect(await screen.findByText("courses.years.loadError")).toBeInTheDocument();
    fireEvent.submit(screen.getByTestId("course-form"));
    await waitFor(() => expect(put).toHaveBeenCalledTimes(1));
    expect(put.mock.calls[0]![1]).toMatchObject({ academic_year: "1448" });
    expect(put.mock.calls[0]![1]).not.toHaveProperty("academic_year_id");
  });
});
