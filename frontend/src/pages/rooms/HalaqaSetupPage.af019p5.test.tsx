// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 5 fix-up (browser pass): the setup wizard spoke as the owner
// («حلقتك جاهزة — شاركها الآن ليجدها طلابك», share text «انضمّ إلى حلقتي …»)
// to a supervisor setting up her teacher's halaqah. She now reads about the
// teacher's halaqah, and the share text is in the teacher's name. The teacher
// keeps her own voice.
//
// Also (older than phase 5): a halaqah whose setup is not finished but which
// already has a session looped between /rooms/:id and the share step, because
// «تمّ — انتقل إلى الحلقة» and «تخطّ» did not finish the setup.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Navigate, Route, Routes, useParams } from "react-router-dom";
import type { User } from "../../types";

let roomAnswer: Record<string, unknown> = {};
const get = vi.fn(async (url: string) => {
  const path = url.replace(/^\/+/, "");
  if (path === "rooms/r-1") return { data: roomAnswer };
  if (path === "share-links") {
    return {
      data: [
        {
          id: "l-1",
          token: "tok123",
          share_url: "https://example.test/s/tok123",
          target_type: "halaqah",
          target_id: "r-1",
          use_count: 0,
          join_count: 0,
          revoked_at: null,
          expires_at: null,
          max_uses: null,
          email_bound: null,
          auto_approve: false,
          created_at: new Date().toISOString(),
        },
      ],
    };
  }
  return { data: [] };
});
const put = vi.fn<(url: string) => Promise<{ data: { setup_completed_at: string } }>>(async () => {
  // The server finishes the setup; a later GET answers it.
  roomAnswer = { ...roomAnswer, setup_completed_at: "2026-12-13T10:00:00Z" };
  return { data: { setup_completed_at: "2026-12-13T10:00:00Z" } };
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    put: (url: string) => put(url),
    post: vi.fn(async () => ({ data: {} })),
    patch: vi.fn(),
    delete: vi.fn(),
  },
  userFacingApiError: () => "generic error",
}));

let currentUser: User | null = null;
vi.mock("../../stores/authStore", () => ({
  useAuthStore: (select: (s: { user: unknown; token: string }) => unknown) =>
    select({ user: currentUser, token: "tok" }),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts
        ? `${key} ${Object.entries(opts)
            .filter(([k]) => k !== "defaultValue")
            .map(([k, v]) => `${k}=${String(v)}`)
            .join(" ")}`
        : key,
    i18n: { language: "ar" },
  }),
  initReactI18next: { type: "3rdParty", init: () => {} },
  Trans: ({ i18nKey }: { i18nKey: string }) => i18nKey,
}));

import { HalaqaSetupPage } from "./HalaqaSetupPage";
import { useRoom } from "../../data/rooms";

/** The halaqah page's rule (RoomDetailPage): back to the setup while it is not finished. */
function RoomPageStub() {
  const { id } = useParams<{ id: string }>();
  const room = useRoom(id).data;
  if (!room) return null;
  if (room.setup_completed_at == null) return <Navigate to={`/rooms/${room.id}/setup`} replace />;
  return <p>room page</p>;
}

const room = (extra: Record<string, unknown> = {}) => ({
  id: "r-1",
  name: "Halaqah One",
  teacher_id: "t-1",
  teacher_name: "Amira",
  max_students: 10,
  is_active: true,
  created_at: new Date().toISOString(),
  riwaya: "hafs",
  halaqah_type: "hifz",
  enrolled_count: 0,
  sessions_count: 1,
  is_public: false,
  enrollment_open: true,
  requires_approval: false,
  pending_count: 0,
  my_status: null,
  description: null,
  enrollment_deadline_at: null,
  setup_completed_at: null,
  first_session: null,
  share_token: "tok123",
  timezone: "Asia/Muscat",
  capabilities: ["room_edit", "invite", "sessions_manage", "enrollments_view", "enrollments_manage"],
  ...extra,
});

const supervisor = {
  id: "s-1",
  name: "Supervisor One",
  role: "supervisor",
  permissions: ["supervision_view", "supervision_manage", "invite", "live_observe"],
  timezone: "Asia/Muscat",
} as User;
const teacher = {
  id: "t-1",
  name: "Amira",
  role: "teacher",
  permissions: ["room_create", "room_edit", "invite", "sessions_manage", "session_run"],
  timezone: "Asia/Muscat",
} as User;

function renderSetup(user: User, extra: Record<string, unknown> = {}) {
  currentUser = user;
  roomAnswer = room(extra);
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/rooms/r-1/setup?step=share"]}>
        <Routes>
          <Route path="/rooms/:id/setup" element={<HalaqaSetupPage />} />
          <Route path="/rooms/:id" element={<RoomPageStub />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

beforeEach(() => {
  get.mockClear();
  put.mockClear();
});

describe("HalaqaSetupPage: whose halaqah (AF-019 phase 5 fix-up)", () => {
  it("a supervisor on her teacher's halaqah reads about the teacher's halaqah", async () => {
    renderSetup(supervisor);
    expect(
      await screen.findByRole("heading", { name: "wizard.shareTitleForTeacher teacher=Amira" }),
    ).toBeInTheDocument();
    expect(screen.queryByRole("heading", { name: "wizard.shareTitle" })).not.toBeInTheDocument();
    expect(screen.getByText(/share\.inviteMessageForTeacher name=Halaqah One teacher=Amira/)).toBeInTheDocument();
    expect(screen.queryByText(/share\.inviteMessage name=/)).not.toBeInTheDocument();
  });

  it("the teacher keeps her own voice", async () => {
    renderSetup(teacher);
    expect(await screen.findByRole("heading", { name: "wizard.shareTitle" })).toBeInTheDocument();
    expect(screen.getByText(/share\.inviteMessage name=Halaqah One/)).toBeInTheDocument();
    expect(screen.queryByText(/share\.inviteMessageForTeacher/)).not.toBeInTheDocument();
  });
});

describe("HalaqaSetupPage: leaving the share step finishes the setup", () => {
  it.each([["wizard.shareDone"], ["wizard.shareSkip"]])(
    "«%s» on an unfinished setup marks it complete, then opens the halaqah",
    async (label) => {
      renderSetup(supervisor);
      fireEvent.click(await screen.findByRole("button", { name: label }));
      await waitFor(() => expect(put).toHaveBeenCalledWith("rooms/r-1/setup-complete"));
      expect(await screen.findByText("room page")).toBeInTheDocument();
    },
  );

  it("a finished setup is not marked again", async () => {
    renderSetup(teacher, { setup_completed_at: new Date().toISOString() });
    fireEvent.click(await screen.findByRole("button", { name: "wizard.shareDone" }));
    expect(await screen.findByText("room page")).toBeInTheDocument();
    expect(put).not.toHaveBeenCalled();
  });
});
