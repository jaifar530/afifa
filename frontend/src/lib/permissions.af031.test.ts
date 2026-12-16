// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-031: the platform staff role (مشرفة المنصة) on the website. The rank rule
// for accounts, the roles each viewer may give, the role labels and badges,
// and the Google-managed e-mail by `has_password`.

import { describe, expect, it } from "vitest";
import { PERMISSIONS, accountLockReason, assignableRoles, can, mayManageAccount } from "./permissions";
import { PLATFORM_STAFF_PERMISSIONS as PLATFORM_STAFF, SUPER_ADMIN_PERMISSIONS as SUPER_ADMIN } from "../test/af031Users";
import { roleBadgeVariant, roleTranslationKey } from "./roleLabels";
import { emailManagedByGoogle } from "./accountEmail";
import { genderModeFor } from "../data/profilePolicy";
import { passwordLoginAllowed, passwordSectionShown } from "./publicConfig";
import type { Role } from "../types";

const admin = { id: "a-1", role: "admin" as Role, permissions: SUPER_ADMIN };
const staff = { id: "p-1", role: "platform_staff" as Role, permissions: PLATFORM_STAFF };
const supervisor = { id: "s-1", role: "supervisor" as Role, permissions: ["supervision_view"] };

describe("AF-031 permission names", () => {
  it("knows the three new permissions (build notes B2)", () => {
    for (const p of ["staff_manage", "users_delete_any", "operations_settings"]) {
      expect(PERMISSIONS as readonly string[]).toContain(p);
    }
  });

  it("matches the plan's counts: the super admin 46, platform staff 41 (+1 each for AF-035 and AF-047)", () => {
    // AF-035 added `meet_connect`, held by exactly the roles that hold
    // `calendar_connect` (build notes 1.3); AF-047 `certificates_release`,
    // held by both: 52 names, 48 and 43.
    expect(PERMISSIONS.length).toBe(52);
    expect(SUPER_ADMIN.length).toBe(48);
    expect(PLATFORM_STAFF.length).toBe(43);
    expect(can(staff, "operations_settings")).toBe(true);
    expect(can(staff, "users_manage")).toBe(true);
    expect(can(staff, "app_settings")).toBe(false);
  });
});

describe("AF-031 rank rule (server authz::may_manage_account)", () => {
  const targets: Role[] = ["admin", "platform_staff", "supervisor", "teacher", "student"];

  it("the super admin manages every account but another super admin", () => {
    expect(targets.map((r) => mayManageAccount(admin, r))).toEqual([false, true, true, true, true]);
  });

  it("platform staff manage the three lower roles only", () => {
    expect(targets.map((r) => mayManageAccount(staff, r))).toEqual([false, false, true, true, true]);
  });

  it("nobody without users_manage manages an account", () => {
    expect(targets.map((r) => mayManageAccount(supervisor, r))).toEqual([false, false, false, false, false]);
    expect(targets.map((r) => mayManageAccount(null, r))).toEqual([false, false, false, false, false]);
  });

  it("says why an account is locked", () => {
    expect(accountLockReason(admin, "admin")).toBe("users.locked.admin");
    expect(accountLockReason(staff, "admin")).toBe("users.locked.admin");
    expect(accountLockReason(staff, "platform_staff")).toBe("users.locked.platformStaff");
    expect(accountLockReason(admin, "platform_staff")).toBeNull();
    expect(accountLockReason(staff, "teacher")).toBeNull();
  });

  it("offers «مشرفة المنصة» as a role only with staff_manage", () => {
    expect(assignableRoles(admin)).toEqual(["student", "teacher", "supervisor", "platform_staff"]);
    expect(assignableRoles(staff)).toEqual(["student", "teacher", "supervisor"]);
  });
});

describe("AF-031 labels and badges", () => {
  it("has a label key and a navy badge for platform staff; the super admin keeps gold", () => {
    expect(roleTranslationKey("platform_staff")).toBe("auth.platformStaff");
    expect(roleTranslationKey("admin")).toBe("auth.admin");
    expect(roleBadgeVariant("platform_staff")).toBe("navy");
    expect(roleBadgeVariant("admin")).toBe("gold");
    expect(roleBadgeVariant("supervisor")).toBe("periwinkle");
  });
});

describe("AF-031 Google-managed e-mail, gender and password (build notes B8)", () => {
  it("is managed by Google whenever the account has no password, whatever the role", () => {
    expect(emailManagedByGoogle({ role: "admin", has_password: false })).toBe(true);
    expect(emailManagedByGoogle({ role: "platform_staff", has_password: false })).toBe(true);
    expect(emailManagedByGoogle({ role: "admin", has_password: true })).toBe(false);
    expect(emailManagedByGoogle({ role: "teacher", has_password: false })).toBe(true);
  });

  it("keeps the gender choice for the super admin only", () => {
    expect(genderModeFor({ role: "admin", gender: null }, false)).toBe("choice");
    expect(genderModeFor({ role: "platform_staff", gender: null }, false)).toBe("fixedFemale");
  });

  it("keeps password sign-in by role list: platform staff only when every role may", () => {
    expect(passwordLoginAllowed({ password_login: "staff_only" } as never, "admin")).toBe(true);
    expect(passwordLoginAllowed({ password_login: "staff_only" } as never, "platform_staff")).toBe(false);
    expect(passwordLoginAllowed({ password_login: "all" } as never, "platform_staff")).toBe(true);
  });

  it("hides the profile's password section from a super admin linked to Google (no password)", () => {
    const config = { password_login: "staff_only" } as never;
    expect(passwordSectionShown(config, { role: "admin", has_password: true })).toBe(true);
    expect(passwordSectionShown(config, { role: "admin", has_password: false })).toBe(false);
    expect(passwordSectionShown(config, { role: "platform_staff", has_password: false })).toBe(false);
    // The backend refuses a first password for any account (password_not_set).
    expect(passwordSectionShown({ password_login: "all" } as never, { role: "student", has_password: false })).toBe(false);
    expect(passwordSectionShown({ password_login: "all" } as never, { role: "student", has_password: true })).toBe(true);
  });
});
