// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-046 phase R (build notes 1.8): with more than one مقرر open, the join
// link's «حلقتي» (after `not_enrolled`) leads to the مقرر of her seat; with no
// seat, to the مقرر cards; with one مقرر, the plain page (JoinLinkPage.test).

import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import i18n from "../../i18n";
import { useAuthStore } from "../../stores/authStore";
import type { OpenCourse, OpenCourses } from "../../data/courses";

const openJoinLink = vi.fn();
vi.mock("../../data/join", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../data/join")>()),
  openJoinLink: (...args: unknown[]) => openJoinLink(...args),
  fetchJoinStatus: vi.fn(),
}));

let openList: OpenCourses;
vi.mock("../../data/courses", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../data/courses")>()),
  useOpenCourses: () => ({ data: openList, isError: false }),
}));

import { JoinLinkPage } from "./JoinLinkPage";

function course(id: string, over: Partial<OpenCourse> = {}): OpenCourse {
  return {
    id,
    name_ar: id,
    name_en: null,
    academic_year_id: "y1",
    academic_year: "1448",
    state: "registration",
    registration_opens_at: "2027-01-10T04:00:00Z",
    registration_closes_at: "2027-01-20T04:00:00Z",
    teaching_starts_on: "2027-01-24",
    teaching_ends_on: "2027-05-30",
    last_day_to_add: "2027-01-09",
    teacher_add_closed: true,
    series_count: 3,
    seats_free: 20,
    my_seat: null,
    year_seat: null,
    ...over,
  };
}

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/j/k7m2-p9xd"]}>
        <Routes>
          <Route path="/j/:code" element={<JoinLinkPage />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

beforeAll(async () => {
  await i18n.changeLanguage("ar");
});

beforeEach(() => {
  openJoinLink.mockReset();
  openJoinLink.mockRejectedValue({ isAxiosError: true, response: { status: 403, data: { error: "not_enrolled", code: "not_enrolled" } } });
  useAuthStore.setState({
    token: "t",
    user: { id: "u1", name: "x", role: "student", permissions: ["room_join"] } as never,
    isLoading: false,
  });
});

describe("JoinLinkPage with several مقررات", () => {
  it("leads «حلقتي» to the مقرر of her seat", async () => {
    openList = {
      courses: [course("c1"), course("c2", { my_seat: { room_id: "r2", room_name: "حلقة الأحد", status: "approved" } })],
      parallel_courses: true,
      teacher_course_limit: 1,
      series_approval: false,
      now: "2027-01-12T00:00:00Z",
    };
    renderPage();
    expect(await screen.findByRole("link", { name: "حلقاتي" })).toHaveAttribute("href", "/choose-series?course=c2");
  });

  it("without a seat, to the مقرر cards", async () => {
    openList = {
      courses: [course("c1"), course("c2")],
      parallel_courses: true,
      teacher_course_limit: 1,
      series_approval: false,
      now: "2027-01-12T00:00:00Z",
    };
    renderPage();
    expect(await screen.findByRole("link", { name: "حلقاتي" })).toHaveAttribute("href", "/choose-series");
  });
});
