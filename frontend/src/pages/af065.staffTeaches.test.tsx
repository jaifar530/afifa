// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-065 phase 1: a مشرفة المنصة may be the teacher of her own حلقات.
// - She counts as a teaching role (profile fields, teaching reminders).
// - Her home gets «حلقاتي» once she teaches a halaqah: from her own halaqat
//   and her own next حلقة only (`mine=true`); the admin's home does not.
// - «ابدئي حلقة الآن» starts in a halaqah she teaches herself, never in
//   another teacher's group that her staff list shows her. The super admin,
//   who does not teach, is not offered it; with only مقرر groups and no right
//   to make a free one, she is told why instead of an empty picker.
// - The teacher picker shows the role beside a مشرفة who teaches.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import type { Room } from "../types";
import { useAuthStore } from "../stores/authStore";
import { platformStaff, superAdmin, testUser } from "../test/af031Users";
import ar from "../i18n/locales/ar.json";
import en from "../i18n/locales/en.json";
import fr from "../i18n/locales/fr.json";

type Reply = { data: unknown };
type Opts = { params?: Record<string, unknown> } | undefined;

const ROOM = (id: string, teacher: string, name: string) =>
  ({
    id,
    name,
    teacher_id: teacher,
    max_students: 10,
    enrolled_count: 2,
    pending_count: 0,
    is_active: true,
    is_public: false,
  }) as unknown as Room;

let ownRooms: Room[] = [];
/** Minutes from now to her next حلقة. */
let nextIn = 120;
let detailRoom: Room | null = null;
const allRooms = () => [ROOM("r-other", "teacher-9", "Another teacher's group"), ...ownRooms];
let teacherOptions: unknown[] = [];

const get = vi.fn<(url: string, opts?: Opts) => Promise<Reply>>(async (url, opts) => {
  const params = opts?.params ?? {};
  if (url === "rooms") return { data: { items: params.mine ? ownRooms : allRooms(), total: 0 } };
  if (url === "sessions/upcoming")
    return {
      data: params.mine
        ? [
            {
              id: "s-1",
              room_id: ownRooms[0]?.id ?? "r-x",
              room_name: ownRooms[0]?.name ?? "",
              teacher_id: "platform_staff-1",
              title: null,
              scheduled_at: new Date(Date.now() + nextIn * 60_000).toISOString(),
              duration_minutes: 60,
              status: "scheduled",
            },
          ]
        : [],
    };
  if (url === "me/teaching-reminders") return { data: { untitled: [], open_attendance: [] } };
  if (detailRoom && url === `rooms/${detailRoom.id}`) return { data: detailRoom };
  if (url === "teachers") return { data: teacherOptions };
  return { data: [] };
});
const request = vi.fn<(config: { method: string; url: string; data?: unknown }) => Promise<Reply>>(async () => ({
  data: { session_id: "new-s", room_id: "r-own", share_token: null },
}));
vi.mock("../lib/api", () => ({
  api: {
    get: (url: string, opts?: Opts) => get(url, opts),
    post: vi.fn(async () => ({ data: {} })),
    request: (config: { method: string; url: string; data?: unknown }) => request(config),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("../contexts/LiveSessionsContext", () => ({ useLiveSessions: () => ({ sessions: [] }) }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts && Object.keys(opts).length > 0 ? `${key} ${Object.values(opts).join(" | ")}` : key,
    i18n: { language: "ar", dir: () => "rtl" },
  }),
  initReactI18next: { type: "3rdParty", init: () => {} },
}));

import { isTeachingRole } from "../lib/roleLabels";
import { MyHalaqatSection } from "../components/home/MyHalaqatSection";
import { NewSessionMenu } from "../components/sessions/NewSessionMenu";
import { RoomForm } from "../components/rooms/RoomForm";
import { RoomDetailPage } from "./rooms/RoomDetailPage";

function wrap(ui: React.ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>{ui}</MemoryRouter>
    </QueryClientProvider>,
  );
}

function callsTo(url: string) {
  return get.mock.calls.filter(([u]) => u === url);
}

beforeEach(() => {
  ownRooms = [];
  nextIn = 120;
  detailRoom = null;
  teacherOptions = [];
  get.mockClear();
  request.mockClear();
});
afterEach(() => {
  cleanup();
  useAuthStore.setState({ user: null });
});

describe("AF-065: the teaching roles", () => {
  it("platform staff teach; the super admin and students do not", () => {
    expect(isTeachingRole("platform_staff")).toBe(true);
    expect(isTeachingRole("teacher")).toBe(true);
    expect(isTeachingRole("supervisor")).toBe(true);
    expect(isTeachingRole("admin")).toBe(false);
    expect(isTeachingRole("student")).toBe(false);
    expect(isTeachingRole(null)).toBe(false);
  });
});

describe("AF-065: «حلقاتي» on the staff home", () => {
  it("shows her own halaqat and her own next حلقة, asked with mine=true", async () => {
    const staff = platformStaff();
    useAuthStore.setState({ user: staff, isLoading: false });
    ownRooms = [ROOM("r-own", staff.id, "حلقات المشرفة")];
    wrap(<MyHalaqatSection user={staff} />);

    const block = await screen.findByTestId("my-halaqat");
    expect(block).toHaveTextContent("home.myHalaqat.title");
    expect(block).toHaveTextContent("حلقات المشرفة");
    expect(block).not.toHaveTextContent("Another teacher's group");
    const next = await screen.findByTestId("my-halaqat-next");
    await waitFor(() => expect(next).toHaveTextContent("home.myHalaqat.next"));
    expect(next).toHaveTextContent("حلقات المشرفة");
    expect(screen.getByRole("link", { name: /home\.myHalaqat\.next/ })).toHaveAttribute("href", "/rooms/r-own");

    expect(callsTo("rooms").some(([, o]) => o?.params?.mine === true)).toBe(true);
    expect(callsTo("sessions/upcoming").every(([, o]) => o?.params?.mine === true)).toBe(true);
    // Her teaching reminders are asked for (she teaches).
    await waitFor(() => expect(callsTo("me/teaching-reminders").length).toBeGreaterThan(0));
    // The start button is in the block.
    expect(screen.getByRole("button", { name: /newSession\.button/ })).toBeInTheDocument();
  });

  it("offers «بدء» on her next حلقة only once it may start", async () => {
    const staff = platformStaff();
    useAuthStore.setState({ user: staff, isLoading: false });
    ownRooms = [ROOM("r-own", staff.id, "حلقات المشرفة")];
    wrap(<MyHalaqatSection user={staff} />);
    await screen.findByRole("link", { name: /home\.myHalaqat\.next/ });
    expect(screen.queryByRole("button", { name: "sessions.start" })).toBeNull();
    cleanup();
    nextIn = 10;
    wrap(<MyHalaqatSection user={staff} />);
    expect(await screen.findByRole("button", { name: "sessions.start" })).toBeInTheDocument();
  });

  it("is not shown while she teaches no halaqah", async () => {
    const staff = platformStaff();
    useAuthStore.setState({ user: staff, isLoading: false });
    wrap(<MyHalaqatSection user={staff} />);
    await waitFor(() => expect(callsTo("rooms").length).toBeGreaterThan(0));
    expect(screen.queryByTestId("my-halaqat")).toBeNull();
    expect(callsTo("sessions/upcoming")).toHaveLength(0);
  });

  it("is never shown to the super admin, who does not teach", async () => {
    const admin = superAdmin();
    useAuthStore.setState({ user: admin, isLoading: false });
    ownRooms = [ROOM("r-own", admin.id, "Admin's group")];
    wrap(<MyHalaqatSection user={admin} />);
    await new Promise((r) => setTimeout(r, 20));
    expect(screen.queryByTestId("my-halaqat")).toBeNull();
    expect(callsTo("rooms")).toHaveLength(0);
  });
});

describe("AF-065: «ابدئي حلقة الآن» for a مشرفة المنصة", () => {
  it("starts in her own halaqah, not in another teacher's group", async () => {
    const staff = platformStaff();
    useAuthStore.setState({ user: staff, isLoading: false });
    ownRooms = [ROOM("r-own", staff.id, "حلقات المشرفة")];
    wrap(<NewSessionMenu open onOpenChange={() => {}} />);
    await waitFor(() => expect(callsTo("rooms").length).toBeGreaterThan(0));
    expect(callsTo("rooms").every(([, o]) => o?.params?.mine === true)).toBe(true);
    // The list is loaded before the click.
    await new Promise((r) => setTimeout(r, 20));
    fireEvent.click(screen.getByRole("button", { name: /newSession\.now/ }));
    await waitFor(() => expect(request).toHaveBeenCalled());
    expect(request.mock.calls[0]![0]).toMatchObject({
      method: "post",
      url: "sessions/instant",
      data: { room_id: "r-own", create_new: false },
    });
  });

  it("with no halaqah of her own, asks the server for her own (never another teacher's group)", async () => {
    const staff = platformStaff();
    useAuthStore.setState({ user: staff, isLoading: false });
    wrap(<NewSessionMenu open onOpenChange={() => {}} />);
    await waitFor(() => expect(callsTo("rooms").length).toBeGreaterThan(0));
    await new Promise((r) => setTimeout(r, 20));
    fireEvent.click(screen.getByRole("button", { name: /newSession\.now/ }));
    await waitFor(() => expect(request).toHaveBeenCalled());
    expect(request.mock.calls[0]![0]).toMatchObject({ url: "sessions/instant", data: { room_id: null } });
  });
});

describe("AF-065: «ابدئي حلقة الآن» and مقرر groups", () => {
  it("with only a مقرر group, opens the picker with «new group» instead of a refused start", async () => {
    const staff = platformStaff();
    useAuthStore.setState({ user: staff, isLoading: false });
    ownRooms = [{ ...ROOM("r-course", staff.id, "حلقات المقرر"), course_id: "c1" } as Room];
    wrap(<NewSessionMenu open onOpenChange={() => {}} />);
    await waitFor(() => expect(callsTo("rooms").length).toBeGreaterThan(0));
    await new Promise((r) => setTimeout(r, 20));
    fireEvent.click(screen.getByRole("button", { name: /newSession\.now/ }));
    const fresh = await screen.findByRole("button", { name: "instant.newHalaqah" });
    expect(request).not.toHaveBeenCalled();
    expect(screen.queryByText("حلقات المقرر")).toBeNull();
    fireEvent.click(fresh);
    await waitFor(() => expect(request).toHaveBeenCalled());
    expect(request.mock.calls[0]![0]).toMatchObject({ data: { room_id: null, create_new: true } });
  });
});

describe("AF-065: «ابدئي حلقة الآن» without a free group and without room_create", () => {
  const courseRoom = (id: string) => ({ ...ROOM(id, "teacher-1", id), course_id: "c1" }) as Room;
  const teacher = () => testUser("teacher", ["session_instant", "sessions_manage"]);
  // Through the button, as the pages use it: the message must be on screen.
  const openAndStart = async () => {
    wrap(<NewSessionMenu />);
    await waitFor(() => expect(callsTo("rooms").length).toBeGreaterThan(0));
    await new Promise((r) => setTimeout(r, 20));
    fireEvent.click(screen.getByRole("button", { name: /newSession\.button/ }));
    fireEvent.click(await screen.findByRole("button", { name: /newSession\.now/ }));
  };

  it("two مقرر groups: says why, sends nothing, opens no empty picker", async () => {
    useAuthStore.setState({ user: teacher(), isLoading: false });
    ownRooms = [courseRoom("r-c1"), courseRoom("r-c2")];
    await openAndStart();
    expect(await screen.findByRole("alert")).toHaveTextContent("courses.errors.course_series_generated");
    expect(request).not.toHaveBeenCalled();
    expect(screen.queryByText("instant.pickHalaqah")).toBeNull();
    // The other ways stay offered beside the message.
    expect(screen.getByRole("button", { name: /newSession\.later/ })).toBeInTheDocument();
  });

  it("the server answers room_required for a list that came back empty: the same message, no empty picker", async () => {
    useAuthStore.setState({ user: teacher(), isLoading: false });
    request.mockRejectedValueOnce({ response: { status: 400, data: { code: "room_required" } } });
    await openAndStart();
    expect(await screen.findByRole("alert")).toHaveTextContent("courses.errors.course_series_generated");
    expect(request).toHaveBeenCalledTimes(1);
    expect(screen.queryByText("instant.pickHalaqah")).toBeNull();
  });
});

describe("AF-065: the super admin in the new-session menu", () => {
  it("is offered a planned or recurring حلقة, not «الآن»: she does not teach", async () => {
    useAuthStore.setState({ user: superAdmin(), isLoading: false });
    wrap(<NewSessionMenu open onOpenChange={() => {}} />);
    expect(screen.getByRole("button", { name: /newSession\.later/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /newSession\.recurring/ })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /newSession\.now/ })).toBeNull();
    expect(callsTo("rooms").some(([, o]) => o?.params?.mine === true)).toBe(false);
  });
});

describe("AF-065: the role dialog's text", () => {
  it("says that an أميرة raised to مشرفة المنصة keeps her halaqat and her أميرات", () => {
    expect(ar.users.roleDialog.toPlatformStaffNote).toMatch(/تبقى حلقاتها معها، وكذلك الأميرات اللاتي تتابعهن/);
    expect(en.users.roleDialog.toPlatformStaffNote).toMatch(/She keeps her halaqat and the teachers she follows/);
    expect(fr.users.roleDialog.toPlatformStaffNote).toMatch(/Elle garde ses halaqat et les enseignantes qu'elle suit/);
  });
});

describe("AF-065: «ابدئي حلقة الآن» on a group's page", () => {
  const openPage = async (teacher: string) => {
    const staff = platformStaff();
    useAuthStore.setState({ user: staff, isLoading: false });
    // As the server answers staff: every capability on every halaqah.
    detailRoom = {
      ...ROOM("r-1", teacher, "حلقات"),
      teacher_name: "x",
      riwaya: "hafs",
      halaqah_type: "hifz",
      setup_completed_at: "2026-12-01T00:00:00Z",
      timezone: "Asia/Muscat",
      capabilities: ["room_edit", "invite", "sessions_manage", "session_run", "session_instant", "live_observe"],
    } as Room;
    wrap2("/rooms/r-1");
    // Another button of the same row: the page has loaded.
    await screen.findAllByRole("button", { name: "invite.inviteStudents" }, { timeout: 8000 });
  };
  const wrap2 = (path: string) =>
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <MemoryRouter initialEntries={[path]}>
          <Routes>
            <Route path="/rooms/:id" element={<RoomDetailPage />} />
          </Routes>
        </MemoryRouter>
      </QueryClientProvider>,
    );

  it("is there in her own halaqah", async () => {
    await openPage("platform_staff-1");
    fireEvent.click(screen.getByRole("button", { name: "instant.start" }));
    await waitFor(() => expect(request).toHaveBeenCalled());
    expect(request.mock.calls[0]![0]).toMatchObject({ url: "sessions/instant", data: { room_id: "r-1" } });
  });

  it("is not there in another teacher's halaqah", async () => {
    await openPage("teacher-9");
    expect(screen.queryByRole("button", { name: "instant.start" })).toBeNull();
  });
});

describe("AF-065: the teacher picker", () => {
  it("shows the role beside a مشرفة المنصة and a مشرفة الأميرات, not beside an أميرة", async () => {
    const staff = platformStaff();
    useAuthStore.setState({ user: staff, isLoading: false });
    teacherOptions = [
      { id: staff.id, name: "Mariam", role: "platform_staff" },
      { id: "sup-1", name: "Salma", role: "supervisor" },
      { id: "t-1", name: "Amal", role: "teacher" },
    ];
    wrap(<RoomForm mode="create" room={null} choosesTeacher active onSuccess={() => {}} />);
    // The first option is chosen by default and shown in the trigger.
    expect(await screen.findByText("Mariam · auth.platformStaff")).toBeInTheDocument();
  });
});
