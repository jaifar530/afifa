// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: one مقرر for the admin: publish, the launch e-mail (all,
// re-send to those without series, chosen), the schedule change (preview,
// then apply), «إضافة سلسلة لأميرة» and every series.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";

const base = {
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
  published_at: "2027-01-01T00:00:00Z" as string | null,
  archived_at: null,
  state: "preparing",
  last_day_to_add: "2027-01-19",
  breaks: [] as { starts_on: string; ends_on: string; label: string | null }[],
  totals: { teachers_total: 2, teachers_confirmed: 1, series_confirmed: 1, series_draft: 0, seats_total: 15, enrolled_total: 3 },
};
let course = { ...base };

const teachers = [
  {
    teacher_id: "t1",
    name: "Amal",
    email: "a@example.com",
    role: "teacher",
    institution_code: "X",
    institution_name: "Inst X",
    supervisor_id: "s1",
    supervisor_name: "Sup",
    invited_first_at: null,
    invited_last_at: null,
    invite_count: 0,
    confirmed_series: 0,
    draft_series: 0,
  },
  {
    teacher_id: "t2",
    name: "Huda",
    email: "h@example.com",
    role: "teacher",
    institution_code: "X",
    institution_name: "Inst X",
    supervisor_id: null,
    supervisor_name: null,
    invited_first_at: "2027-01-02T08:00:00Z",
    invited_last_at: "2027-01-02T08:00:00Z",
    invite_count: 1,
    confirmed_series: 1,
    draft_series: 0,
  },
];

const series = [
  {
    id: "r1",
    name: "حلقة الأحد 20:00",
    teacher_id: "t2",
    teacher_name: "Huda",
    course_id: "c1",
    delivery_mode: "online",
    institution_code: "X",
    institution_name: "Inst X",
    place_id: null,
    place_name: null,
    series_state: "confirmed",
    weekday: 6,
    start_minute: 1200,
    duration_minutes: 60,
    max_students: 15,
    timezone: "Asia/Muscat",
    enrolled_count: 3,
    pending_count: 0,
    sessions_count: 13,
    untitled_count: 13,
    first_session_at: null,
    last_session_at: null,
    can_edit: true,
    can_delete: false,
    can_confirm: false,
    can_edit_capacity: true,
    can_change_place: false,
    can_edit_titles: true,
  },
];

const get = vi.fn<(url: string, opts?: unknown) => Promise<unknown>>(async (url) => {
  if (url === "admin/courses/c1") return { data: course };
  if (url === "admin/courses/c1/teachers") return { data: teachers };
  if (url === "courses/c1/series") return { data: series };
  if (url === "places") return { data: { places: [], institutions: [], can_manage: true } };
  // AF-046: the clone's year is picked from the list of academic years.
  if (url === "admin/academic-years")
    return {
      data: [
        { id: "y2", name: "1449", courses_count: 0, series_count: 0, enrolled_count: 0, created_at: "" },
        { id: "y1", name: "1448", courses_count: 1, series_count: 3, enrolled_count: 4, created_at: "" },
      ],
    };
  return Promise.reject(new Error(`unexpected ${url}`));
});
const post = vi.fn<(url: string, body?: unknown) => Promise<unknown>>(async (url, body) => {
  // AF-024 phase E: «نسخ إلى سنة جديدة» and the archive.
  if (url === "admin/courses/c1/clone")
    return {
      data: {
        ...base,
        ...(body as object),
        id: "c2",
        state: "draft",
        published_at: null,
        drafts: 3,
        skipped: [{ room_id: "r7", room_name: "حلقة الاثنين 18:00", teacher_id: "t9", teacher_name: "Mona", reason: "teacher_not_teaching" }],
        needs_place: [{ room_id: "r8", room_name: "حلقة الثلاثاء 17:00", teacher_id: "t2", teacher_name: "Huda", reason: "place_unavailable" }],
        // Fix pass 2 (finding 8).
        institution_changed: [
          { room_id: "r8", room_name: "حلقة الثلاثاء 17:00", teacher_id: "t2", teacher_name: "Huda", reason: "institution_changed" },
        ],
      },
    };
  if (url === "admin/courses/c1/archive") {
    course = { ...course, archived_at: "2027-06-01T00:00:00Z" as never, state: "archived" };
    return { data: course };
  }
  if (url === "admin/courses/c1/publish") {
    course = { ...course, published_at: "2027-01-01T00:00:00Z", state: "preparing" };
    return { data: course };
  }
  if (url === "admin/courses/c1/invitations") return { data: { sent: 1, skipped_recent: 1, skipped_has_series: 0 } };
  if (url.startsWith("admin/courses/c1/schedule-change/"))
    return {
      data: {
        added: 0,
        cancelled: 2,
        changed: 11,
        series: [{ room_id: "r1", name: "حلقة الأحد 20:00", teacher_name: "Huda", added: 0, cancelled: 2, changed: 11 }],
        applied: url.endsWith("apply"),
      },
    };
  if (url === "courses/c1/series") return { data: series[0] };
  return Promise.reject(new Error(`unexpected ${url}`));
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: unknown) => get(url, opts),
    post: (url: string, body?: unknown) => post(url, body),
    put: vi.fn(),
    delete: vi.fn(),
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

describe("CourseDetailPage", () => {
  beforeEach(() => {
    course = { ...base };
    get.mockClear();
    post.mockClear();
    useAuthStore.setState({
      user: { id: "a1", name: "Admin", role: "admin", permissions: ["courses_manage", "series_add_for_teacher", "series_manage"] } as User,
    });
  });

  it("shows the totals and every series with the teacher's name", async () => {
    renderPage();
    const totals = await screen.findByTestId("course-totals");
    expect(totals).toHaveTextContent("courses.totals.enrolled");
    const list = await screen.findByTestId("course-series");
    const card = within(list).getByTestId("series-card");
    expect(card).toHaveTextContent("Huda");
    expect(within(card).getByRole("link", { name: "courses.series.titles" })).toHaveAttribute("href", "/series/r1/titles");
    expect(within(card).getByRole("button", { name: "courses.series.editCapacity" })).toBeInTheDocument();
    // The course zone reads as a city name, with the zone id beside it.
    expect(screen.getByText("(Asia/Muscat)").parentElement).toHaveTextContent("مسقط (Asia/Muscat)");
  });

  it("publishes a draft course; the launch e-mail waits for it", async () => {
    course = { ...base, published_at: null, state: "draft" };
    renderPage();
    expect(await screen.findByText("courses.invite.publishFirst")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "courses.invite.all" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "courses.admin.publish" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("admin/courses/c1/publish", {}));
  });

  it("sends the launch e-mail to all, to those without a series, and to the chosen", async () => {
    renderPage();
    const box = await screen.findByTestId("course-teachers");
    await within(box).findAllByTestId("teacher-row");
    fireEvent.click(within(box).getByRole("button", { name: "courses.invite.all" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("admin/courses/c1/invitations", { only_without_series: false }));
    expect(await within(box).findByRole("status")).toHaveTextContent("courses.invite.result 1 | 1 | 0");

    fireEvent.click(within(box).getByRole("button", { name: "courses.invite.withoutSeries" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("admin/courses/c1/invitations", { only_without_series: true }));

    fireEvent.click(within(box).getByRole("checkbox", { name: "Amal" }));
    fireEvent.click(within(box).getByRole("button", { name: "courses.invite.chosen 1" }));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("admin/courses/c1/invitations", { teacher_ids: ["t1"], only_without_series: false }),
    );
  });

  it("previews a schedule change before applying it", async () => {
    renderPage();
    const box = await screen.findByTestId("schedule-change");
    const apply = within(box).getByRole("button", { name: "courses.schedule.apply" });
    expect(apply).toBeDisabled();
    fireEvent.change(within(box).getByLabelText("courses.fields.teachingTo"), { target: { value: "2027-04-16" } });
    fireEvent.click(within(box).getByRole("button", { name: "courses.schedule.preview" }));
    const preview = await within(box).findByTestId("schedule-preview");
    expect(preview).toHaveTextContent("courses.schedule.previewTotals 0 | 2 | 11");
    expect(preview).toHaveTextContent("Huda · حلقة الأحد 20:00");
    expect(post).toHaveBeenCalledWith("admin/courses/c1/schedule-change/preview", {
      teaching_starts_on: "2027-02-01",
      teaching_ends_on: "2027-04-16",
      breaks: [],
    });
    fireEvent.click(apply);
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("admin/courses/c1/schedule-change/apply", expect.objectContaining({ teaching_ends_on: "2027-04-16" })),
    );
  });

  it("adds a series for a teacher (confirmed at once, no draft box)", async () => {
    renderPage();
    const box = await screen.findByTestId("course-teachers");
    const rows = await within(box).findAllByTestId("teacher-row");
    fireEvent.click(within(rows[0]!).getByRole("button", { name: "courses.teacherSeries.add" }));
    const panel = screen.getByTestId("add-for-teacher");
    expect(panel).toHaveTextContent("courses.teacherSeries.addFor Amal");
    expect(within(panel).queryByLabelText("courses.series.saveAsDraft")).toBeNull();
    expect(panel).toHaveTextContent("مسقط");
    expect(panel).not.toHaveTextContent("Asia/Muscat");
    fireEvent.click(within(panel).getByRole("button", { name: "courses.series.addForHer" }));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("courses/c1/series", expect.objectContaining({ teacher_id: "t1", draft: false })),
    );
  });

  // AF-069: the button of an أميرة low in the list opens the form above the list.
  it("brings the form for an أميرة into view, puts the focus in it and names it", async () => {
    const seen: Element[] = [];
    const before = Element.prototype.scrollIntoView;
    Element.prototype.scrollIntoView = function (this: Element) {
      seen.push(this);
    };
    try {
      renderPage();
      const box = await screen.findByTestId("course-teachers");
      const rows = await within(box).findAllByTestId("teacher-row");
      for (const row of [rows[0]!, rows[rows.length - 1]!]) {
        seen.length = 0;
        fireEvent.click(within(row).getByRole("button", { name: "courses.teacherSeries.add" }));
        const panel = screen.getByRole("group", { name: /courses\.teacherSeries\.addFor/ });
        expect(seen).toEqual([panel]);
        expect(within(panel).getByLabelText("courses.series.weekday")).toHaveFocus();
      }
    } finally {
      Element.prototype.scrollIntoView = before;
    }
  });

  it("a finished course is read-only: no schedule change, no invitations, no add", async () => {
    course = { ...base, state: "finished" };
    renderPage();
    await screen.findByTestId("course-teachers");
    expect(screen.queryByTestId("schedule-change")).toBeNull();
    expect(screen.queryByRole("button", { name: "courses.invite.all" })).toBeNull();
    expect(screen.queryByRole("button", { name: "courses.teacherSeries.add" })).toBeNull();
  });

  // AF-024 phase E: the year's figures, the archive rule and the copy.
  it("shows the year's figures: attendance taken, its rate, open sheets and requests", async () => {
    course = {
      ...base,
      totals: {
        ...base.totals,
        sessions_confirmed: 24,
        attendance_attended: 180,
        attendance_counted: 200,
        attendance_percent: 90,
        attendance_open: 2,
        requests_pending: 1,
        requests_total: 5,
      } as typeof base.totals,
    };
    renderPage();
    const figures = await screen.findByTestId("course-figures");
    expect(within(figures).getByTestId("figure-sessions")).toHaveTextContent("24");
    expect(within(figures).getByTestId("figure-rate")).toHaveTextContent("90%");
    expect(within(figures).getByTestId("figure-open")).toHaveTextContent("2");
    expect(within(figures).getByTestId("figure-requests")).toHaveTextContent("courses.totals.requestsValue 1 | 5");
  });

  it("archives only a finished course (not one that is running)", async () => {
    renderPage();
    await screen.findByTestId("course-totals");
    expect(screen.queryByRole("button", { name: "courses.admin.archive" })).toBeNull();
    cleanup();

    course = { ...base, state: "finished" };
    vi.spyOn(window, "confirm").mockReturnValue(true);
    renderPage();
    expect(await screen.findByTestId("read-only-note")).toHaveTextContent("courses.admin.finishedNote");
    fireEvent.click(screen.getByRole("button", { name: "courses.admin.archive" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("admin/courses/c1/archive", {}));
  });

  it("copies the course into a new year and says what needs a look", async () => {
    renderPage();
    fireEvent.click(await screen.findByRole("button", { name: "courses.clone.action" }));
    const form = within(screen.getByTestId("clone-form")).getByTestId("course-form");
    expect((within(form).getByLabelText("courses.fields.nameAr") as HTMLInputElement).value).toBe("مقرر الربيع");
    expect((within(form).getByLabelText("courses.fields.year") as HTMLInputElement).value).toBe("");
    // AF-046: picked from the list (was typed).
    await within(form).findByText("1449", { selector: "option" });
    fireEvent.change(within(form).getByLabelText("courses.fields.year"), { target: { value: "y2" } });
    fireEvent.change(within(form).getByLabelText("courses.fields.registrationOpens"), { target: { value: "2028-01-20T08:00" } });
    fireEvent.change(within(form).getByLabelText("courses.fields.registrationCloses"), { target: { value: "2028-01-30T23:59" } });
    fireEvent.change(within(form).getByLabelText("courses.fields.teachingFrom"), { target: { value: "2028-02-06" } });
    fireEvent.change(within(form).getByLabelText("courses.fields.teachingTo"), { target: { value: "2028-05-04" } });
    fireEvent.click(within(form).getByRole("button", { name: "courses.clone.submit" }));
    await waitFor(() => expect(post).toHaveBeenCalledWith("admin/courses/c1/clone", expect.anything()));
    const body = post.mock.calls.find(([u]) => u === "admin/courses/c1/clone")![1];
    expect(body).toMatchObject({
      name_ar: "مقرر الربيع",
      academic_year: "1449",
      timezone: "Asia/Muscat",
      registration_opens_at: "2028-01-20T04:00:00.000Z",
      teaching_starts_on: "2028-02-06",
      teaching_ends_on: "2028-05-04",
      breaks: [],
      default_capacity: 15,
    });
    const result = await screen.findByTestId("clone-result");
    expect(result).toHaveTextContent("courses.clone.done مقرر الربيع | 1449 | 3");
    expect(result).toHaveTextContent("courses.clone.skipped 1");
    expect(result).toHaveTextContent("Mona");
    expect(result).toHaveTextContent("courses.clone.needsPlace 1");
    // Fix pass 2 (finding 8): drafts copied with the أميرة's new institution.
    expect(within(result).getByTestId("clone-institution-changed")).toHaveTextContent(
      "courses.clone.institutionChanged 1",
    );
    expect(within(result).getByTestId("clone-institution-changed")).toHaveTextContent("Huda");
    expect(within(result).getByRole("link", { name: "courses.clone.open" })).toHaveAttribute("href", "/admin/courses/c2");
    expect(screen.queryByTestId("clone-form")).toBeNull();
  });
});

// AF-065 phase 1 (AF-064 1.6 point 8): a مشرفة المنصة teaches too; she adds
// her own groups in a مقرر from «أضيفي حلقات لنفسكِ». The admin does not teach.
describe("CourseDetailPage: «أضيفي حلقات لنفسكِ»", () => {
  beforeEach(() => {
    course = { ...base };
    get.mockClear();
    post.mockClear();
  });

  it("a مشرفة المنصة adds a series with herself as the teacher", async () => {
    useAuthStore.setState({
      user: {
        id: "ps1",
        name: "Mariam",
        role: "platform_staff",
        university_code: "X",
        permissions: ["courses_manage", "series_add_for_teacher", "series_manage"],
      } as User,
    });
    renderPage();
    const box = await screen.findByTestId("course-teachers");
    fireEvent.click(within(box).getByTestId("add-for-self"));
    const panel = screen.getByTestId("add-for-teacher");
    expect(panel).toHaveTextContent("courses.teacherSeries.addSelf");
    expect(within(box).queryByTestId("add-for-self")).toBeNull();
    // Her own halaqat: the button does not say "for her".
    expect(within(panel).queryByRole("button", { name: "courses.series.addForHer" })).toBeNull();
    fireEvent.click(within(panel).getByRole("button", { name: "courses.series.add" }));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("courses/c1/series", expect.objectContaining({ teacher_id: "ps1", draft: false })),
    );
  });

  it("her own row in the list opens the same form for herself", async () => {
    useAuthStore.setState({
      user: { id: "t1", name: "Amal", role: "platform_staff", permissions: ["courses_manage", "series_add_for_teacher"] } as User,
    });
    renderPage();
    const box = await screen.findByTestId("course-teachers");
    const rows = await within(box).findAllByTestId("teacher-row");
    fireEvent.click(within(rows[0]!).getByRole("button", { name: "courses.teacherSeries.add" }));
    expect(screen.getByTestId("add-for-teacher")).toHaveTextContent("courses.teacherSeries.addSelf");
    fireEvent.click(within(rows[1]!).getByRole("button", { name: "courses.teacherSeries.add" }));
    expect(screen.getByTestId("add-for-teacher")).toHaveTextContent("courses.teacherSeries.addFor Huda");
  });

  it("the super admin has no such button; nor has anyone on a finished course", async () => {
    useAuthStore.setState({
      user: { id: "a1", name: "Admin", role: "admin", permissions: ["courses_manage", "series_add_for_teacher", "series_manage"] } as User,
    });
    renderPage();
    const box = await screen.findByTestId("course-teachers");
    await within(box).findAllByTestId("teacher-row");
    expect(within(box).queryByTestId("add-for-self")).toBeNull();
    cleanup();

    course = { ...base, state: "finished" };
    useAuthStore.setState({
      user: { id: "ps1", name: "Mariam", role: "platform_staff", permissions: ["courses_manage"] } as User,
    });
    renderPage();
    await screen.findByTestId("course-teachers");
    expect(screen.queryByTestId("add-for-self")).toBeNull();
  });
});
