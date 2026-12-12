// SPDX-License-Identifier: AGPL-3.0-or-later

import axios from "axios";

/** Error codes the backend returns as `{ "error": code }` from `POST /auth/register`. */
export const REGISTER_ERROR_KEYS: Record<string, string> = {
  registration_closed: "auth.errors.registrationClosed",
  too_many_registrations: "auth.errors.tooManyRegistrations",
  captcha_failed: "auth.errors.captchaFailed",
  captcha_unavailable: "auth.errors.captchaUnavailable",
  invalid_name: "auth.errors.invalidName",
  email_domain_not_allowed: "auth.errors.emailDomainNotAllowed",
  registration_password_disabled: "auth.errors.registrationPasswordDisabled",
};

/** Error codes from Google sign-in (`POST /auth/google`). */
export const GOOGLE_ERROR_KEYS: Record<string, string> = {
  admin_password_only: "auth.errors.adminPasswordOnly",
  registration_closed: "auth.errors.registrationClosed",
  too_many_registrations: "auth.errors.tooManyRegistrations",
  email_domain_not_allowed: "auth.errors.emailDomainNotAllowed",
};

/** Translation key for a Google sign-in error; falls back to the generic one. */
export function googleErrorKey(code: string | undefined | null): string {
  return (code && GOOGLE_ERROR_KEYS[code]) || "auth.errors.invalidGoogleToken";
}

/** The backend error code of a failed request, if it sent one. */
export function registerErrorCode(err: unknown): string | undefined {
  if (!axios.isAxiosError(err)) return undefined;
  const code = (err.response?.data as { error?: unknown } | undefined)?.error;
  return typeof code === "string" ? code : undefined;
}

/** Translation key for a register error; falls back to the generic message. */
export function registerErrorKey(code: string | undefined): string {
  return (code && REGISTER_ERROR_KEYS[code]) || "auth.registerFailed";
}

const DOMAIN_LIKE = /[a-z0-9-]+\.(?:com|net|org|ly|me|io|xyz|ru|tr|co|link|site|top)\b/i;

/** Quick signals that a name is a link or an address (checked while typing). */
export function looksLikeLinkOrEmail(raw: string): boolean {
  const name = raw.trim();
  const lower = name.toLowerCase();
  return (
    lower.includes("http") ||
    lower.includes("www.") ||
    name.includes("://") ||
    name.includes("@") ||
    lower.includes("bit.ly") ||
    lower.includes("t.me")
  );
}

/** A display name: 2-60 characters, no links, no email addresses, no domains. */
export function isValidDisplayName(raw: string): boolean {
  const name = raw.trim();
  const length = Array.from(name).length;
  if (length < 2 || length > 60) return false;
  return !looksLikeLinkOrEmail(name) && !DOMAIN_LIKE.test(name.toLowerCase());
}
