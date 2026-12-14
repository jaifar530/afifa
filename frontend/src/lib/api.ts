// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import axios from "axios";
import i18n from "../i18n";
import { loginPathFor } from "./safeNext";

/** Maps axios errors to localized messages (prefers API `code` then `message`). */
export function userFacingApiError(err: unknown, fallbackKey = "errors.generic"): string {
  if (!axios.isAxiosError(err)) return i18n.t(fallbackKey);
  // axios marks both client-side timeouts and explicit aborts as `ERR_CANCELED` /
  // `ECONNABORTED`. Treat the timeout case as a network error so the user sees a
  // retry-friendly message instead of "errors.generic".
  if (err.code === "ECONNABORTED") return i18n.t("errors.timeout");
  const status = err.response?.status;
  const data = err.response?.data as { message?: string; code?: string } | undefined;
  if (data?.code) {
    const key = `errors.${data.code}`;
    if (i18n.exists(key)) return i18n.t(key);
  }
  if (typeof data?.message === "string" && data.message.trim()) {
    return data.message.trim();
  }
  if (status === 409) return i18n.t("errors.duplicateEmail");
  if (status === 403) return i18n.t("errors.noPermission");
  if (status === 400) return i18n.t("errors.badRequest");
  if (status === 401) return i18n.t("errors.sessionExpired");
  if (status === 404) return i18n.t("errors.not_found");
  if (status === 500) return i18n.t("errors.serverDown");
  if (status === 503) return i18n.t("errors.serviceUnavailable");
  if (!err.response) return i18n.t("errors.network");
  return i18n.t(fallbackKey);
}

/**
 * API base URL (must end with `/api`, no trailing slash).
 * - Dev: default is same-origin `/api` so another device on the LAN can open `http://<this-machine>:5173`
 *   and hit the Vite proxy → backend (127.0.0.1 is wrong from a remote browser).
 * - To bypass the proxy and talk to Axum directly on this machine: `VITE_API_BASE_URL=http://127.0.0.1:3000/api`
 * - Prod: same-origin `/api` or set `VITE_API_BASE_URL`.
 */
export function getApiBaseUrl(): string {
  const fromEnv = import.meta.env.VITE_API_BASE_URL?.trim();
  if (fromEnv) {
    return fromEnv.replace(/\/+$/, "");
  }
  return "/api";
}

/** Default request timeout in ms. Long enough for slow uploads, short enough to surface hangs. */
const DEFAULT_TIMEOUT_MS = 30_000;

export const api = axios.create({
  baseURL: getApiBaseUrl(),
  timeout: DEFAULT_TIMEOUT_MS,
  headers: {
    "Content-Type": "application/json",
  },
});

api.interceptors.request.use((config) => {
  const token = localStorage.getItem("miqraa_token");
  if (token) {
    config.headers.Authorization = `Bearer ${token}`;
  }
  return config;
});

/** Pages where a 401 is an answer to typed credentials, not an expired session. */
const SIGN_IN_PAGES = new Set(["/login", "/register", "/staff-login"]);

/**
 * AF-012: a 401 sends the user to /login only when a session expired. A refused
 * sign-in (wrong password at /staff-login, a teacher trying the staff page) must
 * stay on its page so the page can show its message.
 */
export function shouldRedirectToLoginOn401(path: string, requestUrl: string | undefined): boolean {
  if (SIGN_IN_PAGES.has(path)) return false;
  const url = (requestUrl ?? "").replace(/^\/+/, "");
  return !url.startsWith("auth/login") && !url.startsWith("auth/google");
}

/**
 * AF-030: a 401 on a stored but expired sign-in. Forgets the token and, unless
 * the 401 answers typed credentials, sends the user to /login with the page she
 * was on as `?next=` (when it is a safe in-app path).
 */
export function handleUnauthorized(
  requestUrl: string | undefined,
  location: Pick<Location, "pathname" | "search"> = window.location,
): void {
  localStorage.removeItem("miqraa_token");
  if (shouldRedirectToLoginOn401(location.pathname, requestUrl)) {
    loginNavigation.go(loginPathFor(`${location.pathname}${location.search}`));
  }
}

/** Full-page move to the sign-in page (replaceable in tests). */
export const loginNavigation = {
  go(href: string): void {
    window.location.href = href;
  },
};

api.interceptors.response.use(
  (response) => response,
  (error) => {
    if (error.response?.status === 401) {
      handleUnauthorized(error.config?.url);
    }
    return Promise.reject(error);
  },
);
