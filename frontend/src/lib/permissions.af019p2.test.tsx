// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 2: with a role switch off, `GET /api/auth/me` no longer lists
// the permission, and the website hides the actions behind it (`can()`).

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { Enrollment, Room, User } from "../types";
import { useAuthStore } from "../stores/authStore";

const get = vi.fn<(url: unknown, opts?: unknown) => Promise<{ data: unknown }>>(async (url) => {
  if (String(url).endsWith("/enrollments/pending")) {
    return {
      data: [{ id: "e-2", room_id: "r-1", student_id: "s-2", student_name: "Pending Student", status: "pending", enrolled_at: "2026-12-01T10:00:00Z" }],
    };
  }
  return { data: [] };
});
vi.mock("./api", () => ({
  api: { get: (url: unknown, opts?: unknown) => get(url, opts) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "ar" } }),
}));

import { RoomStudentsSection } from "../pages/rooms/sections/RoomStudentsSection";
import { NewSessionMenu } from "../components/sessions/NewSessionMenu";

/** What a teacher gets from the server with every switch on. */
const TEACHER_ALL_ON = [
  "calendar_connect",
  "room_create",
  "room_edit",
  "room_make_public",
  "room_archive",
  "enrollments_view",
  "enrollments_manage",
  "students_list",
  "invite",
  "sessions_manage",
  "session_instant",
  "session_auto_room",
  "attendance_edit",
  "session_run",
  "records_write",
];

function teacher(without: string[] = []): User {
  return {
    id: "t-1",
    name: "Teacher",
    email: "t@example.com",
    role: "teacher",
    permissions: TEACHER_ALL_ON.filter((p) => !without.includes(p)),
  } as User;
}

const room = {
  id: "r-1",
  name: "Halaqah",
  teacher_id: "t-1",
  max_students: 10,
  pending_count: 1,
  is_active: true,
  is_public: true,
} as unknown as Room;

const enrolled = [
  { id: "e-1", room_id: "r-1", student_id: "s-1", student_name: "Enrolled Student", enrolled_at: "2026-11-01T10:00:00Z" },
] as unknown as Enrollment[];

function wrap(ui: React.ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>{ui}</MemoryRouter>
    </QueryClientProvider>,
  );
}

function renderStudents(user: User) {
  return wrap(
    <RoomStudentsSection
      room={room}
      user={user}
      enrollments={enrolled}
      enrolledCount={1}
      showActions
      isArchived={false}
      onRefresh={() => {}}
      onInviteOpen={() => {}}
      onRemoveEnrollment={() => {}}
    />,
  );
}

describe("AF-019 phase 2: the website hides what a switch turned off", () => {
  beforeEach(() => get.mockClear());
  afterEach(() => useAuthStore.setState({ user: null, isLoading: false }));

  it("teacher with every switch on: invite, approve, reject and remove are offered", async () => {
    renderStudents(teacher());
    expect(await screen.findByText("Pending Student")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /invite\.inviteStudents/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "enrollment.approveStudent" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "enrollment.rejectStudent" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "enrollment.removeStudent" })).toBeInTheDocument();
  });

  it("teacher_manage_enrollments off: she still sees the requests, without approve, reject or remove", async () => {
    renderStudents(teacher(["enrollments_manage"]));
    expect(await screen.findByText("Pending Student")).toBeInTheDocument();
    expect(screen.getByText("Enrolled Student")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "enrollment.approveStudent" })).toBeNull();
    expect(screen.queryByRole("button", { name: "enrollment.rejectStudent" })).toBeNull();
    expect(screen.queryByRole("button", { name: "enrollment.removeStudent" })).toBeNull();
    expect(screen.getByRole("button", { name: /invite\.inviteStudents/ })).toBeInTheDocument();
  });

  it("teacher_invite_students off: no invite button", async () => {
    renderStudents(teacher(["invite"]));
    expect(await screen.findByText("Pending Student")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /invite\.inviteStudents/ })).toBeNull();
    expect(screen.getByRole("button", { name: "enrollment.approveStudent" })).toBeInTheDocument();
  });

  it("teacher_manage_sessions off: only the instant session is offered, not planned or recurring ones", () => {
    useAuthStore.setState({ isLoading: false, user: teacher(["sessions_manage", "session_auto_room"]) });
    wrap(<NewSessionMenu open onOpenChange={() => {}} />);
    expect(screen.getByRole("button", { name: /newSession\.now/ })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /newSession\.later/ })).toBeNull();
    expect(screen.queryByRole("button", { name: /newSession\.recurring/ })).toBeNull();
  });

  it("teacher with sessions on: planned and recurring sessions are offered", () => {
    useAuthStore.setState({ isLoading: false, user: teacher() });
    wrap(<NewSessionMenu open onOpenChange={() => {}} />);
    expect(screen.getByRole("button", { name: /newSession\.later/ })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: /newSession\.recurring/ })).toBeInTheDocument();
  });
});
