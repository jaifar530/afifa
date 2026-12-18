// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 phase W1: the مقرر page. Its title is «مقرر سورة الملك · ١٤٤٨» (D5,
// M29); it shows the سورة and the five attendance values; a مقرر with no سورة
// says «لم تُحدَّد سورة المقرر» with «اختاري السورة» (A2); the edit form takes
// the one-مقرر layout from the setting and the مقررات in hand (D18); under
// "one" «نسخ إلى سنة جديدة» opens the wizard filled from this مقرر. WZ2:
// «ما التالي» heads the page until teaching starts.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";

const base = {
  id: "c1",
  name_ar: "سورة الملك",
  name_en: "Surah Al-Mulk" as string | null,
  surah: 67 as number | null,
  ayahs_total: 30 as number | null,
  academic_year: "1448",
  academic_year_id: "y1",
  timezone: "Asia/Muscat",
  registration_opens_at: "2027-01-20T04:00:00Z",
  registration_closes_at: "2027-01-30T19:59:00Z",
  teaching_starts_on: "2027-02-01",
  teaching_ends_on: "2027-04-30",
  default_capacity: 15,
  default_duration_minutes: 60,
  late_after_minutes: 10,
  attendance_reminder_after_minutes: 60,
  attendance_notice_hour: 8,
  teacher_attendance_edit_days: 7,
  attendance_certificate_percent: 75,
  published_at: "2027-01-01T00:00:00Z" as string | null,
  archived_at: null,
  state: "preparing",
  last_day_to_add: "2027-01-19",
  breaks: [],
  totals: { teachers_total: 0, teachers_confirmed: 0, series_confirmed: 0, series_draft: 0, seats_total: 0, enrolled_total: 0 },
};
let course = { ...base };
let parallel: boolean | "error" = false;
const teacher = (id: string, invites: number, series: number) => ({
  teacher_id: id,
  name: id,
  email: `${id}@example.com`,
  role: "teacher",
  institution_code: null,
  institution_name: null,
  supervisor_id: null,
  supervisor_name: null,
  invited_first_at: null,
  invited_last_at: null,
  invite_count: invites,
  confirmed_series: series,
  draft_series: 0,
});
let teachers: ReturnType<typeof teacher>[] = [];

const get = vi.fn(async (url: string) => {
  if (url === "admin/courses/c1") return { data: course };
  if (url === "admin/courses") return { data: [course] };
  if (url === "admin/course-settings") {
    if (parallel === "error") return Promise.reject(new Error("no settings"));
    return { data: { parallel_courses: parallel, teacher_course_limit: 1, series_approval: false, can_change_parallel: false } };
  }
  if (url === "admin/courses/c1/teachers") return { data: teachers };
  if (url === "courses/c1/series") return { data: [] };
  if (url === "admin/academic-years") return { data: [{ id: "y1", name: "1448", courses_count: 1, series_count: 0, enrolled_count: 0, created_at: "" }] };
  return Promise.reject(new Error(`unexpected ${url}`));
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url), post: vi.fn(), put: vi.fn(), delete: vi.fn() },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { CourseDetailPage } from "./CourseDetailPage";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/admin/courses/c1"]}>
        <Routes>
          <Route path="/admin/courses/:id" element={<CourseDetailPage />} />
          <Route path="/admin/courses/setup" element={<p>wizard</p>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("the مقرر page (AF-049 W1)", () => {
  beforeEach(() => {
    course = { ...base };
    parallel = false;
    teachers = [];
    useAuthStore.setState({ user: { id: "a1", name: "Admin", role: "admin", permissions: ["courses_manage"] } as User });
  });

  it("titles the مقرر «مقرر سورة الملك · 1448» and shows its سورة and values", async () => {
    renderPage();
    expect(await screen.findByRole("heading", { name: "courses.courseTitleWithYear سورة الملك | 1448" })).toBeInTheDocument();
    expect(screen.getByTestId("course-surah")).toHaveTextContent("courses.fields.surahLine الملك | ٣٠");
    expect(screen.getByTestId("course-values")).toHaveTextContent("courses.fields.valuesValue 10 | 60 | 8 | 7 | 75");
    expect(screen.queryByTestId("no-surah")).toBeNull();
  });

  it("a مقرر with no سورة: «لم تُحدَّد سورة المقرر», and «اختاري السورة» opens the form", async () => {
    course = { ...base, name_ar: "مقرر الربيع", name_en: null, surah: null, ayahs_total: null };
    renderPage();
    expect(await screen.findByRole("heading", { name: "مقرر الربيع · 1448" })).toBeInTheDocument();
    const note = screen.getByTestId("no-surah");
    expect(note).toHaveTextContent("courses.admin.noSurah");
    fireEvent.click(within(note).getByRole("button", { name: "courses.admin.chooseSurah" }));
    expect(await screen.findByTestId("course-form")).toBeInTheDocument();
    expect(screen.getByRole("group", { name: "courses.fields.surah" })).toBeInTheDocument();
    expect(screen.queryByTestId("no-surah")).toBeNull();
  });

  it("under one: the edit form has no custom name and no order", async () => {
    renderPage();
    await screen.findByRole("heading", { name: /courseTitleWithYear/ });
    fireEvent.click(screen.getByRole("button", { name: "common.edit" }));
    expect(await screen.findByTestId("course-form")).toBeInTheDocument();
    expect(screen.queryByTestId("custom-name")).toBeNull();
    expect(screen.queryByLabelText("courses.fields.sortOrder")).toBeNull();
  });

  it("under several (or an unknown setting): the custom name and the order", async () => {
    for (const p of [true, "error"] as const) {
      parallel = p;
      renderPage();
      await screen.findByRole("heading", { name: /courseTitleWithYear/ });
      fireEvent.click(screen.getByRole("button", { name: "common.edit" }));
      expect(await screen.findByTestId("custom-name"), String(p)).toBeInTheDocument();
      expect(screen.getByLabelText("courses.fields.sortOrder")).toBeInTheDocument();
      cleanup();
    }
  });

  // AF-052 (fix 1): under one the button reads «إعداد العام القادم».
  it("under one, «إعداد العام القادم» opens the wizard from this مقرر; under several the form as before", async () => {
    renderPage();
    const link = await screen.findByTestId("clone-to-wizard");
    expect(link).toHaveAttribute("href", "/admin/courses/setup?from=c1");
    expect(link).toHaveTextContent("courses.years.setupNext");
    cleanup();
    parallel = true;
    renderPage();
    fireEvent.click(await screen.findByRole("button", { name: "courses.clone.action" }));
    expect(screen.getByTestId("clone-form")).toBeInTheDocument();
    expect(screen.queryByTestId("clone-to-wizard")).toBeNull();
  });

  it("WZ2: «ما التالي» while the أميرات add their series: published, the launch e-mail, the series, registration", async () => {
    teachers = [teacher("t1", 1, 2), teacher("t2", 0, 0), teacher("t3", 2, 0)];
    renderPage();
    const next = await screen.findByTestId("course-next");
    expect(within(next).getByTestId("next-published")).toHaveTextContent("courses.setup.next.published");
    expect(await within(next).findByTestId("next-invite")).toHaveTextContent("courses.setup.next.invited 2 | 3");
    expect(within(next).getByRole("link", { name: "courses.setup.next.toInvite" })).toHaveAttribute("href", "#course-teachers");
    expect(within(next).getByTestId("next-series")).toHaveTextContent("courses.setup.next.series 1 | 3");
    expect(within(next).getByTestId("next-registration")).toHaveTextContent("courses.setup.done.registration");
    expect(within(next).getByRole("link", { name: "courses.setup.done.follow" })).toHaveAttribute("href", "/supervision/series");
    expect(document.getElementById("course-teachers")).not.toBeNull();
  });

  it("WZ2: a draft says it is not published (no e-mail line); none sent says so; gone once teaching starts", async () => {
    course = { ...base, published_at: null, state: "draft" };
    renderPage();
    const next = await screen.findByTestId("course-next");
    expect(within(next).getByTestId("next-published")).toHaveTextContent("courses.setup.next.draft");
    expect(within(next).queryByTestId("next-invite")).toBeNull();
    cleanup();
    course = { ...base };
    teachers = [teacher("t1", 0, 0)];
    renderPage();
    expect(await screen.findByTestId("next-invite")).toHaveTextContent("courses.setup.next.notInvited");
    cleanup();
    course = { ...base, state: "running" };
    renderPage();
    await screen.findByRole("heading", { name: /courseTitleWithYear/ });
    expect(screen.queryByTestId("course-next")).toBeNull();
  });
});
