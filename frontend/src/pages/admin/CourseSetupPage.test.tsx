// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 phase W1 (WZ1, plan 4.5 and 7): the wizard «إعداد مقرر العام». Each
// step's checks; a year that has its مقرر stops at step 1; "from last year"
// fills the dates moved 52 weeks, the breaks and the numbers; fresh fills the
// defaults; step 5 sends the right body to create or to clone, then publishes;
// a failed publish shows the draft state; the values survive a refresh; the
// "several" variant shows its extra fields. Registration times are read in
// the مقرر's zone whatever the browser's zone.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { AcademicYear, Course } from "../../data/courses";
import { SETUP_STORAGE_KEY } from "../../components/courses/setup/setupState";

function course(over: Partial<Course> = {}): Course {
  return {
    id: "c47",
    name_ar: "سورة مريم",
    name_en: "Surah Maryam",
    surah: 19,
    ayahs_total: 98,
    academic_year: "1447",
    academic_year_id: "y1",
    timezone: "Asia/Muscat",
    registration_opens_at: "2026-01-20T04:00:00Z",
    registration_closes_at: "2026-01-30T19:59:00Z",
    teaching_starts_on: "2026-02-01",
    teaching_ends_on: "2026-04-30",
    default_capacity: 20,
    default_duration_minutes: 45,
    late_after_minutes: 12,
    attendance_reminder_after_minutes: 45,
    attendance_notice_hour: 9,
    teacher_attendance_edit_days: 5,
    attendance_certificate_percent: 80,
    meet_min_presence_percent: 60,
    sort_order: 0,
    published_at: "2026-01-01T00:00:00Z",
    archived_at: null,
    state: "finished",
    last_day_to_add: "2026-01-19",
    breaks: [{ starts_on: "2026-03-10", ends_on: "2026-03-16", label: "إجازة" }],
    ...over,
  };
}

let years: AcademicYear[];
let courses: Course[];
let parallel: boolean;
let publishFails: boolean;
let refusal: { status: number; data: Record<string, unknown> } | null;
let support: { whatsapp: string | null; email: string | null };

const get = vi.fn(async (url: string) => {
  if (url === "admin/academic-years") return { data: years };
  if (url === "admin/courses") return { data: courses };
  if (url === "admin/course-settings")
    return { data: { parallel_courses: parallel, teacher_course_limit: 1, series_approval: false, can_change_parallel: false } };
  if (/^admin\/courses\/c\d+\/teachers$/.test(url)) return { data: [{ teacher_id: "t1" }, { teacher_id: "t2" }] };
  if (url === "support-contact") return { data: support };
  return Promise.reject(new Error(`unexpected ${url}`));
});
type Post = (url: string, body: Record<string, unknown>) => Promise<{ data: unknown }>;
const post = vi.fn<Post>(async (url, body) => {
  if (refusal) return Promise.reject({ isAxiosError: true, response: refusal });
  if (url === "admin/courses")
    return { data: { ...course(), ...body, id: "c9", name_ar: "سورة الملك", name_en: "Surah Al-Mulk", academic_year: String(body.academic_year), state: "draft", published_at: null } };
  if (url.endsWith("/clone"))
    return {
      data: {
        ...course(),
        ...body,
        id: "c9",
        name_ar: "سورة الملك",
        name_en: "Surah Al-Mulk",
        academic_year: String(body.academic_year),
        state: "draft",
        published_at: null,
        drafts: 4,
        skipped: [{ room_id: "r7", room_name: "حلقة الاثنين", teacher_id: "t9", teacher_name: "Mona", reason: "teacher_not_teaching" }],
        needs_place: [],
      },
    };
  if (url.endsWith("/publish")) {
    if (publishFails) return Promise.reject({ isAxiosError: true, response: { status: 500, data: {} } });
    return { data: { ...course(), id: "c9", state: "preparing" } };
  }
  if (url.endsWith("/invitations")) return { data: { sent: 2, skipped_recent: 0, skipped_has_series: 0 } };
  return Promise.reject(new Error(`unexpected post ${url}`));
});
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

import { CourseSetupPage } from "./CourseSetupPage";

function renderWizard(path = "/admin/courses/setup") {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[path]}>
        <Routes>
          <Route path="/admin/courses/setup" element={<CourseSetupPage />} />
          <Route path="/admin/courses" element={<p>courses page</p>} />
          <Route path="/admin/courses/:id" element={<p>course page</p>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const head = () => screen.getByTestId("setup-head");
const nextButton = () => screen.getByTestId("setup-next");
const next = () => fireEvent.click(nextButton());

function pickSurah(n: number, query: string) {
  const group = screen.getByRole("group", { name: "courses.setup.surah.choose" });
  fireEvent.click(within(group).getByRole("button", { expanded: false }));
  fireEvent.change(within(group).getByRole("searchbox"), { target: { value: query } });
  fireEvent.click(within(group).getByRole("option", { name: new RegExp(`^${n}\\.`) }));
}

function fillDates() {
  fireEvent.change(screen.getByLabelText("courses.fields.registrationOpens"), { target: { value: "2027-08-01T08:00" } });
  fireEvent.change(screen.getByLabelText("courses.fields.registrationCloses"), { target: { value: "2027-08-15T23:59" } });
  fireEvent.change(screen.getByLabelText("courses.fields.teachingFrom"), { target: { value: "2027-09-01" } });
  fireEvent.change(screen.getByLabelText("courses.fields.teachingTo"), { target: { value: "2027-12-31" } });
}

const postsTo = (pattern: RegExp) => post.mock.calls.filter(([u]) => pattern.test(u));

beforeEach(() => {
  window.sessionStorage.clear();
  get.mockClear();
  post.mockClear();
  years = [];
  courses = [];
  parallel = false;
  publishFails = false;
  refusal = null;
  support = { whatsapp: null, email: null };
});

describe("the wizard under one مقرر a year: fresh", () => {
  it("a new year, the سورة, the dates and the defaults, then create and publish", async () => {
    renderWizard();
    expect(await screen.findByTestId("setup-head")).toHaveTextContent("courses.setup.step ١ | ٥ | courses.setup.steps.year");
    expect(screen.getByRole("heading", { name: "courses.setup.title" })).toBeInTheDocument();
    // Step 1: no year yet → its check.
    next();
    expect(screen.getByTestId("step-error")).toHaveTextContent("courses.setup.year.required");
    fireEvent.click(screen.getByTestId("new-year-open"));
    fireEvent.change(screen.getByTestId("new-year-name"), { target: { value: "1449" } });
    fireEvent.click(screen.getByTestId("new-year-next"));
    fireEvent.click(screen.getByTestId("new-year-create"));
    // Nothing is written before step 5: the year is a name for now.
    expect(post).not.toHaveBeenCalled();
    expect(screen.getByTestId("setup-year-new")).toHaveTextContent("courses.setup.year.newPending 1449");
    expect(screen.queryByTestId("start-last")).toBeNull();
    expect(within(screen.getByTestId("start-fresh")).getByRole("radio")).toBeChecked();
    next();

    // Step 2: no default, she must choose.
    expect(head()).toHaveTextContent("courses.setup.step ٢ | ٥ | courses.setup.steps.surah");
    next();
    expect(screen.getByTestId("step-error")).toHaveTextContent("courses.errors.surah_required");
    pickSurah(67, "الملك");
    expect(screen.getByTestId("surah-line")).toHaveTextContent("courses.fields.surahLine الملك | ٣٠");
    expect(screen.getByTestId("surah-will-show")).toHaveTextContent("courses.fields.willShow courses.courseTitle سورة الملك");
    expect(screen.queryByTestId("custom-name")).toBeNull();
    expect(screen.queryByTestId("setup-description-en")).toBeNull();
    next();

    // Step 3: empty dates; the checks in plain words.
    expect(screen.getByLabelText("courses.fields.registrationOpens")).toHaveValue("");
    next();
    expect(screen.getByTestId("step-error")).toHaveTextContent("courses.setup.calendar.missing");
    fillDates();
    fireEvent.change(screen.getByLabelText("courses.fields.registrationCloses"), { target: { value: "2027-07-01T08:00" } });
    next();
    expect(screen.getByTestId("step-error")).toHaveTextContent("courses.errors.registration_order");
    fireEvent.change(screen.getByLabelText("courses.fields.registrationCloses"), { target: { value: "2027-08-15T23:59" } });
    expect(screen.getByTestId("last-day-to-add")).toHaveTextContent("courses.setup.calendar.lastDayToAdd");
    next();

    // Step 4: the server's defaults.
    expect(screen.getByTestId("values-origin")).toHaveTextContent("courses.setup.values.defaults");
    expect(screen.getByTestId("value-default_capacity")).toHaveValue(15);
    expect(screen.getByTestId("value-default_duration_minutes")).toHaveValue(60);
    expect(screen.getByTestId("value-meet_min_presence_percent")).toHaveValue(50);
    expect(screen.getByTestId("value-late_after_minutes")).toHaveValue(10);
    expect(screen.getByTestId("value-attendance_reminder_after_minutes")).toHaveValue(60);
    expect(screen.getByTestId("value-attendance_notice_hour")).toHaveValue(8);
    expect(screen.getByTestId("value-teacher_attendance_edit_days")).toHaveValue(7);
    expect(screen.getByTestId("value-attendance_certificate_percent")).toHaveValue(75);
    expect(screen.queryByLabelText("courses.fields.sortOrder")).toBeNull();
    expect(screen.queryByTestId("copy-series")).toBeNull();
    fireEvent.change(screen.getByTestId("value-attendance_certificate_percent"), { target: { value: "101" } });
    next();
    expect(screen.getByTestId("step-error")).toHaveTextContent("courses.setup.values.invalid courses.fields.certificatePercent | 0 | 100");
    fireEvent.change(screen.getByTestId("value-attendance_certificate_percent"), { target: { value: "75" } });
    next();

    // Step 5: a summary per step, then create and publish.
    expect(head()).toHaveTextContent("courses.setup.step ٥ | ٥ | courses.setup.steps.review");
    for (const s of [1, 2, 3, 4]) expect(screen.getByTestId(`review-${s}`)).toBeInTheDocument();
    expect(screen.getByTestId("review-start")).toHaveTextContent("courses.setup.year.fresh");
    expect(screen.getByTestId("after-publish")).toHaveTextContent("courses.setup.review.afterPublish");
    fireEvent.click(screen.getByTestId("setup-publish"));
    await waitFor(() => expect(postsTo(/publish$/)).toHaveLength(1));
    const [url, body] = post.mock.calls[0]!;
    expect(url).toBe("admin/courses");
    expect(body).toEqual({
      surah: 67,
      academic_year: "1449",
      timezone: "Asia/Muscat",
      // 08:00 Muscat (UTC+4), not 08:00 Paris.
      registration_opens_at: "2027-08-01T04:00:00.000Z",
      registration_closes_at: "2027-08-15T19:59:00.000Z",
      teaching_starts_on: "2027-09-01",
      teaching_ends_on: "2027-12-31",
      breaks: [],
      default_capacity: 15,
      default_duration_minutes: 60,
      late_after_minutes: 10,
      attendance_reminder_after_minutes: 60,
      attendance_notice_hour: 8,
      teacher_attendance_edit_days: 7,
      attendance_certificate_percent: 75,
      meet_min_presence_percent: 50,
      description_ar: null,
      description_en: null,
    });
    expect(post.mock.calls[1]![0]).toBe("admin/courses/c9/publish");

    // «ما التالي».
    expect(await screen.findByTestId("done-status")).toHaveTextContent("courses.setup.done.published courses.courseTitle سورة الملك | 1449");
    expect(window.sessionStorage.getItem(SETUP_STORAGE_KEY)).toBeNull();
    const invite = await screen.findByRole("button", { name: "courses.setup.done.invite 2" });
    expect(postsTo(/invitations$/)).toHaveLength(0);
    fireEvent.click(invite);
    await waitFor(() => expect(postsTo(/invitations$/)).toHaveLength(1));
    expect(postsTo(/invitations$/)[0]![1]).toEqual({ only_without_series: false });
    expect(screen.getByRole("link", { name: "courses.setup.done.follow" })).toHaveAttribute("href", "/supervision/series");
    expect(screen.getByTestId("done-registration")).toHaveTextContent("courses.setup.done.registration");
    expect(screen.getByTestId("done-open")).toHaveAttribute("href", "/admin/courses/c9");
    expect(screen.queryByTestId("done-copy")).toBeNull();
  });

  it("suggests the next year's name from the last one", async () => {
    years = [{ id: "y2", name: "١٤٤٨", courses_count: 0, series_count: 0, enrolled_count: 0, created_at: "" }];
    renderWizard();
    fireEvent.click(await screen.findByTestId("new-year-open"));
    expect(screen.getByTestId("new-year-name")).toHaveValue("١٤٤٩");
  });
});

describe("the wizard under one مقرر a year: from last year", () => {
  beforeEach(() => {
    years = [
      { id: "y2", name: "1448", courses_count: 0, series_count: 0, enrolled_count: 0, created_at: "" },
      { id: "y1", name: "1447", courses_count: 1, series_count: 3, enrolled_count: 20, created_at: "" },
    ];
    courses = [course()];
  });

  it("fills the dates moved 52 weeks, the breaks and the numbers; the clone carries the سورة; a draft is not published", async () => {
    renderWizard();
    fireEvent.click(within((await screen.findAllByTestId("setup-year"))[0]!).getByRole("radio"));
    const last = screen.getByTestId("start-last");
    expect(last).toHaveTextContent("courses.setup.year.fromLast courses.courseTitle سورة مريم | 1447");
    expect(within(last).getByRole("radio")).toBeChecked();
    next();
    // Step 2: last year's سورة beside the choice. AF-052 (fix 2): the سورة
    // after last year's (مريم 19 → طه 20) is suggested until she picks.
    expect(screen.getByTestId("last-year-surah")).toHaveTextContent("courses.setup.surah.lastYear مريم");
    expect(screen.getByTestId("surah-line")).toHaveTextContent("طه");
    expect(screen.getByTestId("suggested-surah")).toHaveTextContent("courses.setup.surah.suggested طه | مريم");
    pickSurah(67, "ملك");
    expect(screen.queryByTestId("suggested-surah")).toBeNull();
    next();
    // Step 3: every date and break moved 52 weeks.
    expect(screen.getByTestId("dates-moved")).toBeInTheDocument();
    expect(screen.getByLabelText("courses.fields.registrationOpens")).toHaveValue("2027-01-19T08:00");
    expect(screen.getByLabelText("courses.fields.registrationCloses")).toHaveValue("2027-01-29T23:59");
    expect(screen.getByLabelText("courses.fields.teachingFrom")).toHaveValue("2027-01-31");
    expect(screen.getByLabelText("courses.fields.teachingTo")).toHaveValue("2027-04-29");
    expect(screen.getByLabelText("courses.fields.breakFrom")).toHaveValue("2027-03-09");
    expect(screen.getByLabelText("courses.fields.breakTo")).toHaveValue("2027-03-15");
    next();
    // Step 4: last year's values, marked; the copy of series ticked.
    expect(screen.getByTestId("values-origin")).toHaveTextContent("courses.setup.values.copied");
    expect(screen.getByTestId("value-default_capacity")).toHaveValue(20);
    expect(screen.getByTestId("value-late_after_minutes")).toHaveValue(12);
    expect(screen.getByTestId("value-attendance_certificate_percent")).toHaveValue(80);
    expect(within(screen.getByTestId("copy-series")).getByRole("checkbox")).toBeChecked();
    next();
    expect(screen.getByTestId("review-start")).toHaveTextContent("courses.setup.year.fromLast");
    fireEvent.click(screen.getByTestId("setup-draft"));
    expect(await screen.findByTestId("done-status")).toHaveTextContent("courses.setup.done.draft");
    expect(post).toHaveBeenCalledTimes(1);
    const [url, body] = post.mock.calls[0]!;
    expect(url).toBe("admin/courses/c47/clone");
    expect(body).toMatchObject({
      surah: 67,
      academic_year_id: "y2",
      academic_year: "1448",
      timezone: "Asia/Muscat",
      registration_opens_at: "2027-01-19T04:00:00.000Z",
      teaching_starts_on: "2027-01-31",
      teaching_ends_on: "2027-04-29",
      breaks: [{ starts_on: "2027-03-09", ends_on: "2027-03-15", label: "إجازة" }],
      default_capacity: 20,
      default_duration_minutes: 45,
      late_after_minutes: 12,
      attendance_reminder_after_minutes: 45,
      attendance_notice_hour: 9,
      teacher_attendance_edit_days: 5,
      attendance_certificate_percent: 80,
      meet_min_presence_percent: 60,
      copy_series: true,
      description_ar: null,
    });
    expect(body).not.toHaveProperty("name_ar");
    // Not published: the launch e-mail waits; what the copy skipped is listed.
    expect(screen.getByTestId("done-invite")).toHaveTextContent("courses.invite.publishFirst");
    expect(screen.getByTestId("done-copy")).toHaveTextContent("courses.setup.done.drafts 4");
    expect(screen.getByTestId("done-copy")).toHaveTextContent("Mona");
  });

  it("registration must open after last year's مقرر has ended, said in plain words", async () => {
    courses = [course({ state: "running", teaching_ends_on: "2027-02-10" })];
    renderWizard();
    fireEvent.click(within((await screen.findAllByTestId("setup-year"))[0]!).getByRole("radio"));
    fireEvent.click(within(screen.getByTestId("start-fresh")).getByRole("radio"));
    next();
    pickSurah(67, "67");
    next();
    expect(screen.getByTestId("last-still-runs")).toHaveTextContent("courses.setup.calendar.lastStillRuns 1447");
    fireEvent.change(screen.getByLabelText("courses.fields.registrationOpens"), { target: { value: "2027-02-01T08:00" } });
    fireEvent.change(screen.getByLabelText("courses.fields.registrationCloses"), { target: { value: "2027-02-20T08:00" } });
    fireEvent.change(screen.getByLabelText("courses.fields.teachingFrom"), { target: { value: "2027-03-01" } });
    fireEvent.change(screen.getByLabelText("courses.fields.teachingTo"), { target: { value: "2027-06-30" } });
    next();
    expect(screen.getByTestId("step-error")).toHaveTextContent("courses.setup.calendar.afterLast 1447");
    fireEvent.change(screen.getByLabelText("courses.fields.registrationOpens"), { target: { value: "2027-02-11T00:00" } });
    next();
    expect(head()).toHaveTextContent("courses.setup.steps.values");
  });

  it("«نسخ إلى سنة جديدة» opens the wizard with that مقرر as last year's", async () => {
    courses = [course(), course({ id: "c46", name_ar: "سورة الكهف", surah: 18, teaching_starts_on: "2025-02-01" })];
    renderWizard("/admin/courses/setup?from=c46");
    fireEvent.click(within((await screen.findAllByTestId("setup-year"))[0]!).getByRole("radio"));
    expect(screen.getByTestId("start-last")).toHaveTextContent("سورة الكهف");
  });
});

describe("the wizard: stops, refusals and failures", () => {
  beforeEach(() => {
    years = [
      { id: "y2", name: "1448", courses_count: 1, series_count: 0, enrolled_count: 0, created_at: "" },
      { id: "y1", name: "1447", courses_count: 1, series_count: 0, enrolled_count: 0, created_at: "" },
    ];
    courses = [course(), course({ id: "c48", name_ar: "سورة الملك", surah: 67, academic_year: "1448", academic_year_id: "y2", state: "preparing" })];
  });

  it("a year that has its مقرر stops at step 1 with «فتح المقرر»", async () => {
    renderWizard();
    fireEvent.click(within((await screen.findAllByTestId("setup-year"))[0]!).getByRole("radio"));
    const stop = screen.getByTestId("year-has-course");
    expect(stop).toHaveTextContent("courses.setup.year.hasCourse courses.courseTitle سورة الملك");
    expect(within(stop).getByRole("link", { name: "courses.setup.year.openCourse" })).toHaveAttribute("href", "/admin/courses/c48");
    expect(nextButton()).toBeDisabled();
    expect(screen.queryByTestId("setup-start")).toBeNull();
  });

  it("the stop follows the setting: one with an older year of two مقررات (AF-046 layout) still stops", async () => {
    courses = [
      ...courses,
      course({ id: "c46a", academic_year: "1446", academic_year_id: "y0", state: "finished" }),
      course({ id: "c46b", academic_year: "1446", academic_year_id: "y0", state: "finished" }),
    ];
    years = [...years, { id: "y0", name: "1446", courses_count: 2, series_count: 0, enrolled_count: 0, created_at: "" }];
    renderWizard();
    const [y2] = await screen.findAllByTestId("setup-year");
    // The layout is AF-046's (titled «إعداد مقرر», the year lists its مقررات)…
    expect(screen.getByRole("heading", { name: "courses.setup.titleSeveral" })).toBeInTheDocument();
    fireEvent.click(within(y2!).getByRole("radio"));
    // …but the server's rule is on: the year that has its مقرر stops, no same-year copy.
    expect(screen.getByTestId("year-has-course")).toBeInTheDocument();
    expect(screen.queryByTestId("start-same")).toBeNull();
    expect(nextButton()).toBeDisabled();
  });

  it("a server refusal goes back to its step in words (year_has_course → 1, course_overlap → 3)", async () => {
    courses = [course()];
    years = [{ id: "y3", name: "1449", courses_count: 0, series_count: 0, enrolled_count: 0, created_at: "" }, ...years];
    renderWizard();
    fireEvent.click(within((await screen.findAllByTestId("setup-year"))[0]!).getByRole("radio"));
    fireEvent.click(within(screen.getByTestId("start-fresh")).getByRole("radio"));
    next();
    pickSurah(67, "67");
    next();
    fillDates();
    next();
    next();
    refusal = { status: 409, data: { error: "year_has_course", code: "year_has_course", course_id: "cX", course_name: "سورة النور" } };
    fireEvent.click(screen.getByTestId("setup-publish"));
    expect(await screen.findByTestId("step-error")).toHaveTextContent("courses.setup.year.hasCourse سورة النور");
    expect(head()).toHaveTextContent("courses.setup.steps.year");
    next();
    next();
    next();
    next();
    refusal = { status: 409, data: { error: "course_overlap", code: "course_overlap", course_id: "c47" } };
    fireEvent.click(screen.getByTestId("setup-publish"));
    expect(await screen.findByTestId("step-error")).toHaveTextContent("courses.setup.calendar.afterLast 1447");
    expect(head()).toHaveTextContent("courses.setup.steps.calendar");
    expect(postsTo(/publish$/)).toHaveLength(0);
  });

  it("a failed publish leaves the draft and offers «نشر» again", async () => {
    courses = [course()];
    years = [{ id: "y3", name: "1449", courses_count: 0, series_count: 0, enrolled_count: 0, created_at: "" }, ...years];
    publishFails = true;
    renderWizard();
    fireEvent.click(within((await screen.findAllByTestId("setup-year"))[0]!).getByRole("radio"));
    fireEvent.click(within(screen.getByTestId("start-fresh")).getByRole("radio"));
    next();
    pickSurah(67, "67");
    next();
    fillDates();
    next();
    next();
    fireEvent.click(screen.getByTestId("setup-publish"));
    const failed = await screen.findByTestId("publish-failed");
    expect(failed).toHaveTextContent("courses.setup.done.publishFailed");
    expect(screen.getByTestId("done-invite")).toHaveTextContent("courses.invite.publishFirst");
    // The مقرر exists: a refresh must not make it again.
    expect(window.sessionStorage.getItem(SETUP_STORAGE_KEY)).toBeNull();
    publishFails = false;
    fireEvent.click(within(failed).getByTestId("publish-again"));
    expect(await screen.findByTestId("done-status")).toHaveTextContent("courses.setup.done.published");
    expect(postsTo(/^admin\/courses$/)).toHaveLength(1);
    expect(postsTo(/publish$/)).toHaveLength(2);
  });

  it("the typed values survive a refresh; «إلغاء الإعداد» clears them", async () => {
    courses = [course()];
    years = [{ id: "y3", name: "1449", courses_count: 0, series_count: 0, enrolled_count: 0, created_at: "" }, ...years];
    renderWizard();
    fireEvent.click(within((await screen.findAllByTestId("setup-year"))[0]!).getByRole("radio"));
    next();
    pickSurah(36, "يس");
    fireEvent.click(screen.getByText("courses.setup.surah.description", { selector: "summary" }));
    fireEvent.change(screen.getByTestId("setup-description"), { target: { value: "سورة يس كاملة" } });
    next();
    fireEvent.change(screen.getByLabelText("courses.fields.teachingTo"), { target: { value: "2027-05-05" } });
    cleanup();

    renderWizard();
    expect(await screen.findByTestId("setup-head")).toHaveTextContent("courses.setup.steps.calendar");
    expect(screen.getByLabelText("courses.fields.teachingTo")).toHaveValue("2027-05-05");
    expect(screen.getByLabelText("courses.fields.registrationOpens")).toHaveValue("2027-01-19T08:00");
    fireEvent.click(screen.getByRole("button", { name: "courses.setup.back" }));
    expect(screen.getByTestId("surah-line")).toHaveTextContent("يس");
    expect(screen.getByTestId("setup-description")).toHaveValue("سورة يس كاملة");

    vi.spyOn(window, "confirm").mockReturnValueOnce(true);
    fireEvent.click(screen.getByRole("button", { name: "courses.setup.cancel" }));
    expect(await screen.findByText("courses page")).toBeInTheDocument();
    expect(window.sessionStorage.getItem(SETUP_STORAGE_KEY)).toBeNull();
  });
});

describe("the wizard under several مقررات (D25, plan 4.5)", () => {
  beforeEach(() => {
    parallel = true;
    years = [
      { id: "y2", name: "1448", courses_count: 1, series_count: 0, enrolled_count: 0, created_at: "" },
      { id: "y1", name: "1447", courses_count: 1, series_count: 0, enrolled_count: 0, created_at: "" },
    ];
    courses = [
      course(),
      course({
        id: "c48",
        name_ar: "سورة الملك",
        surah: 67,
        academic_year: "1448",
        academic_year_id: "y2",
        state: "preparing",
        registration_opens_at: "2027-01-19T04:00:00Z",
        registration_closes_at: "2027-01-29T19:59:00Z",
        teaching_starts_on: "2027-01-31",
        teaching_ends_on: "2027-04-29",
        breaks: [],
      }),
    ];
  });

  it("titled «إعداد مقرر»; a year with مقررات is accepted and listed; the extra fields; a same-year copy", async () => {
    renderWizard();
    const [y2] = await screen.findAllByTestId("setup-year");
    expect(screen.getByRole("heading", { name: "courses.setup.titleSeveral" })).toBeInTheDocument();
    expect(y2).toHaveTextContent("courses.setup.several.inYear courses.courseTitle سورة الملك");
    fireEvent.click(within(y2!).getByRole("radio"));
    expect(screen.queryByTestId("year-has-course")).toBeNull();
    expect(screen.getByTestId("start-last")).toBeInTheDocument();
    fireEvent.click(within(screen.getByTestId("start-same")).getByRole("radio"));
    next();
    // Step 2: the same سورة in the year is pointed out; a custom name.
    pickSurah(67, "67");
    expect(screen.getByTestId("same-surah")).toHaveTextContent("courses.setup.several.sameSurah الملك");
    fireEvent.change(screen.getByTestId("custom-name"), { target: { value: "مقرر الملك للمتقدمات" } });
    expect(screen.getByTestId("setup-description-en")).toBeInTheDocument();
    next();
    // Step 3: the same dates as that مقرر (no move).
    expect(screen.getByLabelText("courses.fields.registrationOpens")).toHaveValue("2027-01-19T08:00");
    expect(screen.queryByTestId("dates-moved")).toBeNull();
    next();
    // Step 4: «ترتيب العرض»; no copy of series.
    expect(screen.getByTestId("values-origin")).toHaveTextContent("courses.setup.values.copiedSameYear");
    fireEvent.change(screen.getByLabelText(/courses.fields.sortOrder/), { target: { value: "2" } });
    expect(screen.queryByTestId("copy-series")).toBeNull();
    next();
    fireEvent.click(screen.getByTestId("setup-publish"));
    await waitFor(() => expect(postsTo(/publish$/)).toHaveLength(1));
    const [url, body] = post.mock.calls[0]!;
    expect(url).toBe("admin/courses/c48/clone");
    expect(body).toMatchObject({ surah: 67, name_ar: "مقرر الملك للمتقدمات", academic_year_id: "y2", sort_order: 2, copy_series: false });
  });
});

describe("the bottom bar and the support button (AF-049 fix 1, F1)", () => {
  it("leaves room on the inline-end side for the support button while it shows", async () => {
    support = { whatsapp: "96890000000", email: null };
    renderWizard();
    await screen.findByTestId("setup-head");
    const bar = screen.getByTestId("setup-bar");
    await waitFor(() => expect(bar).toHaveClass("pe-[4.5rem]"));
    expect(bar).toHaveClass("xl:pe-1", "px-1", "sticky", "bottom-0");
    // «التالي» is the bar's last button, on the button's side in both directions.
    expect(bar.lastElementChild).toBe(nextButton());
  });

  it("keeps the bar as it was when there is no support button", async () => {
    renderWizard();
    await screen.findByTestId("setup-head");
    await waitFor(() => expect(get).toHaveBeenCalledWith("support-contact"));
    const bar = screen.getByTestId("setup-bar");
    expect(bar).toHaveClass("px-1");
    expect(bar).not.toHaveClass("pe-[4.5rem]");
  });
});

describe("the سورة picker's placeholder (AF-049 fix 1, F2)", () => {
  it("shows «اختاري السورة» in the empty picker at step 2", async () => {
    years = [{ id: "y2", name: "1449", courses_count: 0, series_count: 0, enrolled_count: 0, created_at: "" }];
    renderWizard();
    await screen.findByTestId("setup-head");
    fireEvent.click(within(screen.getAllByTestId("setup-year")[0]!).getByRole("radio"));
    next();
    expect(head()).toHaveTextContent("courses.setup.steps.surah");
    const group = screen.getByRole("group", { name: "courses.setup.surah.choose" });
    expect(within(group).getByRole("button", { expanded: false })).toHaveTextContent("courses.fields.surahPlaceholder");
    pickSurah(67, "الملك");
    expect(within(group).getByRole("button", { expanded: false })).not.toHaveTextContent("courses.fields.surahPlaceholder");
  });
});
