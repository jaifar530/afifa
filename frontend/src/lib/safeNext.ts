// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import type { User } from "../types";

export const SHARE_NEXT_KEY = "share_next";
/** Live session path allowed while profile_completion_pending (share join deferral). */
export const PROFILE_DEFER_LIVE_KEY = "profile_defer_live";
/** User chose أكمل لاحقًا — skip bouncing back to profile after share-accept. */
export const PROFILE_DEFER_OPTED_KEY = "profile_defer_opted";

/** Accept only same-origin relative paths (single leading slash). */
export function safeNext(raw: string | null | undefined): string | null {
  if (!raw) return null;
  const trimmed = raw.trim();
  if (!trimmed.startsWith("/") || trimmed.startsWith("//")) return null;
  // Browsers read `/\host` as `//host` (another site).
  if (trimmed.startsWith("/\\")) return null;
  if (/^https?:/i.test(trimmed)) return null;
  // No control characters (a tab or newline can hide a second slash).
  for (let i = 0; i < trimmed.length; i += 1) {
    const code = trimmed.charCodeAt(i);
    if (code < 0x20 || code === 0x7f) return null;
  }
  return trimmed;
}

/** Sign-in pages: never a place to come back to. */
const AUTH_PATHS = ["/login", "/register", "/staff-login", "/forgot-password", "/reset-password", "/verify-email"];

/**
 * AF-030 (plan 3.3): where a visitor without a valid sign-in is sent. The page
 * she wanted rides along as `?next=` when it is a safe in-app path, so the
 * sign-in brings her back (e.g. to her join link `/j/<code>`).
 */
export function loginPathFor(pathWithSearch: string | null | undefined): string {
  const next = safeNext(pathWithSearch);
  if (!next || next === "/") return "/login";
  const path = next.split(/[?#]/)[0] ?? "";
  if (AUTH_PATHS.some((p) => path === p || path.startsWith(`${p}/`))) return "/login";
  return `/login?next=${encodeNext(next)}`;
}

/** `encodeURIComponent`, keeping `/` readable (`/login?next=/j/k7m2-p9xd`). */
export function encodeNext(next: string): string {
  return encodeURIComponent(next).replace(/%2F/gi, "/");
}

/** AF-030: the join link page, `/j/<code>`. */
export function isJoinLinkPath(pathname: string): boolean {
  return /^\/j\/[^/]+\/?$/.test(pathname);
}

/** Deep links the onboarding guards keep and open after their step. */
export function isReturnLink(pathname: string): boolean {
  return (
    pathname.startsWith("/share/") || /^\/sessions\/[^/]+\/live\/?$/.test(pathname) || isJoinLinkPath(pathname)
  );
}

export function stashShareNext(raw: string | null | undefined): void {
  const next = safeNext(raw);
  if (next) {
    sessionStorage.setItem(SHARE_NEXT_KEY, next);
  }
}

export function consumeShareNext(): string | null {
  const next = safeNext(sessionStorage.getItem(SHARE_NEXT_KEY));
  sessionStorage.removeItem(SHARE_NEXT_KEY);
  return next;
}

export function peekShareNext(): string | null {
  return safeNext(sessionStorage.getItem(SHARE_NEXT_KEY));
}

/** Allow staying on a live session while profile completion is still pending. */
export function stashProfileDeferLive(raw: string | null | undefined): void {
  const next = safeNext(raw);
  if (next && /^\/sessions\/[^/]+\/live\/?$/.test(next.split("?")[0] ?? "")) {
    sessionStorage.setItem(PROFILE_DEFER_LIVE_KEY, next.split("?")[0]!);
  }
}

export function peekProfileDeferLive(): string | null {
  return safeNext(sessionStorage.getItem(PROFILE_DEFER_LIVE_KEY));
}

export function clearProfileDeferLive(): void {
  sessionStorage.removeItem(PROFILE_DEFER_LIVE_KEY);
}

/** AF-030 (review M2): the join link she chose «أكمل لاحقًا» for, in this
 * tab's session. The profile gate lets it (and the live page it leads to)
 * through, as it does for a share link's live page. */
export const PROFILE_DEFER_JOIN_KEY = "profile_defer_join";

export function stashProfileDeferJoin(raw: string | null | undefined): void {
  const next = safeNext(raw);
  const path = next?.split(/[?#]/)[0] ?? "";
  if (next && isJoinLinkPath(path)) sessionStorage.setItem(PROFILE_DEFER_JOIN_KEY, path);
}

export function peekProfileDeferJoin(): string | null {
  return safeNext(sessionStorage.getItem(PROFILE_DEFER_JOIN_KEY));
}

export function markProfileDeferOpted(): void {
  sessionStorage.setItem(PROFILE_DEFER_OPTED_KEY, "1");
}

export function consumeProfileDeferOpted(): boolean {
  const opted = sessionStorage.getItem(PROFILE_DEFER_OPTED_KEY) === "1";
  if (opted) sessionStorage.removeItem(PROFILE_DEFER_OPTED_KEY);
  return opted;
}

/** Extract share token from a `/share/{token}` next path. */
export function shareTokenFromNext(raw: string | null | undefined): string | null {
  const next = safeNext(raw);
  if (!next?.startsWith("/share/")) return null;
  const token = next.slice("/share/".length).split("/")[0]?.trim();
  if (!token || !/^[A-Za-z0-9_-]+$/.test(token)) return null;
  return token;
}

/** Resolve share token from URL `?next=` or stashed share next after teaser CTA. */
export function resolveShareTokenForRegister(searchNext: string | null): string | null {
  const fromUrl = shareTokenFromNext(searchNext);
  if (fromUrl) return fromUrl;
  return shareTokenFromNext(sessionStorage.getItem(SHARE_NEXT_KEY));
}

export function navigateAfterAuth(navigate: (path: string, opts?: { replace?: boolean }) => void): boolean {
  const next = consumeShareNext();
  if (next) {
    navigate(next, { replace: true });
    return true;
  }
  return false;
}

/** After login/register: honor onboarding guards before consuming share_next.
 * Order (AF-017): the four-part name step, then the demographics step, then
 * (AF-024) the university e-mail step, then the link. */
export function finishAuthNavigation(
  navigate: (path: string, opts?: { replace?: boolean }) => void,
  user: User,
): void {
  if (user.name_parts_pending) {
    navigate("/profile/name", { replace: true });
    return;
  }
  if (user.profile_completion_pending) {
    navigate("/profile/complete", { replace: true });
    return;
  }
  if (user.university_email_required === true) {
    navigate("/profile/university-email", { replace: true });
    return;
  }
  if (!navigateAfterAuth(navigate)) {
    navigate("/", { replace: true });
  }
}
