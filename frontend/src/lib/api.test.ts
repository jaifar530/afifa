// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from "vitest";
import { shouldRedirectToLoginOn401 } from "./api";

describe("AF-012 401 handling", () => {
  it("keeps a refused sign-in on its own page", () => {
    expect(shouldRedirectToLoginOn401("/staff-login", "auth/login")).toBe(false);
    expect(shouldRedirectToLoginOn401("/login", "auth/google")).toBe(false);
    expect(shouldRedirectToLoginOn401("/register", "auth/google")).toBe(false);
  });

  it("does not treat a credential check elsewhere as an expired session", () => {
    expect(shouldRedirectToLoginOn401("/somewhere", "auth/login")).toBe(false);
    expect(shouldRedirectToLoginOn401("/somewhere", "/auth/google")).toBe(false);
  });

  it("sends an expired session to /login", () => {
    expect(shouldRedirectToLoginOn401("/profile", "auth/me")).toBe(true);
    expect(shouldRedirectToLoginOn401("/rooms/1", "rooms/1")).toBe(true);
    expect(shouldRedirectToLoginOn401("/profile", undefined)).toBe(true);
  });
});
