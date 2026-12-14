// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { loadPublicConfig } from "./publicConfig";

const GSI_SRC = "https://accounts.google.com/gsi/client";

/**
 * AF-012: the GIS script URL with the page language. Google's docs say the button
 * language follows the browser or the signed-in Google account unless the script is
 * loaded with `hl` *and* the button gets `locale`; with only `locale`, a visitor signed
 * in to an English Google account saw the English button on the Arabic page.
 */
export function gsiScriptSrc(appLocale: string): string {
  return `${GSI_SRC}?hl=${gsiLocale(appLocale)}`;
}

/** The page language as the app set it on <html lang> (e.g. "ar-u-nu-latn", "en"). */
function pageLocale(): string {
  return document.documentElement.lang || "ar";
}

let scriptPromise: Promise<void> | null = null;

/**
 * Loads GIS once, with `hl` from the page language at that moment. A later in-app
 * language switch keeps the script's `hl`; the button's own `locale` still follows it.
 */
function loadGsiScript(appLocale: string = pageLocale()): Promise<void> {
  if (window.google?.accounts?.id) {
    return Promise.resolve();
  }
  if (scriptPromise) return scriptPromise;
  scriptPromise = new Promise((resolve, reject) => {
    const existing = document.querySelector<HTMLScriptElement>(`script[src^="${GSI_SRC}"]`);
    if (existing) {
      existing.addEventListener("load", () => resolve());
      existing.addEventListener("error", () => reject(new Error("gsi load failed")));
      if (window.google?.accounts?.id) resolve();
      return;
    }
    const script = document.createElement("script");
    script.src = gsiScriptSrc(appLocale);
    script.async = true;
    script.defer = true;
    script.onload = () => resolve();
    script.onerror = () => reject(new Error("gsi load failed"));
    document.head.appendChild(script);
  });
  return scriptPromise;
}

export function gsiLocale(appLocale: string): string {
  const base = (appLocale || "en").split("-")[0] ?? "en";
  if (base === "ar" || base === "fr" || base === "en") return base;
  return "en";
}

export interface RenderGoogleButtonOptions {
  onCredential: (credential: string) => void;
  locale: string;
  /** Pixel width; GIS accepts number. */
  width?: number;
}

/** Renders the native GIS button into `el`. No-op (resolves false) if Google login is disabled. */
export async function renderGoogleButton(
  el: HTMLElement,
  options: RenderGoogleButtonOptions,
): Promise<boolean> {
  const { google_client_id } = await loadPublicConfig();
  if (!google_client_id) return false;

  await loadGsiScript(options.locale);
  if (!window.google?.accounts?.id) return false;

  el.innerHTML = "";
  window.google.accounts.id.initialize({
    client_id: google_client_id,
    callback: (response) => {
      if (response.credential) options.onCredential(response.credential);
    },
    ux_mode: "popup",
  });
  window.google.accounts.id.renderButton(el, {
    theme: "outline",
    size: "large",
    shape: "rectangular",
    text: "continue_with",
    width: options.width ?? Math.min(el.clientWidth || 320, 400),
    locale: gsiLocale(options.locale),
  });
  return true;
}

export async function isGoogleLoginEnabled(): Promise<boolean> {
  const { google_client_id } = await loadPublicConfig();
  return Boolean(google_client_id);
}

/** AF-009: the only Calendar scope Afifa asks for (plan D3). */
export const GOOGLE_CALENDAR_SCOPE = "https://www.googleapis.com/auth/calendar.events.owned";

/** AF-035 (plan 5.1): the only Meet permission Afifa asks for. */
export const GOOGLE_MEET_SCOPE = "https://www.googleapis.com/auth/meetings.space.created";

/** Why the permission popup did not give a code. */
export type CalendarCodeErrorReason = "disabled" | "unavailable" | "closed" | "denied";

export class CalendarCodeError extends Error {
  readonly reason: CalendarCodeErrorReason;
  constructor(reason: CalendarCodeErrorReason) {
    super(reason);
    this.reason = reason;
  }
}

/** AF-035: the same error, for any permission popup. */
export { CalendarCodeError as GoogleCodeError };

/** AF-009: load the config and GIS script early so the popup opens inside the click. */
export function preloadCalendarPopup(): void {
  void loadPublicConfig()
    .then(({ google_client_id }) => (google_client_id ? loadGsiScript() : undefined))
    .catch(() => undefined);
}

/** AF-035: the same preload, for the Meet permission. */
export const preloadGooglePopup = preloadCalendarPopup;

/**
 * AF-009 / AF-035: open Google's permission popup (code model) for one scope
 * (`include_granted_scopes`, so an earlier grant is kept) and resolve with the
 * one-time code. The backend exchanges it for tokens.
 */
export async function requestGoogleCode(scope: string, loginHint?: string): Promise<string> {
  const { google_client_id } = await loadPublicConfig();
  if (!google_client_id) throw new CalendarCodeError("disabled");
  await loadGsiScript();
  const oauth2 = window.google?.accounts?.oauth2;
  if (!oauth2) throw new CalendarCodeError("unavailable");
  return new Promise<string>((resolve, reject) => {
    const client = oauth2.initCodeClient({
      client_id: google_client_id,
      scope,
      ux_mode: "popup",
      include_granted_scopes: true,
      ...(loginHint ? { login_hint: loginHint } : {}),
      callback: (response) => {
        if (response.code) resolve(response.code);
        else reject(new CalendarCodeError("denied"));
      },
      error_callback: (err) => {
        reject(new CalendarCodeError(err?.type === "popup_closed" ? "closed" : "unavailable"));
      },
    });
    client.requestCode();
  });
}

/** AF-009: the Calendar permission popup. */
export function requestCalendarCode(loginHint?: string): Promise<string> {
  return requestGoogleCode(GOOGLE_CALENDAR_SCOPE, loginHint);
}

/** AF-035: the Meet permission popup (the Meet scope only). */
export function requestMeetCode(loginHint?: string): Promise<string> {
  return requestGoogleCode(GOOGLE_MEET_SCOPE, loginHint);
}
