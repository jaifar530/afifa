// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase C: on a course series' page a student sees where it is held
// (the place of a حضوري series) and is sent to «اختاري حلقتك» to take, change
// or leave her seat; no join button. A free halaqah keeps its join button.

import { describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { Room, User } from "../../../types";

vi.mock("../../../lib/api", () => ({
  api: { get: vi.fn(async () => ({ data: [] })) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { RoomOverviewSection } from "./RoomOverviewSection";

const student = { id: "s1", name: "Sara", role: "student", permissions: ["room_join"] } as User;

function room(over: Partial<Room>): Room {
  return {
    id: "r1",
    name: "سورة مريم · الأحد 20:00",
    teacher_id: "t1",
    teacher_name: "آمنة",
    max_students: 15,
    is_active: true,
    created_at: "2027-01-01T00:00:00Z",
    riwaya: "hafs",
    halaqah_type: "hifz",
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
    ...over,
  } as Room;
}

function renderIt(r: Room) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <RoomOverviewSection
          room={r}
          user={student}
          isArchived={false}
          studentActionLoading={false}
          onStudentJoin={() => {}}
          onLeaveRoom={() => {}}
          onCancelPendingRequest={() => {}}
        />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("RoomOverviewSection on a course series", () => {
  it("shows the place of a حضوري series and the way to «اختاري حلقتك», no join or leave button", () => {
    renderIt(room({ course_id: "c1", delivery_mode: "in_person", place_name: "القاعة ٣" }));
    expect(screen.getByTestId("room-series-where")).toHaveTextContent("courses.inPerson.at القاعة ٣");
    const box = screen.getByTestId("room-choose-series");
    expect(within(box).getByRole("link", { name: "courses.nav.choose" })).toHaveAttribute("href", "/choose-series");
    expect(screen.queryByRole("button", { name: "enrollment.leaveRoom" })).toBeNull();
    expect(screen.queryByRole("button", { name: "enrollment.joinRoom" })).toBeNull();
  });

  it("says online for an online series", () => {
    renderIt(room({ course_id: "c1", delivery_mode: "online", my_status: null }));
    expect(screen.getByTestId("room-series-where")).toHaveTextContent("courses.choose.online");
  });

  it("keeps the join button of a free public halaqah", () => {
    renderIt(room({ course_id: null, is_public: true, my_status: null }));
    expect(screen.queryByTestId("room-choose-series")).toBeNull();
    expect(screen.queryByTestId("room-series-where")).toBeNull();
    expect(screen.getByRole("button", { name: "enrollment.joinRoom" })).toBeInTheDocument();
  });
});
