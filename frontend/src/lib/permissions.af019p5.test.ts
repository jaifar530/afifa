// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 5: what a halaqah's `capabilities` let a supervisor do, with
// the admin's `supervisor_manage` switch on and off (`roomCan`).

import { describe, expect, it } from "vitest";
import { can, canOnRoom, PERMISSIONS, ROOM_CAPABILITIES, roomCan } from "./permissions";

/** `GET /api/auth/me` for a supervisor: the teacher's list, supervision and listening. */
const base = [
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
  "supervision_view",
  "live_observe",
];
const supOn = { id: "s-1", permissions: [...base, "supervision_manage", "enroll_direct", "enrollment_move"] };
const supOff = { id: "s-1", permissions: base };

/** `capabilities` the server answers on her teacher T1's halaqah. */
const theirsOn = {
  teacher_id: "t-1",
  capabilities: [
    "room_edit",
    "room_make_public",
    "room_archive",
    "enrollments_view",
    "enrollments_manage",
    "enroll_direct",
    "enrollment_move",
    "invite",
    "sessions_manage",
    "live_observe",
  ],
};
const theirsOff = { teacher_id: "t-1", capabilities: ["enrollments_view", "live_observe"] };

describe("phase 5 permission names", () => {
  it("knows supervision_manage and enrollment_move", () => {
    expect(PERMISSIONS).toContain("supervision_manage");
    expect(PERMISSIONS).toContain("enrollment_move");
    for (const p of ROOM_CAPABILITIES) expect(PERMISSIONS).toContain(p);
    expect(can(supOn, "supervision_manage")).toBe(true);
    expect(can(supOff, "supervision_manage")).toBe(false);
  });
});

describe("roomCan on her teacher's halaqah", () => {
  it("switch on: organising buttons show; grading, running and instant sessions do not", () => {
    for (const p of ["room_edit", "room_archive", "enrollments_manage", "enroll_direct", "enrollment_move", "invite", "sessions_manage"] as const) {
      expect(roomCan(supOn, p, theirsOn), p).toBe(true);
    }
    for (const p of ["session_run", "session_instant", "attendance_edit", "records_write"] as const) {
      expect(roomCan(supOn, p, theirsOn), p).toBe(false);
    }
    // canOnRoom does not know her teachers: it stays false there.
    expect(canOnRoom(supOn, "room_edit", "t-1")).toBe(false);
  });

  it("switch off: every organising button hides; viewing and listening stay", () => {
    for (const p of ["room_edit", "room_archive", "enrollments_manage", "enroll_direct", "enrollment_move", "invite", "sessions_manage"] as const) {
      expect(roomCan(supOff, p, theirsOff), p).toBe(false);
    }
    expect(roomCan(supOff, "enrollments_view", theirsOff)).toBe(true);
    expect(roomCan(supOff, "live_observe", theirsOff)).toBe(true);
  });

  it("her own halaqah and answers without capabilities fall back to canOnRoom", () => {
    expect(roomCan(supOff, "room_edit", { teacher_id: "s-1" })).toBe(true);
    expect(roomCan(supOff, "room_edit", { teacher_id: "t-1" })).toBe(false);
    // Not a halaqah capability: the role list and the owner rule decide.
    expect(roomCan(supOn, "room_create", theirsOn)).toBe(false);
    expect(roomCan(supOn, "room_create", { teacher_id: "s-1", capabilities: [] })).toBe(true);
    expect(roomCan(null, "room_edit", theirsOn)).toBe(false);
    expect(roomCan(supOn, "room_edit", null)).toBe(false);
  });
});
