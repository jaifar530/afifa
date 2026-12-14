// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from "vitest";
import { emailManagedByGoogle } from "./accountEmail";

describe("e-mail managed by Google", () => {
  it("locks the e-mail of teachers and students who sign in with Google", () => {
    expect(emailManagedByGoogle({ role: "student", has_password: false })).toBe(true);
    expect(emailManagedByGoogle({ role: "teacher", has_password: false })).toBe(true);
  });

  it("leaves password accounts editable; AF-031: a super admin without a password is Google's too", () => {
    expect(emailManagedByGoogle({ role: "admin", has_password: false })).toBe(true);
    expect(emailManagedByGoogle({ role: "admin", has_password: true })).toBe(false);
    expect(emailManagedByGoogle({ role: "student", has_password: true })).toBe(false);
    expect(emailManagedByGoogle(null)).toBe(false);
  });
});
