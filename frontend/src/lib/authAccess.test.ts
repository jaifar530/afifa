// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from "vitest";
import ar from "../i18n/locales/ar.json";
import en from "../i18n/locales/en.json";
import fr from "../i18n/locales/fr.json";
import { passwordLoginAllowed, type PublicConfig } from "./publicConfig";
import { GOOGLE_ERROR_KEYS, googleErrorKey, registerErrorKey } from "./registerErrors";

const staffOnly: PublicConfig = {
  google_client_id: "id",
  password_login: "staff_only",
  password_registration: false,
  male_registration_open: false,
  teacher_signup: false,
};

function lookup(dict: unknown, key: string): unknown {
  return key.split(".").reduce<unknown>(
    (node, part) => (node && typeof node === "object" ? (node as Record<string, unknown>)[part] : undefined),
    dict,
  );
}

describe("password sign-in access", () => {
  it("is for admins only unless the server allows every role", () => {
    expect(passwordLoginAllowed(staffOnly, "admin")).toBe(true);
    expect(passwordLoginAllowed(staffOnly, "teacher")).toBe(false);
    expect(passwordLoginAllowed(staffOnly, "student")).toBe(false);
    expect(passwordLoginAllowed({ ...staffOnly, password_login: "all" }, "student")).toBe(true);
    // Config not loaded yet: only admins.
    expect(passwordLoginAllowed(null, "teacher")).toBe(false);
    expect(passwordLoginAllowed(null, "admin")).toBe(true);
  });
});

describe("AF-012 error messages", () => {
  it("maps Google sign-in codes, with a generic fallback", () => {
    expect(googleErrorKey("admin_password_only")).toBe("auth.errors.adminPasswordOnly");
    expect(googleErrorKey("account_linked_elsewhere")).toBe("auth.errors.accountLinkedElsewhere");
    expect(googleErrorKey("registration_closed")).toBe("auth.errors.registrationClosed");
    expect(googleErrorKey("something_else")).toBe("auth.errors.invalidGoogleToken");
    expect(googleErrorKey(undefined)).toBe("auth.errors.invalidGoogleToken");
    expect(registerErrorKey("registration_password_disabled")).toBe(
      "auth.errors.registrationPasswordDisabled",
    );
  });

  it("has every new key in Arabic, English and French, inside auth", () => {
    const keys = [
      ...Object.values(GOOGLE_ERROR_KEYS),
      "auth.errors.registrationPasswordDisabled",
      "auth.errors.tooManyAttempts",
      "auth.errors.useGoogleLoginStaff",
      "auth.googleUnavailable",
      "auth.staffLogin.title",
      "profile.emailManagedByGoogle",
    ];
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      for (const key of keys) {
        const value = lookup(dict, key);
        expect(typeof value === "string" && value.length > 0, `${lang}: ${key}`).toBe(true);
      }
    }
  });
});
