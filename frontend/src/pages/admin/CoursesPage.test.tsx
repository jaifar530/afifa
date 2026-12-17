// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: the admin's «المقررات» list and create form. Registration
// times are typed in the course's zone (Muscat by default) whatever the
// browser's zone is.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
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

  it("creates a course; registration times are read in the course zone", async () => {
    renderPage();
    await screen.findByTestId("course-row");
    fireEvent.click(screen.getByRole("button", { name: "courses.create" }));
    const form = screen.getByTestId("course-form");
    fireEvent.change(screen.getByLabelText("courses.fields.nameAr"), { target: { value: "مقرر الخريف" } });
    // AF-046: picked from the list (was typed).
    await screen.findByText("1448", { selector: "option" });
    fireEvent.change(screen.getByLabelText("courses.fields.year"), { target: { value: "y1" } });
    fireEvent.change(screen.getByLabelText("courses.fields.registrationOpens"), { target: { value: "2027-08-01T08:00" } });
    fireEvent.change(screen.getByLabelText("courses.fields.registrationCloses"), { target: { value: "2027-08-15T23:59" } });
    fireEvent.change(screen.getByLabelText("courses.fields.teachingFrom"), { target: { value: "2027-09-01" } });
    fireEvent.change(screen.getByLabelText("courses.fields.teachingTo"), { target: { value: "2027-12-31" } });
    fireEvent.click(screen.getByRole("button", { name: "courses.fields.addBreak" }));
    fireEvent.change(screen.getByLabelText("courses.fields.breakFrom"), { target: { value: "2027-10-10" } });
    fireEvent.change(screen.getByLabelText("courses.fields.breakTo"), { target: { value: "2027-10-16" } });
    fireEvent.submit(form);
    await waitFor(() => expect(post).toHaveBeenCalledTimes(1));
    const [url, body] = post.mock.calls[0]!;
    expect(url).toBe("admin/courses");
    expect(body).toMatchObject({
      name_ar: "مقرر الخريف",
      academic_year: "1448",
      timezone: "Asia/Muscat",
      // 08:00 Muscat (UTC+4), not 08:00 Paris.
      registration_opens_at: "2027-08-01T04:00:00.000Z",
      registration_closes_at: "2027-08-15T19:59:00.000Z",
      teaching_starts_on: "2027-09-01",
      teaching_ends_on: "2027-12-31",
      breaks: [{ starts_on: "2027-10-10", ends_on: "2027-10-16", label: null }],
    });
    expect(await screen.findByText("detail page")).toBeInTheDocument();
  });

  it("refuses to send an incomplete form", async () => {
    renderPage();
    await screen.findByTestId("course-row");
    fireEvent.click(screen.getByRole("button", { name: "courses.create" }));
    fireEvent.submit(screen.getByTestId("course-form"));
    expect(await screen.findByRole("alert")).toHaveTextContent("courses.errors.missing_dates");
    expect(post).not.toHaveBeenCalled();
  });

  it("AF-050: no مقرر yet: «لا مقررات بعد» says what to do, and its button opens the form", async () => {
    get.mockImplementation(async (url: string) => {
      if (url === "admin/courses") return { data: [] };
      if (url === "admin/academic-years") return { data: [] };
      return Promise.reject(new Error(`unexpected ${url}`));
    });
    renderPage();
    expect(await screen.findByText("guidance.empty.coursesNoneTitle")).toBeInTheDocument();
    expect(screen.getByText("guidance.empty.coursesNone")).toBeInTheDocument();
    const buttons = screen.getAllByRole("button", { name: "courses.create" });
    fireEvent.click(buttons[buttons.length - 1]!);
    expect(await screen.findByTestId("course-form")).toBeInTheDocument();
    expect(screen.queryByText("guidance.empty.coursesNoneTitle")).toBeNull();
    get.mockImplementation(async (url: string) => {
      if (url === "admin/courses") return { data: courses };
      if (url === "admin/academic-years") return { data: years };
      return Promise.reject(new Error(`unexpected ${url}`));
    });
  });
});
