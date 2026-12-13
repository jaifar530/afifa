// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024: the university e-mail step of sign-up (study R12, D17-D19).
// `GET /api/me/university-email` (state), `POST .../code` {email} (send a
// code), `POST .../verify` {code} (answers the signed-in user). Admin:
// `POST /api/admin/users/{id}/university-email/verify` {email?}.

import axios from "axios";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { userKeys, universityEmailKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";
import type { User, UserPublic } from "../types";

export interface UniversityEmailStatus {
  required: boolean;
  check_enabled: boolean;
  applies: boolean;
  institution: { code: string; name_ar: string | null; name_en: string | null } | null;
  /** Her institution's domains: the hint under the address field. */
  domains: string[];
  email: string | null;
  verified: boolean;
  verified_at: string | null;
  verified_by_admin: boolean;
  /** The code waiting to be entered. */
  pending: { email: string; expires_at: string; attempts_left: number } | null;
  /** When a new code may be asked for; null: now. */
  resend_at: string | null;
  codes_left_today: number;
  code_ttl_minutes: number;
  resend_after_seconds: number;
}

/** The refusal codes the server sends (`{"code": ...}`), each with its message. */
export const UNIVERSITY_EMAIL_ERROR_CODES = [
  "invalid_email",
  "wrong_domain",
  "email_taken",
  "resend_too_soon",
  "daily_code_limit",
  "no_code",
  "invalid_code",
  "code_expired",
  "code_wrong",
  "code_used",
  "too_many_attempts",
  "not_required",
  "already_verified",
  "not_student",
] as const;

export type UniversityEmailErrorCode = (typeof UNIVERSITY_EMAIL_ERROR_CODES)[number];

export interface UniversityEmailError {
  code: UniversityEmailErrorCode | null;
  /** `retry_after` of `resend_too_soon`, in seconds. */
  retryAfter: number | null;
  /** `attempts_left` of `code_wrong`. */
  attemptsLeft: number | null;
}

/** Reads the refusal of a university e-mail call. */
export function universityEmailError(err: unknown): UniversityEmailError {
  if (!axios.isAxiosError(err)) return { code: null, retryAfter: null, attemptsLeft: null };
  const data = (err.response?.data ?? {}) as { code?: unknown; error?: unknown; retry_after?: unknown; attempts_left?: unknown };
  const raw = typeof data.code === "string" ? data.code : typeof data.error === "string" ? data.error : null;
  const code = raw && (UNIVERSITY_EMAIL_ERROR_CODES as readonly string[]).includes(raw) ? (raw as UniversityEmailErrorCode) : null;
  return {
    code,
    retryAfter: typeof data.retry_after === "number" ? data.retry_after : null,
    attemptsLeft: typeof data.attempts_left === "number" ? data.attempts_left : null,
  };
}

/** `universityEmail.errors.<code>` or the generic message key. */
export function universityEmailErrorKey(err: unknown): string {
  const { code } = universityEmailError(err);
  return code ? `universityEmail.errors.${code}` : "universityEmail.errors.generic";
}

/** Seconds until `resendAt` (0 when it has passed or is absent). */
export function secondsUntil(resendAt: string | null | undefined, now: number = Date.now()): number {
  if (!resendAt) return 0;
  const at = Date.parse(resendAt);
  if (Number.isNaN(at)) return 0;
  return Math.max(0, Math.ceil((at - now) / 1000));
}

/** Arabic-Indic digits typed on an Arabic keyboard become ASCII; anything else is dropped; at most 6. */
export function normalizeCodeInput(raw: string): string {
  let out = "";
  for (const ch of raw) {
    const c = ch.codePointAt(0) ?? 0;
    if (c >= 0x30 && c <= 0x39) out += ch;
    else if (c >= 0x660 && c <= 0x669) out += String(c - 0x660);
    else if (c >= 0x6f0 && c <= 0x6f9) out += String(c - 0x6f0);
  }
  return out.slice(0, 6);
}

export function useUniversityEmailStatus(enabled = true) {
  return useQuery({
    queryKey: universityEmailKeys.mine(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<UniversityEmailStatus>("me/university-email", { signal });
      return data;
    },
    enabled,
  });
}

type Callbacks<T> = {
  onSuccess?: (value: T) => void;
  onError?: (message: string, err: unknown) => void;
};

export function useRequestUniversityCode({ onSuccess, onError }: Callbacks<UniversityEmailStatus> = {}) {
  return useApiMutation<UniversityEmailStatus, string>({
    mutationFn: async (email) => {
      const { data } = await api.post<UniversityEmailStatus>("me/university-email/code", { email });
      return data;
    },
    invalidates: [universityEmailKeys.all],
    onSuccess: (status) => onSuccess?.(status),
    onError: (message, err) => onError?.(message, err),
  });
}

export function useVerifyUniversityCode({ onSuccess, onError }: Callbacks<User> = {}) {
  return useApiMutation<User, string>({
    mutationFn: async (code) => {
      const { data } = await api.post<User>("me/university-email/verify", { code });
      return data;
    },
    invalidates: [universityEmailKeys.all],
    onSuccess: (user) => onSuccess?.(user),
    onError: (message, err) => onError?.(message, err),
  });
}

/** Admin: confirm a student by hand (audit row on the server). */
export function useAdminVerifyUniversityEmail(userId: string, { onSuccess, onError }: Callbacks<UserPublic> = {}) {
  return useApiMutation<UserPublic, { email?: string | null }>({
    mutationFn: async (input) => {
      const body = input.email?.trim() ? { email: input.email.trim() } : {};
      const { data } = await api.post<UserPublic>(
        `admin/users/${encodeURIComponent(userId)}/university-email/verify`,
        body,
      );
      return data;
    },
    invalidates: [userKeys.detail(userId), userKeys.lists()],
    onSuccess: (user) => onSuccess?.(user),
    onError: (message, err) => onError?.(message, err),
  });
}

/**
 * Fix pass 1 (finding 4): the admin moves a student to another institution
 * (`PUT /api/admin/users/{id}/institution`). A change clears a verified
 * university address and writes an `institution_changed` audit row. A
 * student still in the step cannot do this herself when the new institution
 * checks no e-mail (`institution_change_needs_admin`).
 */
export function useAdminSetInstitution(userId: string, { onSuccess, onError }: Callbacks<UserPublic> = {}) {
  return useApiMutation<UserPublic, string>({
    mutationFn: async (code) => {
      const { data } = await api.put<UserPublic>(`admin/users/${encodeURIComponent(userId)}/institution`, {
        university_code: code,
      });
      return data;
    },
    invalidates: [userKeys.detail(userId), userKeys.lists()],
    onSuccess: (user) => onSuccess?.(user),
    onError: (message, err) => onError?.(message, err),
  });
}
