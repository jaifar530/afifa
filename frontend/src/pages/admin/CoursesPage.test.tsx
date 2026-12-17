// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: the admin's «المقررات» list and create form. Registration
// times are typed in the course's zone (Muscat by default) whatever the
// browser's zone is.
// AF-049: «إنشاء مقرر» and the empty state open the set-up wizard; creating
// is tested in CourseSetupPage.test.tsx.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";

const courses = [
  {
    id: "c1",
    name_ar: "مقرر الربيع",
    name_en: null,
    academic_year: "1448",
    timezone: "Asia/Muscat",
    registration_opens_at: "2027-01-20T04:00:00Z",
    registration_closes_at: "2027-01-30T19:59:00Z",
    teaching_starts_on: "2027-02-01",
    teaching_ends_on: "2027-04-30",
    default_capacity: 15,
    default_duration_minutes: 60,
    published_at: null,
    archived_at: null,
    state: "draft",
    last_day_to_add: "2027-01-19",
    breaks: [],
  },
];

// AF-046: the year is picked from the list of academic years.
const years = [{ id: "y1", name: "1448", courses_count: 1, series_count: 0, enrolled_count: 0, created_at: "2026-12-01T00:00:00Z" }];

const get = vi.fn(async (url: string) => {
  if (url === "admin/courses") return { data: courses };
  if (url === "admin/academic-years") return { data: years };
  return Promise.reject(new Error(`unexpected ${url}`));
});
const post = vi.fn(async (_url: string, body: Record<string, unknown>) => ({ data: { ...courses[0], ...body, id: "c2" } }));
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    post: (url: string, body: Record<string, unknown>) => post(url, body),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));
vi.mock("../../lib/sessionTime", async () => {
  const actual = await vi.importActual<typeof import("../../lib/sessionTime")>("../../lib/sessionTime");
  return { ...actual, detectBrowserTimezone: () => "Europe/Paris" };
});

import { CoursesPage } from "./CoursesPage";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/admin/courses"]}>
        <Routes>
          <Route path="/admin/courses" element={<CoursesPage />} />
          <Route path="/admin/courses/:id" element={<p>detail page</p>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("CoursesPage", () => {
  beforeEach(() => {
    get.mockClear();
    post.mockClear();
  });

  it("lists the courses with their state, each opening its page", async () => {
    renderPage();
    const row = await screen.findByTestId("course-row");
    expect(row).toHaveTextContent("مقرر الربيع · 1448");
    expect(row).toHaveTextContent("courses.states.draft");
    expect(row).toHaveAttribute("href", "/admin/courses/c1");
  });

  // AF-049 (WZ1, contract 7): «إنشاء مقرر» opens the wizard; the in-page form is
  // gone. Its two tests (the body, read in the course zone, and the refusal of
  // an incomplete form) moved to CourseSetupPage.test.tsx (the fresh run checks
  // 08:00 Muscat with a Paris browser, and every step's check).
  it("«إنشاء مقرر» opens the set-up wizard", async () => {
    renderPage();
    await screen.findByTestId("course-row");
    expect(screen.getByRole("link", { name: "courses.create" })).toHaveAttribute("href", "/admin/courses/setup");
    expect(screen.queryByTestId("course-form")).toBeNull();
    expect(screen.queryByRole("button", { name: "courses.create" })).toBeNull();
  });

  it("AF-050 + AF-049: no مقرر yet: «لم يُعدّ مقرر بعد» says what to do, and its button opens the wizard", async () => {
    get.mockImplementation(async (url: string) => {
      if (url === "admin/courses") return { data: [] };
      if (url === "admin/academic-years") return { data: [] };
      return Promise.reject(new Error(`unexpected ${url}`));
    });
    renderPage();
    expect(await screen.findByText("courses.admin.emptyOne")).toBeInTheDocument();
    expect(screen.getByText("courses.admin.emptyOneHint")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "courses.admin.startSetup" })).toHaveAttribute("href", "/admin/courses/setup");
    expect(screen.getByRole("link", { name: "courses.create" })).toHaveAttribute("href", "/admin/courses/setup");
    get.mockImplementation(async (url: string) => {
      if (url === "admin/courses") return { data: courses };
      if (url === "admin/academic-years") return { data: years };
      return Promise.reject(new Error(`unexpected ${url}`));
    });
  });
});
