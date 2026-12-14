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
  teacher_signup_closed: "auth.errors.teacherSignupClosed",
};

/**
 * AF-031: refusals of the endpoints that write another account (edit, delete,
 * e-mails, role): the rank rule and the delete of an account with history.
 */
export const ACCOUNT_ERROR_KEYS: Record<string, string> = {
  account_locked: "users.accountErrors.accountLocked",
  user_has_history: "users.accountErrors.userHasHistory",
};

/** Error codes from Google sign-in (`POST /auth/google`). */
export const GOOGLE_ERROR_KEYS: Record<string, string> = {
  admin_password_only: "auth.errors.adminPasswordOnly",
  account_linked_elsewhere: "auth.errors.accountLinkedElsewhere",
  registration_closed: "auth.errors.registrationClosed",
  too_many_registrations: "auth.errors.tooManyRegistrations",
  email_domain_not_allowed: "auth.errors.emailDomainNotAllowed",
  teacher_signup_closed: "auth.errors.teacherSignupClosed",
};

/** Translation key for a Google sign-in error; falls back to the generic one. */
export function googleErrorKey(code: string | undefined | null): string {
  return (code && GOOGLE_ERROR_KEYS[code]) || "auth.errors.invalidGoogleToken";
}

/** The backend error code of a failed request, if it sent one. */
export function registerErrorCode(err: unknown): string | undefined {
  if (!axios.isAxiosError(err)) return undefined;
  const data = err.response?.data as { error?: unknown; code?: unknown } | undefined;
  // Most refusals carry the code in `error`; a few (e.g. `DELETE /api/users/{id}`,
  // AF-031 `user_has_history`) send `{ message, code }`.
  const code = typeof data?.error === "string" ? data.error : data?.code;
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

/** What the staff sign-in page shows after a failed `POST /auth/login`. */
export type StaffLoginErrorKind = "unauthorized" | "tooMany" | "failed";

/**
 * The backend answers the same `401` for a wrong password, an unknown e-mail
 * and an account that signs in with Google, so every 401 gets the "staff only,
 * others use Google" hint next to the generic message.
 */
export function staffLoginErrorKind(err: unknown): StaffLoginErrorKind {
  if (!axios.isAxiosError(err)) return "failed";
  const code = registerErrorCode(err);
  if (err.response?.status === 429 || code === "too_many_attempts") return "tooMany";
  // `use_google_login` came from older backends (400/403).
  if (err.response?.status === 401 || code === "use_google_login") return "unauthorized";
  return "failed";
}
