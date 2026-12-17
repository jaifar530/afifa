// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 phase W1 (A1, A2, SM4, D4, D7, D25): editing a مقرر, the name boxes
// give way to the سورة. Under "one" the form sends the سورة with a blank
// name (the server derives both names, contract 9.4) and shows no custom name,
// no «ترتيب العرض» and no comparison with the year's other مقررات. Under
// "several" an optional custom name. A change of an existing سورة asks first.
// The five attendance values have their boxes.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { AcademicYear, Course } from "../../data/courses";

const years: AcademicYear[] = [{ id: "y2", name: "1448", courses_count: 1, series_count: 2, enrolled_count: 10, created_at: "" }];

function course(over: Partial<Course> = {}): Course {
  return {
    id: "c1",
    name_ar: "سورة الملك",
    name_en: "Surah Al-Mulk",
    surah: 67,
    ayahs_total: 30,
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
    sort_order: 3,
    published_at: null,
    archived_at: null,
    state: "draft",
    last_day_to_add: "2027-07-31",
    breaks: [],
    ...over,
  };
}

let adminCourses: Course[];
const get = vi.fn(async (url: string) => {
  if (url === "admin/academic-years") return { data: years };
  if (url === "admin/courses") return { data: adminCourses };
  return Promise.reject(new Error(`unexpected ${url}`));
});
type Write = (url: string, body: Record<string, unknown>) => Promise<{ data: unknown }>;
const put = vi.fn<Write>(async (_url, body) => ({ data: { ...course(), ...body } }));
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    post: vi.fn(),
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

function renderForm(c: Course, oneCourse: boolean) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <CourseForm course={c} oneCourse={oneCourse} />
    </QueryClientProvider>,
  );
}

/** Opens the سورة picker of the form and picks `n` through its search. */
function pickSurah(n: number, query: string) {
  const group = screen.getByRole("group", { name: "courses.fields.surah" });
  fireEvent.click(within(group).getByRole("button", { expanded: false }));
  fireEvent.change(within(group).getByRole("searchbox"), { target: { value: query } });
  fireEvent.click(within(group).getByRole("option", { name: new RegExp(`^${n}\\.`) }));
}

async function save() {
  await screen.findByText("1448", { selector: "option" });
  fireEvent.submit(screen.getByTestId("course-form"));
}

describe("CourseForm edit under one مقرر a year (A1)", () => {
  beforeEach(() => {
    put.mockClear();
    adminCourses = [course()];
    vi.restoreAllMocks();
  });

  it("no name boxes, no order, the سورة with its line and «سيظهر باسم»", async () => {
    renderForm(course(), true);
    expect(screen.queryByLabelText("courses.fields.nameAr")).toBeNull();
    expect(screen.queryByLabelText("courses.fields.nameEn")).toBeNull();
    expect(screen.queryByLabelText("courses.fields.sortOrder")).toBeNull();
    expect(screen.queryByTestId("custom-name")).toBeNull();
    const group = screen.getByRole("group", { name: "courses.fields.surah" });
    expect(within(group).getByRole("button", { expanded: false })).toHaveTextContent(/^67\./);
    expect(within(group).getByTestId("surah-line")).toHaveTextContent("courses.fields.surahLine الملك | ٣٠");
    expect(within(group).getByTestId("surah-will-show")).toHaveTextContent("courses.fields.willShow courses.courseTitle سورة الملك");
  });

  it("keeping the سورة sends it with a blank name (names out, سورة in) and no order", async () => {
    renderForm(course(), true);
    await save();
    await waitFor(() => expect(put).toHaveBeenCalledTimes(1));
    const body = put.mock.calls[0]![1];
    expect(body).toMatchObject({ surah: 67, name_ar: "", academic_year_id: "y2" });
    expect(body).not.toHaveProperty("name_en");
    expect(body).not.toHaveProperty("sort_order");
  });

  it("a new سورة asks first (A2), then sends it; declining sends nothing", async () => {
    const confirm = vi.spyOn(window, "confirm").mockReturnValueOnce(false).mockReturnValueOnce(true);
    renderForm(course(), true);
    pickSurah(19, "مريم");
    expect(screen.getByTestId("surah-line")).toHaveTextContent("courses.fields.surahLine مريم | ٩٨");
    await save();
    expect(confirm).toHaveBeenCalledWith("courses.admin.surahChangeConfirm الملك | مريم");
    expect(put).not.toHaveBeenCalled();
    fireEvent.submit(screen.getByTestId("course-form"));
    await waitFor(() => expect(put).toHaveBeenCalledTimes(1));
    expect(put.mock.calls[0]![1]).toMatchObject({ surah: 19, name_ar: "" });
  });

  it("a مقرر with no سورة says so; untouched it keeps its name; a سورة picked needs no confirmation", async () => {
    const confirm = vi.spyOn(window, "confirm");
    renderForm(course({ name_ar: "مقرر الربيع", name_en: null, surah: null, ayahs_total: null }), true);
    expect(screen.getByTestId("form-no-surah")).toHaveTextContent("courses.admin.noSurah");
    await save();
    await waitFor(() => expect(put).toHaveBeenCalledTimes(1));
    expect(put.mock.calls[0]![1]).not.toHaveProperty("name_ar");
    expect(put.mock.calls[0]![1]).not.toHaveProperty("surah");
    pickSurah(67, "الملك");
    fireEvent.submit(screen.getByTestId("course-form"));
    await waitFor(() => expect(put).toHaveBeenCalledTimes(2));
    expect(put.mock.calls[1]![1]).toMatchObject({ surah: 67, name_ar: "" });
    expect(confirm).not.toHaveBeenCalled();
  });

  it("no comparison with another مقرر of the year (D25)", async () => {
    adminCourses = [course(), course({ id: "c2", name_ar: "سورة النور", surah: 24, attendance_notice_hour: 20 })];
    renderForm(course(), true);
    await save();
    await waitFor(() => expect(put).toHaveBeenCalled());
    expect(screen.queryByTestId("year-differs")).toBeNull();
  });
});

describe("CourseForm edit under several مقررات (A1, D7)", () => {
  beforeEach(() => {
    put.mockClear();
    adminCourses = [course()];
    vi.restoreAllMocks();
  });

  it("the derived name leaves the custom name empty; it sends the سورة with a blank name and the order", async () => {
    renderForm(course(), false);
    expect(screen.getByTestId("custom-name")).toHaveValue("");
    expect(screen.getByLabelText("courses.fields.sortOrder")).toHaveValue(3);
    await save();
    await waitFor(() => expect(put).toHaveBeenCalledTimes(1));
    expect(put.mock.calls[0]![1]).toMatchObject({ surah: 67, name_ar: "", sort_order: 3 });
  });

  it("a custom name is kept and sent with the سورة; «سيظهر باسم» gives way to it", async () => {
    renderForm(course({ name_ar: "مقرر الملك المتقدم" }), false);
    expect(screen.getByTestId("custom-name")).toHaveValue("مقرر الملك المتقدم");
    expect(screen.queryByTestId("surah-will-show")).toBeNull();
    fireEvent.change(screen.getByTestId("custom-name"), { target: { value: "الملك للمتقدمات" } });
    await save();
    await waitFor(() => expect(put).toHaveBeenCalledTimes(1));
    expect(put.mock.calls[0]![1]).toMatchObject({ name_ar: "الملك للمتقدمات", name_en: null, surah: 67 });
  });

  it("an untouched custom name keeps the stored English name", async () => {
    renderForm(course({ name_ar: "مقرر الملك المتقدم", name_en: "Advanced Mulk" }), false);
    await save();
    await waitFor(() => expect(put).toHaveBeenCalledTimes(1));
    expect(put.mock.calls[0]![1]).toMatchObject({ name_ar: "مقرر الملك المتقدم", surah: 67 });
    expect(put.mock.calls[0]![1]).not.toHaveProperty("name_en");
  });

  it("a name-only مقرر emptied of its name and with no سورة is refused before sending", async () => {
    renderForm(course({ name_ar: "مقرر الربيع", surah: null }), false);
    expect(screen.getByTestId("custom-name")).toHaveValue("مقرر الربيع");
    fireEvent.change(screen.getByTestId("custom-name"), { target: { value: " " } });
    await save();
    expect(await screen.findByRole("alert")).toHaveTextContent("courses.errors.surah_required");
    expect(put).not.toHaveBeenCalled();
  });

  it("the year comparison stays under several (AF-046)", async () => {
    adminCourses = [course(), course({ id: "c2", name_ar: "سورة النور", surah: 24, attendance_notice_hour: 20 })];
    renderForm(course(), false);
    expect(await screen.findByTestId("year-differs")).toHaveTextContent("courses.years.differs سورة النور");
  });
});

describe("CourseForm: the five attendance values (SM4)", () => {
  beforeEach(() => {
    put.mockClear();
    adminCourses = [course()];
  });

  it("shows the stored values with their labels and sends a change", async () => {
    renderForm(course({ late_after_minutes: 15, attendance_certificate_percent: 80 }), true);
    const box = screen.getByTestId("attendance-values");
    expect(within(box).getByLabelText("courses.fields.lateAfter")).toHaveValue(15);
    expect(within(box).getByLabelText("courses.fields.reminderAfter")).toHaveValue(60);
    expect(within(box).getByLabelText("courses.fields.noticeHour")).toHaveValue(8);
    expect(within(box).getByLabelText("courses.fields.editDays")).toHaveValue(7);
    expect(within(box).getByLabelText("courses.fields.certificatePercent")).toHaveValue(80);
    fireEvent.change(within(box).getByLabelText("courses.fields.noticeHour"), { target: { value: "20" } });
    await save();
    await waitFor(() => expect(put).toHaveBeenCalledTimes(1));
    expect(put.mock.calls[0]![1]).toMatchObject({
      late_after_minutes: 15,
      attendance_reminder_after_minutes: 60,
      attendance_notice_hour: 20,
      teacher_attendance_edit_days: 7,
      attendance_certificate_percent: 80,
    });
  });

  it("refuses a value out of the server's range before sending, naming it", async () => {
    renderForm(course(), true);
    fireEvent.change(screen.getByLabelText("courses.fields.noticeHour"), { target: { value: "24" } });
    await save();
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "courses.setup.values.invalid courses.fields.noticeHour | 0 | 23",
    );
    expect(put).not.toHaveBeenCalled();
  });
});
