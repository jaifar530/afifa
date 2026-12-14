// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-038: «رابط جديد» on the join link card follows `share_links_all`, as the
// server does: the super admin and the مشرفة المنصة (AF-031), nobody else.

import { describe, expect, it } from "vitest";
import { mayRegenerateJoinLink } from "./joinLink";
import { platformStaff, superAdmin, testUser } from "../test/af031Users";

describe("mayRegenerateJoinLink", () => {
  it("the super admin and the مشرفة المنصة may replace the link", () => {
    expect(mayRegenerateJoinLink(superAdmin())).toBe(true);
    expect(mayRegenerateJoinLink(platformStaff())).toBe(true);
  });

  it("the أميرة, مشرفة الأميرات, a student and nobody may not", () => {
    expect(mayRegenerateJoinLink(testUser("teacher", ["room_create", "room_edit", "sessions_manage", "session_run"]))).toBe(false);
    expect(mayRegenerateJoinLink(testUser("supervisor", ["supervision_view", "room_edit", "sessions_manage"]))).toBe(false);
    expect(mayRegenerateJoinLink(testUser("student", ["room_join"]))).toBe(false);
    expect(mayRegenerateJoinLink(null)).toBe(false);
  });

  it("the role name alone gives nothing: an admin row without the permission may not", () => {
    expect(mayRegenerateJoinLink(testUser("admin", []))).toBe(false);
  });
});
