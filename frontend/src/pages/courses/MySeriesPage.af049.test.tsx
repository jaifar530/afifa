// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 phase W2 (SM3: M12, M14; T6): «أضيفي حلقاتكِ» under one مقرر a year:
// the one-مقرر card reads «مقرر سورة الملك · عدد آياتها ٣٠» with the
// description, and the note that her مشرفة approves each new series shows here
// too (an أميرة only). Under several the card is as before.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";
import type { OpenCourse, OpenCourses } from "../../data/courses";

const openCourse: OpenCourse = {
  id: "mulk",
  name_ar: "سورة الملك",
  name_en: "Surah Al-Mulk",
  description_ar: "سطر للطالبات عن المقرر",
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
  series_count: 0,
  seats_free: 0,
  my_series_count: 0,
  surah: 67,
  ayahs_total: 30,
};

const currentCourse = {
  id: "mulk",
  name_ar: "سورة الملك",
  name_en: "Surah Al-Mulk",
  description_ar: "سطر للطالبات عن المقرر",
  description_en: null,
  academic_year: "1448",
  academic_year_id: "y1",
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
  surah: 67,
  ayahs_total: 30,
};

let openList: OpenCourses;
const get = vi.fn<(url: string) => Promise<unknown>>(async (url) => {
  if (url === "courses/open") return { data: openList };
  if (url === "courses/current") return { data: { course: currentCourse, teacher_add_closed: false } };
  if (/^courses\/[^/]+\/series$/.test(url)) return { data: [] };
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

import { MySeriesPage } from "./MySeriesPage";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/my-series"]}>
        <MySeriesPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const list = (parallel: boolean, approval: boolean): OpenCourses => ({
  courses: [openCourse],
  parallel_courses: parallel,
  teacher_course_limit: 1,
  series_approval: approval,
  now: "2027-01-05T00:00:00Z",
});

function as(role: User["role"]) {
  useAuthStore.setState({ user: { id: "t1", name: "Amal", role, permissions: ["series_manage"] } as User });
}

describe("«أضيفي حلقاتكِ» under one مقرر a year (AF-049 W2)", () => {
  beforeEach(() => {
    get.mockClear();
    as("teacher");
  });

  it("the card reads «مقرر سورة الملك · عدد آياتها ٣٠» with the description; the approval note shows", async () => {
    openList = list(false, true);
    renderPage();
    const card = await screen.findByTestId("current-course");
    expect(within(card).getByTestId("one-course-title")).toHaveTextContent(
      "courses.courseTitle سورة الملك · courses.oneCourse.ayahs ٣٠",
    );
    expect(within(card).getByTestId("one-course-description")).toHaveTextContent("سطر للطالبات عن المقرر");
    expect(screen.getByTestId("approval-on")).toHaveTextContent("courses.mySeries.approvalOn");
  });

  it("no approval note while approval is off, nor for a مشرفة who teaches", async () => {
    openList = list(false, false);
    renderPage();
    await screen.findByTestId("current-course");
    expect(screen.queryByTestId("approval-on")).toBeNull();
  });

  it("a مشرفة who teaches is not shown the note (the approval binds the أميرة)", async () => {
    as("supervisor");
    openList = list(false, true);
    renderPage();
    await screen.findByTestId("current-course");
    expect(screen.queryByTestId("approval-on")).toBeNull();
  });

  it("under several (one open مقرر) the card is as before", async () => {
    openList = list(true, true);
    renderPage();
    const card = await screen.findByTestId("current-course");
    expect(within(card).queryByTestId("one-course-title")).toBeNull();
    expect(within(card).getByRole("heading", { level: 2 })).toHaveTextContent(/^سورة الملك$/);
    expect(card).not.toHaveTextContent("سطر للطالبات عن المقرر");
    expect(screen.queryByTestId("approval-on")).toBeNull();
  });
});
