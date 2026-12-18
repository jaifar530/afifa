// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-052 fix 2: «إعداد العام القادم» suggests next year's سورة: the one after
// last year's in مصحف order (الملك 67 → القلم 68), only from last year's
// مقرر, never after 114, never over a سورة she picked or one restored from
// the stored draft, with a line under the picker while it is untouched. The
// review step shows the suggested سورة.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { AcademicYear, Course } from "../../data/courses";
import { SETUP_STORAGE_KEY, emptyDraft } from "../../components/courses/setup/setupState";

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

const y1448 = { id: "y2", name: "1448", courses_count: 0, series_count: 0, enrolled_count: 0, created_at: "" };
const y1447 = { id: "y1", name: "1447", courses_count: 1, series_count: 0, enrolled_count: 0, created_at: "" };
const mulk = () => course({ id: "c47", name_ar: "سورة الملك", name_en: "Surah Al-Mulk", surah: 67, ayahs_total: 30 });

async function toStep2(path = "/admin/courses/setup") {
  renderWizard(path);
  fireEvent.click(within((await screen.findAllByTestId("setup-year"))[0]!).getByRole("radio"));
  next();
  expect(head()).toHaveTextContent("courses.setup.steps.surah");
}

describe("the wizard suggests the سورة after last year's (AF-052 fix 2)", () => {
  beforeEach(() => {
    years = [y1448, y1447];
    courses = [mulk()];
  });

  it("from «إعداد العام القادم» (?from=): القلم after الملك, with the line; the review and the clone carry it", async () => {
    await toStep2("/admin/courses/setup?from=c47");
    expect(screen.getByTestId("surah-line")).toHaveTextContent("القلم");
    expect(screen.getByTestId("last-year-surah")).toHaveTextContent("courses.setup.surah.lastYear الملك");
    expect(screen.getByTestId("suggested-surah")).toHaveTextContent("courses.setup.surah.suggested القلم | الملك");
    next();
    next();
    next();
    expect(head()).toHaveTextContent("courses.setup.steps.review");
    expect(screen.getByTestId("setup-step-5")).toHaveTextContent("القلم");
    fireEvent.click(screen.getByTestId("setup-draft"));
    await screen.findByTestId("done-status");
    expect(post.mock.calls[0]![0]).toBe("admin/courses/c47/clone");
    expect(post.mock.calls[0]![1]).toMatchObject({ surah: 68 });
  });

  it("from «البدء من» last year's مقرر (no ?from=) too", async () => {
    await toStep2();
    expect(screen.getByTestId("surah-line")).toHaveTextContent("القلم");
    expect(screen.getByTestId("suggested-surah")).toBeInTheDocument();
  });

  it("no suggestion after الناس (114), from a fresh set-up, or from a مقرر with no سورة", async () => {
    courses = [course({ id: "c47", name_ar: "سورة الناس", surah: 114, ayahs_total: 6 })];
    await toStep2("/admin/courses/setup?from=c47");
    expect(screen.getByTestId("last-year-surah")).toHaveTextContent("الناس");
    expect(screen.queryByTestId("surah-line")).toBeNull();
    expect(screen.queryByTestId("suggested-surah")).toBeNull();
    cleanup();
    window.sessionStorage.clear();

    courses = [mulk()];
    renderWizard();
    fireEvent.click(within((await screen.findAllByTestId("setup-year"))[0]!).getByRole("radio"));
    fireEvent.click(within(screen.getByTestId("start-fresh")).getByRole("radio"));
    next();
    expect(screen.queryByTestId("surah-line")).toBeNull();
    expect(screen.queryByTestId("suggested-surah")).toBeNull();
    cleanup();
    window.sessionStorage.clear();

    courses = [course({ id: "c47", name_ar: "مقرر الربيع", surah: null, ayahs_total: null })];
    await toStep2();
    expect(screen.queryByTestId("surah-line")).toBeNull();
    expect(screen.queryByTestId("suggested-surah")).toBeNull();
  });

  it("her pick wins: the line goes, and going back to step 1 and on keeps her سورة", async () => {
    await toStep2();
    pickSurah(36, "يس");
    expect(screen.getByTestId("surah-line")).toHaveTextContent("يس");
    expect(screen.queryByTestId("suggested-surah")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "courses.setup.back" }));
    next();
    expect(screen.getByTestId("surah-line")).toHaveTextContent("يس");
    expect(screen.queryByTestId("suggested-surah")).toBeNull();
  });

  it("an untouched suggestion goes when she switches to a fresh set-up", async () => {
    await toStep2();
    expect(screen.getByTestId("surah-line")).toHaveTextContent("القلم");
    fireEvent.click(screen.getByRole("button", { name: "courses.setup.back" }));
    fireEvent.click(within(screen.getByTestId("start-fresh")).getByRole("radio"));
    next();
    expect(screen.queryByTestId("surah-line")).toBeNull();
    expect(screen.queryByTestId("suggested-surah")).toBeNull();
  });

  it("a سورة restored from the stored draft is never replaced", async () => {
    // A draft stored at step 1 with a سورة she had picked before (e.g. went back).
    window.sessionStorage.setItem(
      SETUP_STORAGE_KEY,
      JSON.stringify({ ...emptyDraft("c47"), yearId: "y2", start: "last", sourceId: "c47", surah: 36 }),
    );
    renderWizard("/admin/courses/setup?from=c47");
    expect(await screen.findByTestId("setup-head")).toHaveTextContent("courses.setup.steps.year");
    next();
    expect(screen.getByTestId("surah-line")).toHaveTextContent("يس");
    expect(screen.queryByTestId("suggested-surah")).toBeNull();
  });

  it("a refresh at step 2 keeps the untouched suggestion and its line", async () => {
    await toStep2("/admin/courses/setup?from=c47");
    expect(screen.getByTestId("suggested-surah")).toBeInTheDocument();
    cleanup();
    renderWizard("/admin/courses/setup?from=c47");
    expect(await screen.findByTestId("setup-head")).toHaveTextContent("courses.setup.steps.surah");
    expect(screen.getByTestId("surah-line")).toHaveTextContent("القلم");
    expect(screen.getByTestId("suggested-surah")).toBeInTheDocument();
  });
});
