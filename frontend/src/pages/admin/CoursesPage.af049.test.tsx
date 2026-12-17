// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 phase W2 (SM2: M19, M22, M29; D18, D25): «المقررات» under one مقرر a
// year: no «نسخ داخل العام», no merge, no copy of the year, no مقرر count in
// the year's header; «إعداد العام القادم» (the wizard with this year's مقرر as
// last year's), «أرشفة مقرر العام» once it has finished, «إعادة التسمية»; rows
// titled «مقرر سورة الملك · 1448». Under several, or while a year holds two
// (D18), or without the setting, the AF-046 page as it was.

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
    state: "running",
    last_day_to_add: "2027-01-09",
    breaks: [],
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
let years: AcademicYear[];
let settings: CourseSettings | null;

const get = vi.fn(async (url: string) => {
  if (url === "admin/courses") return { data: courses };
  if (url === "admin/academic-years") return { data: years };
  if (url === "admin/course-settings" && settings) return { data: settings };
  return Promise.reject(new Error(`unexpected ${url}`));
});
type Write = (url: string, body: Record<string, unknown>) => Promise<{ data: unknown }>;
const post = vi.fn<Write>(async (url) => {
  if (url.endsWith("/archive")) return { data: { archived: 1, skipped: 0 } };
  return { data: {} };
});
const put = vi.fn<Write>(async (_url, body) => ({ data: { id: "y2", name: body.name } }));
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

import { CoursesPage } from "./CoursesPage";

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
const setting = (parallel: boolean): CourseSettings => ({
  parallel_courses: parallel,
  teacher_course_limit: 1,
  series_approval: false,
  can_change_parallel: true,
});

async function groups() {
  return screen.findAllByTestId("year-group");
}

describe("«المقررات» under one مقرر a year (AF-049 W2)", () => {
  beforeEach(() => {
    get.mockClear();
    post.mockClear();
    put.mockClear();
    courses = [
      course("c1", "سورة الملك", "y2", "1448", { surah: 67, ayahs_total: 30 }),
      course("c0", "سورة مريم", "y1", "1447", { surah: 19, ayahs_total: 98, state: "finished" }),
    ];
    years = [year("y2", "1448", 1), year("y1", "1447", 1)];
    settings = setting(false);
    useAuthStore.setState({ user: admin });
  });
  afterEach(() => vi.restoreAllMocks());

  it("has no «نسخ داخل العام», no merge, no copy of the year and no مقرر count", async () => {
    renderPage();
    const [y2, y1] = await groups();
    for (const g of [y2!, y1!]) {
      expect(within(g).queryByTestId("year-copy")).toBeNull();
      expect(within(g).queryByTestId("year-merge")).toBeNull();
      expect(within(g).queryByTestId("year-archive")).toBeNull();
      expect(within(g).queryByTestId("clone-in-year")).toBeNull();
      expect(within(g).getByTestId("year-rename")).toBeInTheDocument();
    }
    expect(within(y2!).getByTestId("year-totals")).toHaveTextContent("courses.years.totalsOne 3 | 20");
    expect(within(y2!).getByTestId("year-totals")).not.toHaveTextContent("courses.years.totals ");
  });

  it("titles each row «مقرر سورة الملك · 1448»", async () => {
    renderPage();
    const [y2, y1] = await groups();
    expect(within(y2!).getByTestId("course-row")).toHaveTextContent("courses.courseTitleWithYear سورة الملك | 1448");
    expect(within(y1!).getByTestId("course-row")).toHaveTextContent("courses.courseTitleWithYear سورة مريم | 1447");
  });

  it("«إعداد العام القادم» on the newest year with a published مقرر opens the wizard with that مقرر as last year's", async () => {
    renderPage();
    const [y2, y1] = await groups();
    expect(within(y2!).getByTestId("year-setup-next")).toHaveAttribute("href", "/admin/courses/setup?from=c1");
    expect(within(y2!).getByTestId("year-setup-next")).toHaveTextContent("courses.years.setupNext");
    expect(within(y1!).queryByTestId("year-setup-next")).toBeNull();
  });

  it("«إعداد العام القادم» waits while the year's مقرر is a draft, and skips a newer empty year", async () => {
    courses = [course("c1", "سورة الملك", "y2", "1448", { surah: 67, state: "draft", published_at: null })];
    years = [year("y3", "1449", 0), year("y2", "1448", 1)];
    renderPage();
    const [y3, y2] = await groups();
    expect(within(y3!).queryByTestId("year-setup-next")).toBeNull();
    expect(within(y2!).queryByTestId("year-setup-next")).toBeNull();
  });

  it("from an archived مقرر too, once nothing newer exists", async () => {
    courses = [course("c0", "سورة مريم", "y1", "1447", { surah: 19, state: "archived", archived_at: "2027-06-01T00:00:00Z" })];
    years = [year("y1", "1447", 1)];
    renderPage();
    const [y1] = await groups();
    expect(within(y1!).getByTestId("year-setup-next")).toHaveAttribute("href", "/admin/courses/setup?from=c0");
    expect(within(y1!).queryByTestId("year-archive-one")).toBeNull();
  });

  it("«أرشفة مقرر العام» only once the year's مقرر has finished; asks naming it, then says it is done", async () => {
    const confirm = vi.spyOn(window, "confirm").mockReturnValueOnce(false).mockReturnValueOnce(true);
    renderPage();
    const [y2, y1] = await groups();
    expect(within(y2!).queryByTestId("year-archive-one")).toBeNull();
    const archive = within(y1!).getByTestId("year-archive-one");
    expect(archive).toHaveTextContent("courses.years.archiveOne");
    fireEvent.click(archive);
    expect(confirm).toHaveBeenLastCalledWith("courses.years.archiveOneConfirm courses.courseTitle سورة مريم | 1447");
    expect(post).not.toHaveBeenCalled();
    fireEvent.click(archive);
    await waitFor(() => expect(post).toHaveBeenCalledWith("admin/academic-years/y1/archive", {}));
    expect(await within(y1!).findByRole("status")).toHaveTextContent("courses.years.archiveOneDone");
  });

  it("renames a year and says so without «كل مقرراته»", async () => {
    renderPage();
    const [y2] = await groups();
    fireEvent.click(within(y2!).getByTestId("year-rename"));
    const form = within(y2!).getByTestId("year-rename-form");
    fireEvent.change(within(form).getByLabelText("courses.years.renameLabel"), { target: { value: "١٤٤٨هـ" } });
    fireEvent.submit(form);
    await waitFor(() => expect(put).toHaveBeenLastCalledWith("admin/academic-years/y2", { name: "١٤٤٨هـ" }));
    expect(await within(y2!).findByRole("status")).toHaveTextContent("courses.years.renameDoneOne");
  });

  it("a مقرر with no سورة says so on its row (not once finished or archived: read-only)", async () => {
    courses = [
      course("c1", "مقرر قديم", "y2", "1448", { surah: null }),
      course("c0", "مقرر أقدم", "y1", "1447", { surah: null, state: "archived", archived_at: "2027-06-01T00:00:00Z" }),
      course("c9", "مقرر أقدم منه", "y0", "1446", { surah: null, state: "finished" }),
    ];
    years = [year("y2", "1448", 1), year("y1", "1447", 1), year("y0", "1446", 1)];
    renderPage();
    const [y2, y1, y0] = await groups();
    expect(within(y2!).getByTestId("course-no-surah")).toHaveTextContent("courses.admin.noSurah");
    expect(within(y1!).queryByTestId("course-no-surah")).toBeNull();
    expect(within(y0!).queryByTestId("course-no-surah")).toBeNull();
  });
});

describe("«المقررات» keeps the AF-046 tools when they mean something", () => {
  beforeEach(() => {
    courses = [
      course("c1", "سورة مريم", "y2", "1448", { surah: 19 }),
      course("c2", "سورة الحج", "y2", "1448", { surah: 22 }),
      course("c0", "سورة النور", "y1", "1447", { state: "finished" }),
    ];
    years = [year("y2", "1448", 2), year("y1", "1447", 1)];
    useAuthStore.setState({ user: admin });
  });

  function expectAf046(g: HTMLElement) {
    expect(within(g).getByTestId("year-copy")).toBeInTheDocument();
    expect(within(g).getByTestId("year-archive")).toBeInTheDocument();
    expect(within(g).getByTestId("year-rename")).toBeInTheDocument();
    expect(within(g).getByTestId("year-merge")).toBeInTheDocument();
    expect(within(g).getByTestId("year-totals")).toHaveTextContent("courses.years.totals ");
    expect(within(g).queryByTestId("year-setup-next")).toBeNull();
    expect(within(g).queryByTestId("year-archive-one")).toBeNull();
  }

  it("under several: every AF-046 tool", async () => {
    settings = setting(true);
    renderPage();
    const [y2, y1] = await groups();
    expectAf046(y2!);
    expectAf046(y1!);
    expect(within(y2!).getAllByTestId("clone-in-year")).toHaveLength(2);
  });

  it("setting one but a year holds two non-archived مقررات (D18): the AF-046 page", async () => {
    settings = setting(false);
    renderPage();
    const [y2] = await groups();
    expectAf046(y2!);
    expect(within(y2!).getAllByTestId("clone-in-year")).toHaveLength(2);
  });

  it("the setting unknown (older server or refused): the AF-046 page", async () => {
    settings = null;
    courses = [course("c1", "سورة الملك", "y2", "1448", { surah: 67 })];
    years = [year("y2", "1448", 1)];
    renderPage();
    const [y2] = await groups();
    expectAf046(y2!);
  });
});
