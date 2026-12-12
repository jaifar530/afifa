// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 5: «نقل إلى حلقة أخرى». The dialog lists only the halaqat where
// the server says she may move a student (`enrollment_move`), the same
// teacher's first, and posts the move.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { Room, User } from "../../types";

const room = (id: string, teacher_id: string, extra: Partial<Room> = {}): Room =>
  ({
    id,
    name: `Halaqah ${id}`,
    teacher_id,
    teacher_name: teacher_id,
    max_students: 10,
    enrolled_count: 3,
    is_active: true,
    capabilities: ["enrollments_view", "enrollment_move", "live_observe"],
    ...extra,
  }) as Room;

const rooms: Room[] = [
  room("from", "t-1"),
  room("same-b", "t-1"),
  room("same-a", "t-1"),
  room("other", "t-2"),
  // Out of her scope: the server lists it only without `enrollment_move`.
  room("foreign", "t-9", { capabilities: ["enrollments_view"] }),
  room("archived", "t-1", { is_active: false }),
  room("full", "t-2", { enrolled_count: 10 }),
];

const get = vi.fn(async (url: string) => {
  if (url === "rooms") return { data: { items: rooms, total: rooms.length, limit: 100, offset: 0 } };
  return { data: {} };
});
const post = vi.fn(async (url: string, body: unknown) => {
  expect(url).toBe("rooms/from/enrollments/e-1/move");
  expect(body).toEqual({ to_room_id: "other" });
  return {
    data: {
      id: "e-2",
      room_id: "other",
      from_room_id: "from",
      student_id: "st-1",
      student_name: "Maryam",
      enrolled_at: "2026-12-13T10:00:00Z",
    },
  };
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url), post: (url: string, body: unknown) => post(url, body) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { MoveStudentModal, moveTargets } from "./MoveStudentModal";

const supervisor = { id: "s-1", permissions: ["supervision_view", "enrollment_move"] } as unknown as User;

describe("moveTargets", () => {
  it("keeps the active halaqat with enrollment_move, not this one, the same teacher's first", () => {
    const { sameTeacher, others } = moveTargets(rooms, { id: "from", teacher_id: "t-1" }, supervisor);
    expect(sameTeacher.map((r) => r.id)).toEqual(["same-a", "same-b"]);
    expect(others.map((r) => r.id)).toEqual(["full", "other"]);
  });
});

describe("MoveStudentModal", () => {
  beforeEach(() => {
    get.mockClear();
    post.mockClear();
  });

  function renderModal(onMoved = vi.fn()) {
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={qc}>
        <MoveStudentModal
          open
          room={rooms[0]!}
          user={supervisor}
          enrollment={{ id: "e-1", student_id: "st-1", student_name: "Maryam", enrolled_at: "2026-12-01T00:00:00Z" }}
          onClose={() => {}}
          onMoved={onMoved}
        />
      </QueryClientProvider>,
    );
    return onMoved;
  }

  it("lists only the halaqat in her scope, grouped, with a full one disabled", async () => {
    renderModal();
    const select = await screen.findByTestId("move-target");
    const groups = select.querySelectorAll("optgroup");
    expect([...groups].map((g) => g.getAttribute("label"))).toEqual([
      "enrollment.move.sameTeacher",
      "enrollment.move.otherTeachers",
    ]);
    const values = [...select.querySelectorAll("option")].map((o) => o.getAttribute("value"));
    expect(values).toEqual(["", "same-a", "same-b", "full", "other"]);
    expect(within(select).getByRole("option", { name: /Halaqah full/ })).toBeDisabled();
  });

  it("moves her and reports where", async () => {
    const onMoved = renderModal();
    const select = await screen.findByTestId("move-target");
    const confirm = screen.getByRole("button", { name: "enrollment.move.confirm" });
    expect(confirm).toBeDisabled();
    fireEvent.change(select, { target: { value: "other" } });
    fireEvent.click(confirm);
    await waitFor(() => expect(onMoved).toHaveBeenCalled());
    expect(post).toHaveBeenCalledTimes(1);
    expect(onMoved.mock.calls[0]![0]).toMatchObject({ room_id: "other", student_name: "Maryam" });
    expect(onMoved.mock.calls[0]![1]).toBe("Halaqah other");
  });

  it("says so when no other halaqah is in her scope", async () => {
    // Only this halaqah, one outside her scope, and an archived one.
    rooms.splice(0, rooms.length, ...rooms.filter((r) => ["from", "foreign", "archived"].includes(r.id)));
    renderModal();
    expect(await screen.findByTestId("move-no-target")).toHaveTextContent("enrollment.move.none");
  });
});
