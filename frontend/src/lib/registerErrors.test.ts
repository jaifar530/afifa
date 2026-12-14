// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from "vitest";
import { AxiosError, AxiosHeaders } from "axios";
import {
  isValidDisplayName,
  registerErrorCode,
  registerErrorKey,
  staffLoginErrorKind,
} from "./registerErrors";

function axiosErr(status: number, data: unknown): AxiosError {
  const headers = new AxiosHeaders();
  return new AxiosError("fail", "ERR", undefined, undefined, {
    status,
    statusText: "",
    headers,
    config: { headers },
    data,
  });
}

describe("register errors", () => {
  it("maps every backend code to its message key", () => {
    const codes: Record<string, string> = {
      registration_closed: "auth.errors.registrationClosed",
      too_many_registrations: "auth.errors.tooManyRegistrations",
      captcha_failed: "auth.errors.captchaFailed",
      captcha_unavailable: "auth.errors.captchaUnavailable",
      invalid_name: "auth.errors.invalidName",
      email_domain_not_allowed: "auth.errors.emailDomainNotAllowed",
    };
    for (const [code, key] of Object.entries(codes)) {
      expect(registerErrorKey(registerErrorCode(axiosErr(400, { error: code })))).toBe(key);
    }
  });

  it("reads the code of a `{ message, code }` refusal (AF-031 user delete)", () => {
    expect(registerErrorCode(axiosErr(409, { message: "x", code: "user_has_history" }))).toBe("user_has_history");
    expect(registerErrorCode(axiosErr(403, { error: "account_locked", code: "other" }))).toBe("account_locked");
  });

  it("falls back to the generic message", () => {
    expect(registerErrorKey(registerErrorCode(axiosErr(409, "conflict")))).toBe("auth.registerFailed");
    expect(registerErrorKey(registerErrorCode(new Error("network")))).toBe("auth.registerFailed");
    expect(registerErrorKey("something_new")).toBe("auth.registerFailed");
  });

  it("checks display names", () => {
    expect(isValidDisplayName("فاطمة")).toBe(true);
    expect(isValidDisplayName("Aisha Al-Harthi")).toBe(true);
    expect(isValidDisplayName("ف")).toBe(false);
    expect(isValidDisplayName("x".repeat(61))).toBe(false);
    expect(isValidDisplayName("visit http://spam")).toBe(false);
    expect(isValidDisplayName("me@example.com")).toBe(false);
    expect(isValidDisplayName("cheap-pills.xyz")).toBe(false);
    expect(isValidDisplayName("join t.me/abc")).toBe(false);
  });
});

describe("staff sign-in errors", () => {
  it("shows the staff-only hint on any 401", () => {
    expect(staffLoginErrorKind(axiosErr(401, { error: "unauthorized" }))).toBe("unauthorized");
    expect(staffLoginErrorKind(axiosErr(401, ""))).toBe("unauthorized");
    expect(staffLoginErrorKind(axiosErr(403, { error: "use_google_login" }))).toBe("unauthorized");
  });

  it("reports the attempt limit and other failures", () => {
    expect(staffLoginErrorKind(axiosErr(429, { error: "too_many_attempts" }))).toBe("tooMany");
    expect(staffLoginErrorKind(axiosErr(500, { error: "server_error" }))).toBe("failed");
    expect(staffLoginErrorKind(axiosErr(400, { error: "bad_request" }))).toBe("failed");
    expect(staffLoginErrorKind(new Error("network"))).toBe("failed");
  });
});
