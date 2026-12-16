// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 phase W1 (build notes 1.8 W1): the course page with several open
// مقررات: the invitations start on "choose" (the chosen ones first, «الكل»
// asks first) and the series waiting for approval are counted when > 0. With
// one open مقرر the panel is today's. Plus the move dialog grouped by مقرر
// with its warning.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { Room, User } from "../../types";
import { useAuthStore } from "../../stores/authStore";

const course = {
  id: "c1",
  name_ar: "سورة مريم",
  name_en: null,
  academic_year: "1448",
  academic_year_id: "y2",
  timezone: "Asia/Muscat",
  registration_opens_at: "2027-01-20T04:00:00Z",
  registration_closes_at: "2027-01-30T19:59:00Z",
  teaching_starts_on: "2027-02-01",
  teaching_ends_on: "2027-04-30",
  default_capacity: 15,
  default_duration_minutes: 60,
  published_at: "2027-01-01T00:00:00Z",
  archived_at: null,
  state: "preparing",
  last_day_to_add: "2027-01-19",
  breaks: [],
  totals: {
    teachers_total: 2,
    teachers_confirmed: 1,
    series_confirmed: 1,
    series_draft: 0,
    seats_total: 15,
    enrolled_total: 3,
    series_pending_approval: 0,
  },
};
let current = { ...course };
let openCount = 1;

const openCourse = (id: string) => ({
  id,
  name_ar: id,
  name_en: null,
  academic_year_id: "y2",
  academic_year: "1448",
  state: "preparing",
  registration_opens_at: "2027-01-20T04:00:00Z",
  registration_closes_at: "2027-01-30T19:59:00Z",
  teaching_starts_on: "2027-02-01",
  teaching_ends_on: "2027-04-30",
  last_day_to_add: "2027-01-19",
  teacher_add_closed: false,
  series_count: 0,
  seats_free: 0,
});

const teachers = [
  {
    teacher_id: "t1",
    name: "Amal",
    email: "a@example.com",
    role: "teacher",
    institution_code: null,
    institution_name: null,
    supervisor_id: null,
    supervisor_name: null,
    invited_first_at: null,
    invited_last_at: null,
    invite_count: 0,
    confirmed_series: 0,
    draft_series: 0,
  },
];

let rooms: Room[] = [];
const get = vi.fn(async (url: string) => {
  if (url === "admin/courses/c1") return { data: current };
  if (url === "admin/courses/c1/teachers") return { data: teachers };
  if (url === "courses/c1/series") return { data: [] };
  if (url === "courses/open")
    return {
      data: {
        courses: ["c1", "c2", "c3"].slice(0, openCount).map(openCourse),
        parallel_courses: true,
        teacher_course_limit: 1,
        series_approval: true,
        now: "2027-01-10T00:00:00Z",
      },
    };
  if (url === "rooms") return { data: { items: rooms, total: rooms.length, limit: 100, offset: 0 } };
  return Promise.reject(new Error(`unexpected ${url}`));
});
const post = vi.fn<(url: string, body: unknown) => Promise<unknown>>(async (url) => {
  if (url === "admin/courses/c1/invitations") return { data: { sent: 1, skipped_recent: 0, skipped_has_series: 0 } };
  return { data: { id: "e-2", room_id: "hajj-1", from_room_id: "from", student_id: "st-1", student_name: "Maryam", enrolled_at: "", course_changed: true } };
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    post: (url: string, body: unknown) => post(url, body),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { CourseDetailPage } from "./CourseDetailPage";
import { MoveStudentModal, moveGroups } from "../../components/enrollment/MoveStudentModal";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/admin/courses/c1"]}>
        <Routes>
          <Route path="/admin/courses/:id" element={<CourseDetailPage />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("CourseDetailPage with several open مقررات (AF-046)", () => {
  beforeEach(() => {
    current = { ...course };
    openCount = 1;
    get.mockClear();
    post.mockClear();
    useAuthStore.setState({
      user: { id: "a1", name: "Admin", role: "admin", permissions: ["courses_manage", "series_manage"] } as User,
    });
  });
  afterEach(() => vi.restoreAllMocks());

  it("one open مقرر: today's panel («الكل» first, no extra line), no approval count at 0", async () => {
    renderPage();
    const panel = await screen.findByTestId("course-teachers");
    await waitFor(() => expect(get).toHaveBeenCalledWith("courses/open"));
    expect(within(panel).queryByTestId("invite-choose-first")).toBeNull();
    expect(within(panel).getAllByRole("button")[0]).toHaveTextContent("courses.invite.all");
    expect(screen.queryByTestId("series-pending-approval")).toBeNull();
  });

  it("several: starts on choose, the chosen ones first, «الكل» asks first", async () => {
    openCount = 3;
    const confirm = vi.spyOn(window, "confirm").mockReturnValueOnce(false).mockReturnValueOnce(true);
    renderPage();
    const box = await screen.findByTestId("invite-choose-first");
    expect(box).toHaveTextContent("courses.invite.several");
    const buttons = within(box).getAllByRole("button");
    expect(buttons[0]).toHaveTextContent("courses.invite.chosen 0");
    expect(buttons[0]).toBeDisabled();
    fireEvent.click(within(box).getByRole("button", { name: "courses.invite.all" }));
    expect(confirm).toHaveBeenCalledWith("courses.invite.allConfirm");
    expect(post).not.toHaveBeenCalled();
    fireEvent.click(within(box).getByRole("button", { name: "courses.invite.all" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("admin/courses/c1/invitations", { only_without_series: false }));
    fireEvent.click(screen.getByRole("checkbox", { name: "Amal" }));
    fireEvent.click(within(box).getByRole("button", { name: "courses.invite.chosen 1" }));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("admin/courses/c1/invitations", { teacher_ids: ["t1"], only_without_series: false }),
    );
  });

  it("counts the series waiting for approval when there are any", async () => {
    current = { ...course, totals: { ...course.totals, series_pending_approval: 4 } };
    renderPage();
    expect(await screen.findByTestId("series-pending-approval")).toHaveTextContent("courses.totals.seriesPendingApproval: 4");
  });
});

const room = (id: string, teacher_id: string, course_id: string | null, course_name: string | null, extra: Partial<Room> = {}): Room =>
  ({
    id,
    name: `Halaqah ${id}`,
    teacher_id,
    teacher_name: teacher_id,
    max_students: 10,
    enrolled_count: 3,
    is_active: true,
    capabilities: ["enrollment_move"],
    course_id,
    course_name,
    ...extra,
  }) as Room;

describe("MoveStudentModal grouped by مقرر (AF-046)", () => {
  const supervisor = { id: "s-1", permissions: ["enrollment_move"] } as unknown as User;
  const from = room("from", "t-1", "maryam", "سورة مريم");

  beforeEach(() => {
    post.mockClear();
    rooms = [
      from,
      room("maryam-other", "t-2", "maryam", "سورة مريم"),
      room("maryam-same", "t-1", "maryam", "سورة مريم"),
      room("hajj-1", "t-3", "hajj", "سورة الحج"),
      room("free", "t-4", null, null),
    ];
  });

  it("is today's list when every target is in her مقرر", () => {
    expect(moveGroups([from, room("x", "t-2", "maryam", "سورة مريم")], from, supervisor)).toBeNull();
  });

  it("one مقرر plus free halaqat is today's list (a free halaqah is not a مقرر)", () => {
    const one = [from, room("maryam-other", "t-2", "maryam", "سورة مريم"), room("free", "t-4", null, null)];
    expect(moveGroups(one, from, supervisor)).toBeNull();
    expect(moveGroups(one, room("free-from", "t-9", null, null), supervisor)).toBeNull();
  });

  it("groups by مقرر: hers first (same teacher first), the others, free halaqat last", () => {
    const groups = moveGroups(rooms, from, supervisor)!;
    expect(groups.map((g) => [g.courseId, g.current, g.rooms.map((r) => r.id)])).toEqual([
      ["maryam", true, ["maryam-same", "maryam-other"]],
      ["hajj", false, ["hajj-1"]],
      [null, false, ["free"]],
    ]);
  });

  it("shows the groups and warns when the مقرر changes, then moves her", async () => {
    const onMoved = vi.fn();
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={qc}>
        <MoveStudentModal
          open
          room={from}
          user={supervisor}
          enrollment={{ id: "e-1", student_id: "st-1", student_name: "Maryam", enrolled_at: "2026-12-01T00:00:00Z" }}
          onClose={() => {}}
          onMoved={onMoved}
        />
      </QueryClientProvider>,
    );
    const select = await screen.findByTestId("move-target");
    expect([...select.querySelectorAll("optgroup")].map((g) => g.getAttribute("label"))).toEqual([
      "enrollment.move.courseGroupCurrent سورة مريم",
      "enrollment.move.courseGroup سورة الحج",
      "enrollment.move.noCourse",
    ]);
    fireEvent.change(select, { target: { value: "maryam-other" } });
    expect(screen.queryByTestId("move-course-changed")).toBeNull();
    fireEvent.change(select, { target: { value: "free" } });
    expect(screen.queryByTestId("move-course-changed")).toBeNull();
    fireEvent.change(select, { target: { value: "hajj-1" } });
    expect(screen.getByTestId("move-course-changed")).toHaveTextContent("enrollment.move.courseChanged");
    fireEvent.click(screen.getByRole("button", { name: "enrollment.move.confirm" }));
    await waitFor(() => expect(onMoved).toHaveBeenCalled());
    expect(post).toHaveBeenCalledWith("rooms/from/enrollments/e-1/move", { to_room_id: "hajj-1" });
  });
});
