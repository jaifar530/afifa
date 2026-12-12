// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 4: what `can()` says for a supervisor. She has the teacher's
// permissions (for her own halaqat) plus `supervision_view`, and none of the
// admin ones; on her teachers' halaqat she only reads.

import { describe, expect, it } from "vitest";
import { can, canOnRoom, canWriteRecord, PERMISSIONS } from "./permissions";
import { isTeachingRole, roleBadgeVariant, roleTranslationKey } from "./roleLabels";

/** What `GET /api/auth/me` lists for a supervisor with every teacher switch on. */
const supervisor = {
  id: "s-1",
  permissions: [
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
  ],
};

describe("can() for a supervisor", () => {
  it("knows supervision_view", () => {
    expect(PERMISSIONS).toContain("supervision_view");
    expect(can(supervisor, "supervision_view")).toBe(true);
  });

  it("gives her none of the admin permissions, and no listening", () => {
    for (const p of [
      "scope_all",
      "users_manage",
      "admin_dashboard",
      "app_settings",
      "room_assign_teacher",
      "room_purge",
      "enroll_direct",
      "room_join",
      "live_observe",
    ] as const) {
      expect(can(supervisor, p)).toBe(false);
    }
  });

  it("manages her own halaqah, and only reads her teachers'", () => {
    expect(canOnRoom(supervisor, "room_edit", "s-1")).toBe(true);
    expect(canOnRoom(supervisor, "sessions_manage", "s-1")).toBe(true);
    expect(canOnRoom(supervisor, "room_edit", "t-1")).toBe(false);
    expect(canOnRoom(supervisor, "invite", "t-1")).toBe(false);
    expect(canOnRoom(supervisor, "session_run", "t-1")).toBe(false);
    expect(canWriteRecord(supervisor, "s-1")).toBe(true);
    expect(canWriteRecord(supervisor, "t-1")).toBe(false);
  });
});

describe("supervisor labels", () => {
  it("has its own label and badge, and counts as a teaching role", () => {
    expect(roleTranslationKey("supervisor")).toBe("auth.supervisor");
    expect(roleBadgeVariant("supervisor")).toBe("periwinkle");
    expect(roleBadgeVariant("teacher")).toBe("blue");
    expect(isTeachingRole("supervisor")).toBe(true);
    expect(isTeachingRole("teacher")).toBe(true);
    expect(isTeachingRole("student")).toBe(false);
    expect(isTeachingRole("admin")).toBe(false);
  });
});
