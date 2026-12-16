// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from "vitest";
import { can, canOnRoom, canWriteRecord, PERMISSIONS, type Permission } from "./permissions";

// What `GET /api/auth/me` sends today (server `authz::allows` with the default
// role settings). Admin: everything except joining halaqat as a student and the
// automatic room for instant sessions. Student: joining halaqat.
const TEACHER: Permission[] = [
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
const ADMIN: Permission[] = PERMISSIONS.filter((p) => p !== "room_join" && p !== "session_auto_room");
const STUDENT: Permission[] = ["room_join"];

const admin = { id: "a", permissions: ADMIN };
const teacher = { id: "t1", permissions: TEACHER };
const otherTeacher = { id: "t2", permissions: TEACHER };
const student = { id: "s1", permissions: STUDENT };

describe("permission names", () => {
  it("are the 52 server names, snake_case and unique", () => {
    // AF-019 phase 4 added `supervision_view`; phase 5 `supervision_manage`
    // and `enrollment_move`; AF-018 `certificate_templates`,
    // `certificates_issue` and `certificates_all`; AF-024 seven course,
    // series, place and title names and `university_email_verify_manual`;
    // phase D `attendance_supervise`; phase E the three change-request names;
    // AF-007 `recordings_manage` (AF-027); AF-031 `staff_manage`,
    // `users_delete_any` and `operations_settings`; AF-035 `meet_connect`.
    expect(PERMISSIONS).toHaveLength(52);
    expect(new Set(PERMISSIONS).size).toBe(PERMISSIONS.length);
    for (const p of PERMISSIONS) expect(p).toMatch(/^[a-z]+(_[a-z]+)*$/);
  });
});

describe("can", () => {
  it("is true only for a permission the server listed", () => {
    expect(can(admin, "users_manage")).toBe(true);
    expect(can(admin, "scope_all")).toBe(true);
    expect(can(admin, "room_join")).toBe(false);
    expect(can(teacher, "room_create")).toBe(true);
    expect(can(teacher, "users_manage")).toBe(false);
    expect(can(teacher, "scope_all")).toBe(false);
    expect(can(student, "room_join")).toBe(true);
    expect(can(student, "room_create")).toBe(false);
  });

  it("is false without a user or without a list (an older server)", () => {
    expect(can(null, "room_join")).toBe(false);
    expect(can(undefined, "room_join")).toBe(false);
    expect(can({ permissions: null }, "room_join")).toBe(false);
    expect(can({}, "room_join")).toBe(false);
  });

  it("keeps the admin-only pages for the admin", () => {
    for (const p of ["users_manage", "admin_dashboard", "app_settings", "instance_links"] as const) {
      expect(can(admin, p)).toBe(true);
      expect(can(teacher, p)).toBe(false);
      expect(can(student, p)).toBe(false);
    }
  });
});

describe("canOnRoom", () => {
  it("lets the admin act on every halaqah and a teacher on her own only", () => {
    expect(canOnRoom(admin, "room_edit", "t1")).toBe(true);
    expect(canOnRoom(admin, "room_edit", null)).toBe(true);
    expect(canOnRoom(teacher, "room_edit", "t1")).toBe(true);
    expect(canOnRoom(otherTeacher, "room_edit", "t1")).toBe(false);
    expect(canOnRoom(teacher, "room_edit", null)).toBe(false);
  });

  it("needs the permission itself", () => {
    expect(canOnRoom(student, "room_edit", "s1")).toBe(false);
    expect(canOnRoom(teacher, "room_purge", "t1")).toBe(false);
    expect(canOnRoom(admin, "room_purge", "t1")).toBe(true);
    expect(canOnRoom(null, "room_edit", "t1")).toBe(false);
  });
});

describe("canWriteRecord", () => {
  it("lets the admin edit every record and a teacher the ones she graded", () => {
    expect(canWriteRecord(admin, "t1")).toBe(true);
    expect(canWriteRecord(admin, null)).toBe(true);
    expect(canWriteRecord(teacher, "t1")).toBe(true);
    expect(canWriteRecord(otherTeacher, "t1")).toBe(false);
    expect(canWriteRecord(teacher, null)).toBe(false);
    expect(canWriteRecord(student, "s1")).toBe(false);
  });
});
