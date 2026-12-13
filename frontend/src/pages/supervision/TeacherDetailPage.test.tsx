// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 4: one of her teachers (`/supervision/teachers/:id`): header,
// then the tabs الحلقات / الطالبات / الحصص. Out of her scope: 404.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";

const DAY = 24 * 60 * 60 * 1000;
const at = (days: number) => new Date(Date.now() + days * DAY).toISOString();

const detail = {
  id: "t-1",
  name: "Amal",
  full_name: "Amal Bint Said",
  email: "amal@example.com",
  phone: "+96890000000",
  country_code: "OM",
  qiraat_taught: ["hafs_asim"],
  last_seen_at: null,
  calendar_connected: true,
  supervisor: { id: "s-1", name: "Supervisor One" },
  rooms_count: 1,
  students_count: 2,
  pending_count: 1,
  sessions_held_30d: 3,
  sessions_cancelled_30d: 0,
  attendance_rate_30d: 75,
  last_session_at: at(-3),
  next_session_at: at(2),
  rooms: [
    {
      id: "r-1",
      name: "Al-Nour",
      is_active: true,
      is_public: false,
      halaqah_type: "memorization",
      riwaya: "hafs",
      max_students: 10,
      enrolled_count: 2,
      pending_count: 1,
      created_at: at(-60),
      next_session_at: at(2),
      last_session_at: at(-3),
    },
  ],
  sessions: [
    { id: "x-up", room_id: "r-1", room_name: "Al-Nour", title: "Next lesson", scheduled_at: at(2), duration_minutes: 60, status: "scheduled", attended_count: 0, attendance_count: 0 },
    { id: "x-done", room_id: "r-1", room_name: "Al-Nour", title: "Past lesson", scheduled_at: at(-3), duration_minutes: 60, status: "completed", attended_count: 2, attendance_count: 3 },
  ],
};

const students = [
  {
    id: "st-1",
    name: "Sara",
    full_name: "Sara Bint Ali",
    email: "sara@example.com",
    phone: "+96891111111",
    country_code: "OM",
    country: "OM",
    rooms: [{ id: "r-1", name: "Al-Nour", since: at(-30) }],
    since: at(-30),
    attendance_rate: 66.7,
    last_recitation_at: at(-1),
  },
];

const currentCourse = {
  id: "c1",
  name_ar: "مقرر الربيع",
  name_en: null,
  academic_year: "1448",
  timezone: "Asia/Muscat",
  registration_opens_at: at(-1),
  registration_closes_at: at(9),
  teaching_starts_on: "2027-02-01",
  teaching_ends_on: "2027-04-30",
  default_capacity: 15,
  default_duration_minutes: 60,
  published_at: at(-10),
  archived_at: null,
  state: "registration",
  last_day_to_add: "2027-01-19",
  breaks: [],
};

const get = vi.fn(async (url: string) => {
  if (url === "supervision/teachers/t-1") return { data: detail };
  if (url === "supervision/teachers/t-1/students") return { data: students };
  // AF-024: the current مقرر and her series in it.
  if (url === "courses/current") return { data: { course: currentCourse, teacher_add_closed: true } };
  if (url === "courses/c1/series") return { data: [] };
  if (url === "places") return { data: { places: [], institutions: [], can_manage: true } };
  return Promise.reject({ isAxiosError: true, response: { status: 404, data: { code: "not_found" } } });
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "en" },
  }),
}));

import { TeacherDetailPage } from "./TeacherDetailPage";

function renderAt(id: string) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[`/supervision/teachers/${id}`]}>
        <Routes>
          <Route path="/supervision/teachers/:id" element={<TeacherDetailPage />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

function openTab(name: RegExp) {
  const tab = screen.getByRole("tab", { name });
  fireEvent.mouseDown(tab, { button: 0 });
  fireEvent.click(tab);
}

describe("TeacherDetailPage", () => {
  beforeEach(() => {
    get.mockClear();
    useAuthStore.setState({
      user: { id: "s-1", name: "Supervisor One", role: "supervisor", permissions: ["supervision_view"] } as User,
    });
  });

  it("shows her contact details and halaqat", async () => {
    renderAt("t-1");
    expect(await screen.findByRole("heading", { name: "Amal Bint Said" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "amal@example.com" })).toHaveAttribute("href", "mailto:amal@example.com");
    expect(screen.getByRole("link", { name: "+96890000000" })).toHaveAttribute("href", "tel:+96890000000");
    expect(screen.getByText("supervision.teacher.calendarOn")).toBeInTheDocument();
    expect(screen.getByText("حفص عن عاصم")).toBeInTheDocument();
    expect(screen.getByText("Supervisor One")).toBeInTheDocument();
    // الحلقات is open first; the halaqah links to the existing room page.
    const room = screen.getByRole("link", { name: /Al-Nour/ });
    expect(room).toHaveAttribute("href", "/rooms/r-1");
    expect(room).toHaveTextContent("supervision.teacher.rooms.enrolled 2 | 10");
    expect(room).toHaveTextContent("supervision.teacher.rooms.pending 1");
    // The students are read only when their tab opens.
    expect(get).not.toHaveBeenCalledWith("supervision/teachers/t-1/students");
  });

  it("lists her students with contact details, each opening the progress page", async () => {
    renderAt("t-1");
    await screen.findByRole("heading", { name: "Amal Bint Said" });
    openTab(/supervision.teacher.tabs.students/);
    const list = await screen.findByTestId("teacher-students");
    expect(within(list).getByRole("link", { name: "supervision.teacher.students.openProgress Sara Bint Ali" })).toHaveAttribute(
      "href",
      "/students/st-1/progress",
    );
    expect(within(list).getByRole("link", { name: "sara@example.com" })).toBeInTheDocument();
    expect(within(list).getByText("67%")).toBeInTheDocument();
    expect(within(list).getByText("Al-Nour")).toBeInTheDocument();
  });

  it("splits her sessions into upcoming and recent", async () => {
    renderAt("t-1");
    await screen.findByRole("heading", { name: "Amal Bint Said" });
    openTab(/supervision.teacher.tabs.sessions/);
    const next = await screen.findByRole("link", { name: "Next lesson · Al-Nour" });
    expect(next).toHaveAttribute("href", "/sessions/x-up");
    const past = screen.getByRole("link", { name: "Past lesson · Al-Nour" });
    expect(past.closest("li")).toHaveTextContent("supervision.teacher.sessions.attendance 2 | 3");
    const headings = screen.getAllByRole("heading", { level: 3 }).map((h) => h.textContent);
    expect(headings).toEqual(["supervision.teacher.sessions.upcoming", "supervision.teacher.sessions.recent"]);
  });

  // AF-024: her series in the current مقرر and «إضافة سلسلة لأميرة» (after
  // registration opens too: the lock binds only the أميرة herself).
  it("shows her series in the current course and adds one for her", async () => {
    useAuthStore.setState({
      user: {
        id: "s-1",
        name: "Supervisor One",
        role: "supervisor",
        permissions: ["supervision_view", "series_manage", "series_add_for_teacher"],
      } as User,
    });
    renderAt("t-1");
    const section = await screen.findByTestId("teacher-series");
    expect(section).toHaveTextContent("courses.teacherSeries.title مقرر الربيع");
    expect(await within(section).findByText("courses.teacherSeries.none")).toBeInTheDocument();
    fireEvent.click(within(section).getByTestId("add-series-for-teacher"));
    expect(within(section).getByTestId("series-form")).toBeInTheDocument();
    expect(get).toHaveBeenCalledWith("courses/c1/series");
  });

  it("has no series section without the series right", async () => {
    renderAt("t-1");
    await screen.findByRole("heading", { name: "Amal Bint Said" });
    expect(screen.queryByTestId("teacher-series")).toBeNull();
  });

  it("says a teacher outside her scope is not hers (404)", async () => {
    renderAt("t-9");
    expect(await screen.findByRole("heading", { name: "supervision.teacher.notFound" })).toBeInTheDocument();
  });
});
