// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 5: on her teacher's halaqah a supervisor gets the organising
// buttons (remove, «نقل إلى حلقة أخرى», invite, direct add) while the admin's
// `supervisor_manage` switch is on, from the halaqah's `capabilities`; off,
// none of them, and the list itself stays out of the page, as in phase 4.

import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { Room, User } from "../../../types";
import { roomCan } from "../../../lib/permissions";

vi.mock("../../../lib/api", () => ({
  api: { get: async () => ({ data: { items: [], total: 0, limit: 100, offset: 0 } }) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { RoomStudentsSection } from "./RoomStudentsSection";

const supervisor = (on: boolean) =>
  ({
    id: "s-1",
    role: "supervisor",
    permissions: ["supervision_view", "live_observe", "invite", "enrollments_manage", ...(on ? ["supervision_manage", "enroll_direct", "enrollment_move"] : [])],
  }) as unknown as User;

const theirRoom = (on: boolean) =>
  ({
    id: "r-1",
    name: "Teacher Halaqah",
    teacher_id: "t-1",
    max_students: 10,
    enrolled_count: 1,
    pending_count: 0,
    is_active: true,
    capabilities: on
      ? ["room_edit", "enrollments_view", "enrollments_manage", "enroll_direct", "enrollment_move", "invite", "sessions_manage", "live_observe"]
      : ["enrollments_view", "live_observe"],
  }) as unknown as Room;

function renderSection(on: boolean) {
  const room = theirRoom(on);
  const user = supervisor(on);
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <RoomStudentsSection
          room={room}
          user={user}
          enrollments={[{ id: "e-1", student_id: "st-1", student_name: "Maryam", enrolled_at: "2026-12-01T00:00:00Z" }]}
          enrolledCount={1}
          // As the room page: the list and its actions follow `room_edit` there.
          showActions={roomCan(user, "room_edit", room)}
          isArchived={false}
          onRefresh={() => {}}
          onInviteOpen={() => {}}
          onEnrollOpen={() => {}}
          onRemoveEnrollment={() => {}}
        />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("RoomStudentsSection for a supervisor on her teacher's halaqah", () => {
  it("switch on: remove, move, invite and direct add", () => {
    renderSection(true);
    expect(screen.getByTestId("move-student-e-1")).toHaveTextContent("enrollment.move.action");
    expect(screen.getByRole("button", { name: "enrollment.removeStudent" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "invite.inviteStudents" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "invite.adminDirectAdd" })).toBeInTheDocument();
  });

  it("switch off: none of them", () => {
    renderSection(false);
    expect(screen.queryByTestId("move-student-e-1")).toBeNull();
    expect(screen.queryByRole("button", { name: "enrollment.removeStudent" })).toBeNull();
    expect(screen.queryByRole("button", { name: "invite.inviteStudents" })).toBeNull();
    expect(screen.queryByRole("button", { name: "invite.adminDirectAdd" })).toBeNull();
    expect(screen.getByText("enrollment.listRestricted")).toBeInTheDocument();
  });
});
