// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-065 phase 2 on the website.
// - The home of a مشرفة المنصة gets «إدارة المنصة», «حلقاتي» and «أميراتي» at the
//   top: an area only when she has groups or أميرات, her choice remembered on
//   the device, and each area asks for hers only. Nothing changes for the
//   admin, or for one who neither teaches nor supervises.
// - «أميراتي» in her menu, narrowed to hers.
// - The admin sees who may take أميرات (the role beside a مشرفة المنصة), what
//   else a user does (two badges), and is asked about her أميرات only when
//   the new role supervises nobody.

import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { GuidanceFacts } from "../data/guidance";
import type { SessionPublic, User } from "../types";
import { useAuthStore } from "../stores/authStore";
import { platformStaff, superAdmin } from "../test/af031Users";
import { course, emptyFacts, zeroScope, zeroTeaching } from "../test/guidanceFixture";
import ar from "../i18n/locales/ar.json";
import en from "../i18n/locales/en.json";
import fr from "../i18n/locales/fr.json";

type Reply = { data: unknown };
type Opts = { params?: Record<string, unknown> } | undefined;

const STAFF = platformStaff().id;
const card = (id: string, name: string) => ({
  id,
  name,
  full_name: name,
  email: `${id}@example.com`,
  phone: null,
  country_code: null,
  qiraat_taught: [],
  last_seen_at: null,
  calendar_connected: false,
  supervisor: null,
  rooms_count: 1,
  students_count: 3,
  pending_count: 0,
  sessions_held_30d: 0,
  sessions_cancelled_30d: 0,
  attendance_rate_30d: null,
  last_session_at: null,
  next_session_at: null,
});
const HERS = [card("t-1", "أميرة من أميراتها")];
const ALL = [...HERS, card("t-9", "أميرة أخرى")];
const ROOMS = [{ id: "r-own", name: "حلقات المشرفة", teacher_id: STAFF, is_active: true, enrolled_count: 2 }];

let facts: GuidanceFacts | undefined;
let openAttendance: unknown[] = [];
let live: SessionPublic[] = [];
let board: unknown = { supervisors: [], unassigned: [] };
let userPage: unknown = null;
let usersList: unknown[] = [];

const get = vi.fn<(url: string, opts?: Opts) => Promise<Reply>>(async (url, opts) => {
  const params = opts?.params ?? {};
  if (url === "rooms") return { data: { items: params.mine ? ROOMS : [...ROOMS, { ...ROOMS[0], id: "r-9", name: "Not hers" }], total: 1 } };
  if (url === "sessions/upcoming") return { data: [] };
  if (url === "me/teaching-reminders") return { data: { untitled: [], open_attendance: openAttendance } };
  if (url === "supervision/teachers") {
    const teachers = params.supervisor_id ? HERS : ALL;
    return { data: { teachers, totals: { teachers: teachers.length, rooms: 1, students: 3, pending: 0, sessions_week: 1 } } };
  }
  if (url === "admin/supervision") return { data: board };
  if (url === "users/stats") return { data: { total: 5, students: 1, teachers: 2, supervisors: 0, platform_staff: 1, admins: 1 } };
  if (url === "users") return { data: { items: usersList, total: usersList.length, limit: 20, offset: 0 } };
  if (userPage && url.startsWith("users/") && !url.endsWith("preferences")) return { data: userPage };
  return { data: [] };
});
const put = vi.fn<(url: string, body: unknown) => Promise<Reply>>(async () => ({ data: {} }));
vi.mock("../lib/api", () => ({
  api: {
    get: (url: string, opts?: Opts) => get(url, opts),
    put: (url: string, body: unknown) => put(url, body),
    post: vi.fn(async () => ({ data: {} })),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("../data/guidance", () => ({ useGuidance: () => ({ data: facts, isPending: false }) }));
vi.mock("../contexts/LiveSessionsContext", () => ({ useLiveSessions: () => ({ sessions: live }) }));
vi.mock("../components/home/YearCourseCard", () => ({ YearCourseCard: () => <div data-testid="year-card" /> }));
vi.mock("../components/home/WhatsNewStrip", () => ({ WhatsNewStrip: () => null }));
vi.mock("../components/sessions/UpcomingSessionsWidget", () => ({
  UpcomingSessionsWidget: () => <div data-testid="upcoming" />,
  sessionCountdownLabel: () => "soon",
}));
vi.mock("../components/help/VideoGuideButton", () => ({ VideoGuideButton: () => null }));
vi.mock("../components/users/UserNotificationsSection", () => ({ UserNotificationsSection: () => null }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && Object.keys(opts).length > 0 ? `${key} ${Object.values(opts).join(" | ")}` : key,
    i18n: { language: "ar", dir: () => "rtl" },
  }),
  initReactI18next: { type: "3rdParty", init: () => {} },
}));

import { HomePage } from "./HomePage";
import { SupervisionBoardPage } from "./admin/SupervisionBoardPage";
import { SupervisedTeachersPage } from "./supervision/SupervisedTeachersPage";
import { UsersPage } from "./users/UsersPage";
import { UserDetailPage } from "./users/UserDetailPage";
import { AppSidebar } from "../components/layout/AppSidebar";
import { RoleChangeModal } from "../components/users/RoleChangeModal";
import { TooltipProvider } from "../components/ui/tooltip";
import { SidebarProvider } from "../components/ui/sidebar";
import { workAreasOf } from "../lib/workAreas";
import { buildTeachingSteps } from "../lib/firstSteps";
import { ROLE_CHANGE_ERROR_KEYS } from "../components/users/UserFormModal";

const staffFacts = (rooms: number, assigned: number, over: Partial<GuidanceFacts> = {}) =>
  emptyFacts("platform_staff", {
    teaching: { ...zeroTeaching(), rooms },
    scope: { ...zeroScope(), teachers: 2, assigned_teachers: assigned, sessions: 4 },
    ...over,
  });

function draw(ui: React.ReactNode, at = "/") {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[at]}>
        <TooltipProvider>{ui}</TooltipProvider>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}
function signIn(user: User) {
  useAuthStore.setState({ user, isLoading: false });
  return user;
}
const tab = (name: string) => screen.getByRole("tab", { name: new RegExp(`home\\.workAreas\\.${name}`) });
/** Radix tabs change on mouse down. */
const press = (name: string) => fireEvent.mouseDown(tab(name), { button: 0 });
const paramsOf = (url: string) => get.mock.calls.filter(([u]) => u === url).map(([, o]) => o?.params ?? {});

function memoryStorage(): Storage {
  const m = new Map<string, string>();
  return {
    get length() {
      return m.size;
    },
    clear: () => m.clear(),
    getItem: (k) => m.get(k) ?? null,
    key: (i) => [...m.keys()][i] ?? null,
    removeItem: (k) => void m.delete(k),
    setItem: (k, v) => void m.set(k, String(v)),
  };
}

beforeAll(() => {
  Object.defineProperty(window, "matchMedia", {
    writable: true,
    value: (query: string) => ({
      matches: false,
      media: query,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      onchange: null,
      dispatchEvent: () => false,
    }),
  });
});
beforeEach(() => {
  vi.stubGlobal("localStorage", memoryStorage());
  facts = undefined;
  openAttendance = [];
  live = [];
  board = { supervisors: [], unassigned: [] };
  userPage = null;
  usersList = [];
  get.mockClear();
  put.mockClear();
});
afterEach(() => {
  cleanup();
  useAuthStore.setState({ user: null });
  vi.unstubAllGlobals();
});

describe("which work areas she has", () => {
  it("follows her groups and the أميرات assigned to her, for a مشرفة المنصة only", () => {
    const staff = platformStaff();
    expect(workAreasOf(staff, undefined)).toEqual(["platform"]);
    expect(workAreasOf(staff, staffFacts(0, 0))).toEqual(["platform"]);
    expect(workAreasOf(staff, staffFacts(1, 0))).toEqual(["platform", "teaching"]);
    expect(workAreasOf(staff, staffFacts(0, 1))).toEqual(["platform", "supervising"]);
    expect(workAreasOf(staff, staffFacts(2, 3))).toEqual(["platform", "teaching", "supervising"]);
    expect(workAreasOf(superAdmin(), staffFacts(2, 3))).toEqual(["platform"]);
    // An older server, or facts kept on the device before this release.
    const old = staffFacts(0, 0);
    delete old.scope!.assigned_teachers;
    expect(workAreasOf(staff, old)).toEqual(["platform"]);
  });
});

describe("the home of a مشرفة المنصة", () => {
  it("has no switch while she neither teaches nor supervises, and the admin never has one", async () => {
    signIn(platformStaff());
    facts = staffFacts(0, 0);
    draw(<HomePage />);
    expect(await screen.findByText("home.adminStatsTitle")).toBeInTheDocument();
    expect(screen.queryByTestId("work-areas")).toBeNull();
    cleanup();
    signIn(superAdmin());
    facts = staffFacts(2, 3);
    draw(<HomePage />);
    expect(await screen.findByText("home.adminStatsTitle")).toBeInTheDocument();
    expect(screen.queryByTestId("work-areas")).toBeNull();
  });

  it("opens on «إدارة المنصة»: the dashboard, without the block of her groups", async () => {
    signIn(platformStaff());
    facts = staffFacts(1, 1);
    draw(<HomePage />);
    expect(await screen.findByText("home.adminStatsTitle")).toBeInTheDocument();
    expect(screen.getAllByRole("tab").map((x) => x.textContent)).toEqual([
      "home.workAreas.platform",
      "home.workAreas.teaching",
      "home.workAreas.supervising",
    ]);
    expect(tab("platform")).toHaveAttribute("aria-selected", "true");
    expect(screen.queryByTestId("my-halaqat")).toBeNull();
    // The other areas ask for nothing until she opens them.
    expect(paramsOf("supervision/teachers")).toEqual([]);
  });

  it("«حلقاتي» shows her own groups only, and is remembered on the device", async () => {
    signIn(platformStaff());
    facts = staffFacts(1, 1);
    draw(<HomePage />);
    press("teaching");
    const block = await screen.findByTestId("my-halaqat");
    expect(block).toHaveTextContent("حلقات المشرفة");
    expect(block).not.toHaveTextContent("Not hers");
    expect(screen.queryByText("home.adminStatsTitle")).toBeNull();
    expect(paramsOf("rooms").every((p) => p.mine === true)).toBe(true);
    cleanup();

    draw(<HomePage />);
    expect(await screen.findByTestId("my-halaqat")).toBeInTheDocument();
    expect(tab("teaching")).toHaveAttribute("aria-selected", "true");
    cleanup();

    // Her last group archived: the remembered area is gone, the home is not.
    facts = staffFacts(0, 1);
    draw(<HomePage />);
    expect(await screen.findByText("home.adminStatsTitle")).toBeInTheDocument();
    expect(tab("platform")).toHaveAttribute("aria-selected", "true");
  });

  it("«أميراتي» asks for the أميرات assigned to her, and links to the same list", async () => {
    signIn(platformStaff());
    facts = staffFacts(0, 1);
    draw(<HomePage />);
    press("supervising");
    expect(await screen.findByText("أميرة من أميراتها")).toBeInTheDocument();
    expect(screen.queryByText("أميرة أخرى")).toBeNull();
    expect(paramsOf("supervision/teachers")).toEqual([{ supervisor_id: STAFF }]);
    expect(screen.getByRole("link", { name: "supervision.home.allTeachers" })).toHaveAttribute(
      "href",
      `/supervision/teachers?supervisor_id=${STAFF}`,
    );
  });

  it("each area shows its own running حلقات; the dashboard shows them all", async () => {
    const running = (id: string, teacher: string) =>
      ({
        id,
        room_id: `r-${id}`,
        room_name: `room ${id}`,
        room_timezone: "Asia/Muscat",
        teacher_id: teacher,
        title: null,
        scheduled_at: new Date().toISOString(),
        duration_minutes: 60,
        status: "in_progress",
      }) as unknown as SessionPublic;
    live = [running("mine", STAFF), running("hers", "t-1"), running("other", "t-9")];
    signIn(platformStaff());
    facts = staffFacts(1, 1);
    draw(<HomePage />);
    const shown = async () => within(await screen.findByTestId("live-now-card")).getAllByText(/^room /).map((x) => x.textContent);
    expect(await shown()).toEqual(["room mine", "room hers", "room other"]);
    press("teaching");
    await waitFor(async () => expect(await shown()).toEqual(["room mine"]));
    press("supervising");
    await waitFor(async () => expect(await shown()).toEqual(["room hers"]));
  });

  it("the number of sheets that wait is on «حلقاتي», from every area", async () => {
    openAttendance = [
      { session_id: "s1", room_id: "r-own", room_name: "x", title: null, sequence_no: 1, scheduled_at: "2027-01-01T10:00:00Z", timezone: "Asia/Muscat", age_minutes: 5, supervisor_told_at: null },
    ];
    signIn(platformStaff());
    facts = staffFacts(1, 0);
    draw(<HomePage />);
    expect(await screen.findByTestId("work-area-open-attendance")).toHaveTextContent("home.workAreas.openAttendance 1");
    expect(tab("platform")).toHaveAttribute("aria-selected", "true");
  });

  it("without the facts: the dashboard with the block of her groups, as in phase 1", async () => {
    signIn(platformStaff());
    draw(<HomePage />);
    expect(await screen.findByTestId("my-halaqat")).toBeInTheDocument();
    expect(screen.getByText("home.adminStatsTitle")).toBeInTheDocument();
    expect(screen.queryByTestId("work-areas")).toBeNull();
  });

  it("the أميرة's first steps are in «حلقاتي» only, for the مقرر of her groups", async () => {
    const own = course({ id: "c-own", academic_year_id: "y9" });
    const teaching = { ...zeroTeaching(), rooms: 1, series_confirmed: 1, series_offered: 1 };
    facts = staffFacts(1, 0, { open_courses: 2, course: course({ id: "c-first" }), teaching, teaching_course: own });
    const fmt = { day: (d: string) => d, instant: (i: string) => i };
    expect(buildTeachingSteps(facts, fmt)).toMatchObject({ yearKey: "y9", allDone: false });
    expect(buildTeachingSteps({ ...facts, teaching_course: null }, fmt)).toBeNull();

    signIn(platformStaff());
    draw(<HomePage />);
    expect(await screen.findByTestId("start-here")).toHaveTextContent("guidance.steps.staff.year.title");
    expect(screen.getByTestId("start-here")).not.toHaveTextContent("guidance.steps.teacher");
    press("teaching");
    await waitFor(() => expect(screen.getByTestId("start-here")).toHaveTextContent("guidance.steps.teacher.students.title"));
    // Folding it leaves her staff card as it is.
    fireEvent.click(screen.getByRole("button", { name: "guidance.card.hide" }));
    expect(screen.getByTestId("start-here").dataset.folded).toBe("true");
    press("platform");
    await waitFor(() => expect(screen.getByTestId("start-here")).toHaveTextContent("guidance.steps.staff.year.title"));
    expect(screen.getByTestId("start-here").dataset.folded).toBeUndefined();
  });
});

describe("«أميراتي» in the menu and its page", () => {
  const sidebar = (user: User, at = "/") =>
    draw(
      <SidebarProvider>
        <AppSidebar side="right" dir="rtl" user={user} showPendingDot={false} onLogout={() => {}} guidance={facts} />
      </SidebarProvider>,
      at,
    );

  it("is in her menu once أميرات are assigned to her, narrowed to hers", () => {
    facts = staffFacts(0, 1);
    sidebar(platformStaff(), `/supervision/teachers?supervisor_id=${STAFF}`);
    const link = screen.getByRole("link", { name: "nav.myTeachers" });
    expect(link).toHaveAttribute("href", `/supervision/teachers?supervisor_id=${STAFF}`);
    cleanup();
    facts = staffFacts(1, 0);
    sidebar(platformStaff());
    expect(screen.queryByRole("link", { name: "nav.myTeachers" })).toBeNull();
    cleanup();
    facts = staffFacts(0, 5);
    sidebar(superAdmin());
    expect(screen.queryByRole("link", { name: "nav.myTeachers" })).toBeNull();
  });

  it("the page is titled «أميراتي» for her own list, «الأميرات» for the whole", async () => {
    signIn(platformStaff());
    draw(<SupervisedTeachersPage />, `/supervision/teachers?supervisor_id=${STAFF}`);
    expect(await screen.findByText("أميرة من أميراتها")).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("supervision.teachers.title");
    cleanup();
    draw(<SupervisedTeachersPage />, "/supervision/teachers");
    expect(await screen.findByText("أميرة أخرى")).toBeInTheDocument();
    expect(screen.getByRole("heading", { level: 1 })).toHaveTextContent("supervision.teachers.adminTitle");
  });
});

describe("the assignment, for the admin", () => {
  const boardOf = (staffTeachers: unknown[]) => ({
    supervisors: [
      { id: "s-1", name: "Supervisor One", email: "s1@example.com", role: "supervisor", never_signed_in: false, teachers: [] },
      { id: STAFF, name: "Staff One", email: "p1@example.com", role: "platform_staff", never_signed_in: false, teachers: staffTeachers },
    ],
    unassigned: [{ id: "t-3", name: "Teacher Three", email: "t3@example.com", rooms_count: 0, students_count: 0, never_signed_in: false }],
  });

  it("the board has a column for a مشرفة المنصة, who may take an أميرة herself", async () => {
    signIn(platformStaff());
    board = boardOf([]);
    draw(<SupervisionBoardPage />);
    const column = await screen.findByTestId(`board-column-${STAFF}`);
    expect(within(column).getByText("auth.platformStaff")).toBeInTheDocument();
    expect(within(screen.getByTestId("board-column-s-1")).queryByText("auth.platformStaff")).toBeNull();
    const move = screen.getByLabelText("supervision.board.moveToAria Teacher Three");
    expect(within(move).getAllByRole("option").map((o) => o.textContent)).toEqual([
      "supervision.board.moveTo",
      "Supervisor One",
      "Staff One · auth.platformStaff",
    ]);
    fireEvent.change(move, { target: { value: STAFF } });
    await waitFor(() => expect(put).toHaveBeenCalledWith("admin/supervision/t-3", { supervisor_id: STAFF }));
  });

  it("two badges in the users list, beside the one role", async () => {
    signIn(superAdmin());
    const row = (id: string, role: string, teaches: boolean, supervises: boolean) => ({ ...platformStaff(), id, name: id, role, teaches, supervises, created_at: "2026-12-01T00:00:00Z" });
    usersList = [
      row("staff", "platform_staff", true, true),
      row("teacher", "teacher", true, false),
      row("sup", "supervisor", true, true),
      row("idle", "platform_staff", false, false),
    ];
    draw(<UsersPage />);
    const badges = async (id: string) => {
      const tr = (await screen.findByRole("link", { name: id })).closest("tr")!;
      return [within(tr).queryByTestId("badge-teaches"), within(tr).queryByTestId("badge-supervises")].map(Boolean);
    };
    expect(await badges("staff")).toEqual([true, true]);
    expect(await badges("teacher")).toEqual([false, false]);
    expect(await badges("sup")).toEqual([true, false]);
    expect(await badges("idle")).toEqual([false, false]);
  });

  it("the page of a مشرفة المنصة lists the أميرات assigned to her", async () => {
    signIn(superAdmin());
    userPage = { ...platformStaff(), full_name: "Staff One", teaches: false, supervises: true, created_at: "2026-12-01T00:00:00Z" };
    draw(
      <Routes>
        <Route path="/users/:id" element={<UserDetailPage />} />
      </Routes>,
      `/users/${STAFF}`,
    );
    const box = await screen.findByTestId("assigned-teachers");
    expect(await within(box).findByRole("link", { name: "أميرة من أميراتها" })).toHaveAttribute("href", "/supervision/teachers/t-1");
    expect(within(box).getByRole("link", { name: "users.supervisor.assignLink" })).toHaveAttribute("href", "/admin/supervision");
    expect(paramsOf("supervision/teachers")).toEqual([{ supervisor_id: STAFF }]);
    expect(screen.getByTestId("badge-supervises")).toBeInTheDocument();
  });

  it("asks where her أميرات go only when the new role supervises nobody", async () => {
    signIn(superAdmin());
    board = boardOf([{ id: "t-1", name: "T1", email: "t1@example.com", rooms_count: 0, students_count: 0, never_signed_in: false }]);
    const target = { id: STAFF, label: "Staff One", role: "platform_staff" as const };
    draw(<RoleChangeModal open target={target} suggestedRole="teacher" onClose={() => {}} />);
    const box = await screen.findByTestId("supervisor-teachers");
    expect(box).toHaveTextContent("users.roleDialog.teachersTitle (1)");
    fireEvent.change(within(box).getByLabelText("users.roleDialog.reassignTo"), { target: { value: "s-1" } });
    fireEvent.click(screen.getByRole("button", { name: "users.roleDialog.submit" }));
    await waitFor(() =>
      expect(put).toHaveBeenCalledWith(`admin/users/${STAFF}/role`, { role: "teacher", reassign_to: "s-1" }),
    );
    cleanup();
    put.mockClear();

    draw(<RoleChangeModal open target={target} suggestedRole="supervisor" onClose={() => {}} />);
    await waitFor(() => expect(paramsOf("admin/supervision").length).toBeGreaterThan(1));
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByTestId("supervisor-teachers")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "users.roleDialog.submit" }));
    await waitFor(() => expect(put).toHaveBeenCalledWith(`admin/users/${STAFF}/role`, { role: "supervisor" }));
  });
});

describe("texts", () => {
  it("the three areas and the badges, in Arabic, English and French", () => {
    expect([ar.home.workAreas.platform, ar.home.workAreas.teaching, ar.home.workAreas.supervising]).toEqual([
      "إدارة المنصة",
      "حلقاتي",
      "أميراتي",
    ]);
    expect([ar.users.work.teaches, ar.users.work.supervises]).toEqual(["تدرّس", "تشرف على أميرات"]);
    for (const dict of [en, fr]) {
      for (const text of [dict.home.workAreas.platform, dict.home.workAreas.teaching, dict.home.workAreas.supervising, dict.users.work.teaches, dict.users.work.supervises])
        expect(text.length).toBeGreaterThan(0);
    }
    expect(Object.keys(ROLE_CHANGE_ERROR_KEYS)).toContain("supervisor_has_teachers");
  });
});
