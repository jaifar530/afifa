// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 phase W1: the student's home card and the series page's link with
// several مقررات. One open مقرر: today's card (`courses/current`), plain links.
// Several: her مقرر and series when she holds a seat this year, else the open
// مقررات, each link with `?course=`.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { Room, User } from "../../types";
import type { OpenCourse } from "../../data/courses";

let open: unknown;
let current: unknown;
const get = vi.fn(async (url: string) => {
  if (url === "courses/open") return { data: open };
  if (url === "courses/current") return { data: current };
  return { data: [] };
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { ChooseSeriesHomeCard } from "./ChooseSeriesHomeCard";
import { RoomOverviewSection } from "../../pages/rooms/sections/RoomOverviewSection";

function course(id: string, name: string, over: Partial<OpenCourse> = {}): OpenCourse {
  return {
    id,
    name_ar: name,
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
    series_count: 2,
    seats_free: 10,
    my_seat: null,
    year_seat: null,
    ...over,
  };
}

const wrap = (ui: React.ReactNode) => {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>{ui}</MemoryRouter>
    </QueryClientProvider>,
  );
};

const several = (courses: OpenCourse[]) => ({
  courses,
  parallel_courses: true,
  teacher_course_limit: 1,
  series_approval: false,
  now: "2027-01-12T00:00:00Z",
});

describe("ChooseSeriesHomeCard (AF-046)", () => {
  beforeEach(() => {
    get.mockClear();
    current = { course: { id: "maryam", name_ar: "سورة مريم", state: "registration" }, teacher_add_closed: true };
  });

  it("one open مقرر: today's card with the plain link", async () => {
    open = several([course("maryam", "سورة مريم")]);
    wrap(<ChooseSeriesHomeCard />);
    const card = await screen.findByTestId("choose-series-home");
    expect(card).toHaveTextContent("courses.choose.home.open سورة مريم");
    expect(within(card).getByRole("link", { name: "courses.choose.home.cta" })).toHaveAttribute("href", "/choose-series");
  });

  it("several, no seat: lists the open مقررات, each link with its مقرر", async () => {
    open = several([
      course("maryam", "سورة مريم"),
      course("hajj", "سورة الحج", { state: "preparing" }),
      course("anbiya", "سورة الأنبياء", { state: "running" }),
    ]);
    wrap(<ChooseSeriesHomeCard />);
    const card = await screen.findByTestId("choose-series-home");
    expect(card).toHaveTextContent("courses.choose.home.pickTitle");
    const links = within(screen.getByTestId("home-open-courses")).getAllByRole("link");
    expect(links.map((a) => a.getAttribute("href"))).toEqual(["/choose-series?course=maryam", "/choose-series?course=hajj"]);
    expect(links[0]).toHaveTextContent("سورة مريم | courses.choose.state.registration");
    expect(links[1]).toHaveTextContent("سورة الحج | courses.choose.state.preparing");
    expect(get).not.toHaveBeenCalledWith("courses/current");
  });

  it("several, with her seat: names her مقرر and series", async () => {
    open = several([
      course("maryam", "سورة مريم"),
      course("hajj", "سورة الحج", { my_seat: { room_id: "r1", room_name: "سلسلة آمنة", status: "approved" } }),
    ]);
    wrap(<ChooseSeriesHomeCard />);
    expect(await screen.findByTestId("home-my-seat")).toHaveTextContent("courses.choose.home.mine سورة الحج | سلسلة آمنة");
    expect(screen.getByRole("link", { name: "courses.choose.home.openMine" })).toHaveAttribute(
      "href",
      "/choose-series?course=hajj",
    );
  });
});

describe("RoomOverviewSection link (AF-046)", () => {
  const student = { id: "s1", name: "Sara", role: "student", permissions: ["room_join"] } as User;
  const room = {
    id: "r1",
    name: "سلسلة آمنة",
    teacher_id: "t1",
    teacher_name: "آمنة",
    max_students: 15,
    is_active: true,
    created_at: "2027-01-01T00:00:00Z",
    enrolled_count: 4,
    is_public: false,
    enrollment_open: true,
    requires_approval: false,
    pending_count: 0,
    my_status: "approved",
    description: null,
    enrollment_deadline_at: null,
    setup_completed_at: "2027-01-01T00:00:00Z",
    timezone: "Asia/Muscat",
    course_id: "hajj",
  } as unknown as Room;

  it("carries the series' مقرر when several are open", async () => {
    open = several([course("maryam", "سورة مريم"), course("hajj", "سورة الحج")]);
    wrap(
      <RoomOverviewSection
        room={room}
        user={student}
        isArchived={false}
        studentActionLoading={false}
        onStudentJoin={() => {}}
        onLeaveRoom={() => {}}
        onCancelPendingRequest={() => {}}
      />,
    );
    const box = screen.getByTestId("room-choose-series");
    await vi.waitFor(() =>
      expect(within(box).getByRole("link", { name: "courses.nav.choose" })).toHaveAttribute(
        "href",
        "/choose-series?course=hajj",
      ),
    );
  });
});
