// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 (study 5, gap 3): the session form reads the typed date and time in
// the halaqah's zone, not the browser's. The browser zone is pinned to Paris
// here; the room is in New York, so the old reading would be six hours off.

import { describe, expect, it, vi, beforeEach } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import type { SessionPublic } from "../../types";

const updateMutate = vi.fn();

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts?.city ? `${key}:${String(opts.city)}` : key),
    i18n: { language: "ar" },
  }),
}));

vi.mock("../../stores/authStore", () => ({
  useAuthStore: (sel: (s: unknown) => unknown) =>
    sel({ user: { id: "t1", role: "teacher", timezone: "Europe/Paris", permissions: [] } }),
}));

vi.mock("../../data/rooms", () => ({
  useRoom: () => ({ data: undefined }),
  useRoomsList: () => ({ data: [{ id: "r1", name: "حلقة", timezone: "America/New_York" }], isPending: false }),
}));

// The Radix select resets its value in jsdom (its options mount only when
// open); a plain select keeps the room.
vi.mock("../ui/select", () => ({
  FormSelect: ({
    id,
    value,
    onValueChange,
    options,
    disabled,
  }: {
    id?: string;
    value: string;
    onValueChange: (v: string) => void;
    options: { value: string; label: string }[];
    disabled?: boolean;
  }) => (
    <select id={id} value={value} disabled={disabled} onChange={(e) => onValueChange(e.target.value)}>
      {options.map((o) => (
        <option key={o.value} value={o.value}>
          {o.label}
        </option>
      ))}
    </select>
  ),
}));

vi.mock("../../data/sessions", () => ({
  useCreateSession: () => ({ mutate: vi.fn(), isPending: false }),
  useUpdateSession: () => ({ mutate: updateMutate, isPending: false }),
}));

vi.mock("../../lib/sessionTime", async () => {
  const actual = await vi.importActual<typeof import("../../lib/sessionTime")>("../../lib/sessionTime");
  return { ...actual, detectBrowserTimezone: () => "Europe/Paris" };
});

import { SessionForm } from "./SessionForm";

function session(over: Partial<SessionPublic> = {}): SessionPublic {
  return {
    id: "s1",
    room_id: "r1",
    room_name: "حلقة",
    teacher_id: "t1",
    title: null,
    // 20:00 in New York on 10 January 2027.
    scheduled_at: "2027-01-11T01:00:00Z",
    duration_minutes: 60,
    status: "scheduled",
    notes: null,
    recurrence_group_id: null,
    recurrence_rule: null,
    schedule_id: null,
    created_at: "2026-12-01T00:00:00Z",
    room_timezone: "America/New_York",
    ...over,
  };
}

describe("SessionForm time zone (AF-024 gap 3)", () => {
  beforeEach(() => updateMutate.mockReset());

  it("shows the room's wall-clock time and names the room's zone", () => {
    render(<SessionForm mode="edit" session={session()} active onSuccess={() => {}} />);
    const input = screen.getByLabelText(/sessions.date/) as HTMLInputElement;
    expect(input.value).toBe("2027-01-10T20:00");
    expect(screen.getByTestId("session-form-zone-hint").textContent).toContain("sessionForm.timesInZone");
  });

  it("sends the typed time as the room's zone instant", () => {
    render(<SessionForm mode="edit" session={session()} active onSuccess={() => {}} />);
    const input = screen.getByLabelText(/sessions.date/) as HTMLInputElement;
    fireEvent.change(input, { target: { value: "2027-01-10T21:30" } });
    fireEvent.submit(input.closest("form")!);
    expect(updateMutate).toHaveBeenCalledTimes(1);
    const vars = updateMutate.mock.calls[0]![0] as { iso: string };
    // 21:30 New York (UTC-5) = 02:30 UTC the next day; the browser's Paris
    // reading would give 20:30 UTC.
    expect(vars.iso).toBe("2027-01-11T02:30:00.000Z");
  });

  it("has no zone hint when the room is in the browser's zone", () => {
    render(
      <SessionForm
        mode="edit"
        session={session({ room_timezone: "Europe/Paris", scheduled_at: "2027-01-10T19:00:00Z" })}
        active
        onSuccess={() => {}}
      />,
    );
    expect((screen.getByLabelText(/sessions.date/) as HTMLInputElement).value).toBe("2027-01-10T20:00");
    expect(screen.queryByTestId("session-form-zone-hint")).toBeNull();
  });
});
