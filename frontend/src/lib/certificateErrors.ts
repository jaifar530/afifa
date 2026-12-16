// SPDX-License-Identifier: AGPL-3.0-or-later

/**
 * AF-018: messages for certificate errors. The server answers
 * `{ "error": code }` (+ `path` for `certificate_invalid_doc`); some answers
 * also carry `code`. `userFacingApiError` reads only `code` and turns any
 * unmatched 409 into "email exists", so certificate screens use this instead.
 */

import axios from "axios";

/** Error codes of plan section 8.3, each with a `certificates.errors.<code>` string. */
export const CERTIFICATE_ERROR_CODES = [
  "certificate_ijazah_wording",
  "certificate_unknown_placeholder",
  "certificate_invalid_doc",
  "certificate_template_conflict",
  "certificate_template_not_published",
  "certificate_name_incomplete",
  "certificate_duplicate",
  "certificate_asset_in_use",
  "certificate_asset_too_large",
  "certificate_asset_invalid",
  "certificate_not_verifiable",
  // AF-024 phase D (D36): an attendance certificate of a course series.
  "attendance_open",
  "attendance_below_required",
  // AF-047: the hand-over («التسليم») and the switches of «صلاحيات الأدوار».
  "certificate_release_too_many_emails",
  "certificate_release_selector",
  "certificate_release_ids_limit",
  "permission_disabled",
] as const;

/** Generic fallbacks, also under `certificates.errors.*`. */
export const CERTIFICATE_GENERIC_ERRORS = [
  "generic",
  "conflict",
  "gone",
  "not_found",
  "forbidden",
  "rate_limited",
  "network",
  "too_large",
] as const;

type ErrorBody = {
  error?: unknown;
  code?: unknown;
  path?: unknown;
  students?: unknown;
  sessions?: unknown;
  max?: unknown;
  waiting?: unknown;
};

function bodyOf(err: unknown): ErrorBody | null {
  if (!axios.isAxiosError(err)) return null;
  const data = err.response?.data;
  return data && typeof data === "object" && !(typeof Blob !== "undefined" && data instanceof Blob)
    ? (data as ErrorBody)
    : null;
}

/** The server's error code (`error`, else `code`), or null. */
export function apiErrorCode(err: unknown): string | null {
  const body = bodyOf(err);
  if (!body) return null;
  if (typeof body.error === "string") return body.error;
  if (typeof body.code === "string") return body.code;
  return null;
}

export function apiErrorStatus(err: unknown): number | null {
  return axios.isAxiosError(err) ? (err.response?.status ?? null) : null;
}

/** Student ids named by a `409 certificate_duplicate`. */
export function duplicateStudentIds(err: unknown): string[] {
  const students = bodyOf(err)?.students;
  return Array.isArray(students) ? students.filter((s): s is string => typeof s === "string") : [];
}

/** An i18n key (and its values) for an error from a certificate endpoint. */
export function certificateErrorKey(err: unknown): { key: string; values?: Record<string, string> } {
  const code = apiErrorCode(err);
  if (code && (CERTIFICATE_ERROR_CODES as readonly string[]).includes(code)) {
    const body = bodyOf(err);
    if (code === "attendance_open") {
      const n = Array.isArray(body?.sessions) ? body.sessions.length : 0;
      return { key: `certificates.errors.${code}`, values: { count: String(n) } };
    }
    if (code === "attendance_below_required") {
      const list = Array.isArray(body?.students) ? (body.students as { required?: unknown }[]) : [];
      const required = typeof list[0]?.required === "number" ? String(list[0].required) : "";
      return { key: `certificates.errors.${code}`, values: { count: String(list.length), required } };
    }
    if (code === "certificate_release_too_many_emails" || code === "certificate_release_ids_limit") {
      const num = (v: unknown) => (typeof v === "number" ? String(v) : "");
      return { key: `certificates.errors.${code}`, values: { max: num(body?.max), waiting: num(body?.waiting) } };
    }
    const path = body?.path;
    return { key: `certificates.errors.${code}`, values: { path: typeof path === "string" ? path : "" } };
  }
  if (axios.isAxiosError(err)) {
    if (axios.isCancel(err)) return { key: "certificates.errors.generic" };
    const status = err.response?.status;
    if (!err.response) return { key: "certificates.errors.network" };
    if (status === 409) return { key: "certificates.errors.conflict" };
    if (status === 410) return { key: "certificates.errors.gone" };
    if (status === 404) return { key: "certificates.errors.not_found" };
    if (status === 403) return { key: "certificates.errors.forbidden" };
    if (status === 413) return { key: "certificates.errors.too_large" };
    if (status === 429) return { key: "certificates.errors.rate_limited" };
  }
  return { key: "certificates.errors.generic" };
}

type TFn = (key: string, options?: Record<string, unknown>) => string;

/** The message for an error, translated with the screen's `t`. */
export function certificateErrorMessage(t: TFn, err: unknown): string {
  const { key, values } = certificateErrorKey(err);
  return values ? t(key, values) : t(key);
}

/** True for a request cancelled by an AbortController (a newer preview replaced it). */
export function isCancelled(err: unknown): boolean {
  return axios.isCancel(err) || (err instanceof DOMException && err.name === "AbortError");
}
