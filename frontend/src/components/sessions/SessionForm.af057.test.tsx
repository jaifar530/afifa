// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-057 (fault 1): editing one حلقة kept «حفظ» disabled and the group field
// empty. The real Radix select is used here on purpose: when the form set the
// حلقة's room, Radix wrote it into its hidden native <select> before that
// room's <option> existed, fired "change" with "" and reset the room to "".
// In edit mode the room cannot change, so it is shown as text, not a select.

import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import type { SessionPublic } from "../../types";

const updateMutate = vi.fn();
const roomsListEnabled: boolean[] = [];

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string) => key,
    i18n: { language: "ar" },
  }),
}));

vi.mock("../../stores/authStore", () => ({
  useAuthStore: (sel: (s: unknown) => unknown) =>
    sel({ user: { id: "t1", role: "teacher", timezone: "Asia/Muscat", permissions: [] } }),
}));

vi.mock("../../data/rooms", () => ({
  useRoom: () => ({ data: undefined }),
  useRoomsList: (_role: string, _params: unknown, opts?: { enabled?: boolean }) => {
    roomsListEnabled.push(opts?.enabled ?? true);
    return {
      data: [
        { id: "r1", name: "حلقة الأميرات", timezone: "Asia/Muscat" },
        { id: "r2", name: "حلقة أخرى", timezone: "Asia/Muscat" },
      ],
      isPending: false,
    };
  },
}));

vi.mock("../../data/sessions", () => ({
  useCreateSession: () => ({ mutate: vi.fn(), isPending: false }),
  useUpdateSession: () => ({ mutate: updateMutate, isPending: false }),
}));

import { SessionForm } from "./SessionForm";

function session(over: Partial<SessionPublic> = {}): SessionPublic {
  return {
    id: "s1",
    room_id: "r1",
    room_name: "حلقة الأميرات",
    teacher_id: "t1",
    title: "الحلقة الأولى",
    scheduled_at: "2027-01-10T16:00:00Z",
    duration_minutes: 60,
    status: "scheduled",
    notes: null,
    recurrence_group_id: null,
    room_timezone: "Asia/Muscat",
    ...over,
  } as SessionPublic;
}

describe("SessionForm edit mode keeps the حلقة's group (AF-057 fault 1)", () => {
  it("shows the group as text and keeps «حفظ» enabled", () => {
    render(<SessionForm mode="edit" session={session()} active onSuccess={() => {}} />);
    expect(screen.getByText("حلقة الأميرات")).toBeInTheDocument();
    expect(screen.queryByText("sessionForm.autoHalaqah")).toBeNull();
    expect(screen.getByRole("button", { name: "common.save" })).toBeEnabled();
  });

  it("saves a moved حلقة", () => {
    updateMutate.mockClear();
    render(<SessionForm mode="edit" session={session()} active onSuccess={() => {}} />);
    fireEvent.change(document.getElementById("session-when")!, { target: { value: "2027-01-11T20:00" } });
    fireEvent.click(screen.getByRole("button", { name: "common.save" }));
    expect(updateMutate).toHaveBeenCalledTimes(1);
    const arg = updateMutate.mock.calls[0]![0] as { iso: string; scope: string };
    // 20:00 in Muscat (UTC+4) is 16:00 UTC.
    expect(arg.iso).toBe("2027-01-11T16:00:00.000Z");
    expect(arg.scope).toBe("this");
  });

  it("does not load the group list when editing", () => {
    roomsListEnabled.length = 0;
    render(<SessionForm mode="edit" session={session()} active onSuccess={() => {}} />);
    expect(roomsListEnabled.length).toBeGreaterThan(0);
    expect(roomsListEnabled.every((e) => e === false)).toBe(true);
  });
});
