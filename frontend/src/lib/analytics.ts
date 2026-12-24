// SPDX-License-Identifier: AGPL-3.0-or-later

/**
 * AF-058: consent-first Google Analytics (GA4) for the app.
 *
 * - gtag.js is loaded only after the visitor accepts (ConsentBanner). Consent Mode v2 starts with
 *   everything denied; analytics_storage is granted with consent; ad_storage, ad_user_data and
 *   ad_personalization are never granted. Google signals and ad personalisation are off.
 * - The choice lives in localStorage under CONSENT_KEY, the same key the static pages use
 *   (deploy/afifa/landing/site/landing/consent.js), so a visitor answers once for the whole site.
 * - No personal data: page views carry the route template (`/sessions/:id/students/:studentId`),
 *   never the real path, query or hash, and never document.title. No user id, name or e-mail.
 * - Nothing at all is sent from a live room or the demo room (LIVE_ROUTES, the same routes that hide
 *   the support button: SUPPORT_HIDDEN_ON; a test keeps the two equal).
 * - Runs only on afifa.om; on any other host (local stack, the recording clone) it stays silent and
 *   shows no banner, unless localStorage afifa_analytics_test = "1".
 */

import { matchPath } from "react-router-dom";

/** GA4 measurement ID of the property "afifa.om" (public by nature). */
export const GA_MEASUREMENT_ID = "G-0RGC3KVKYB";
export const CONSENT_KEY = "afifa_analytics_consent";
export const ANALYTICS_TEST_KEY = "afifa_analytics_test";
const CHANGE_EVENT = "afifa-consent-change";
const OPEN_EVENT = "afifa-consent-open";
const DISABLE_FLAG = `ga-disable-${GA_MEASUREMENT_ID}`;

export type Consent = "granted" | "denied";

type GtagWindow = Window & { dataLayer?: unknown[]; [flag: string]: unknown };
const win = (): GtagWindow => window as unknown as GtagWindow;

// eslint-disable-next-line @typescript-eslint/no-unused-vars
function gtag(..._args: unknown[]): void {
  const w = win();
  w.dataLayer = w.dataLayer || [];
  // gtag.js reads `arguments` objects from the data layer, not arrays.
  // eslint-disable-next-line prefer-rest-params
  w.dataLayer.push(arguments);
}

/** The live site only. Not `*.afifa.om`: the practice site test.afifa.om runs this same build. */
export function isAnalyticsHost(hostname: string): boolean {
  return /^(www\.)?afifa\.om$/.test(hostname);
}

/** True where analytics may run at all: afifa.om, or a tester's browser that opted in. */
export function analyticsAllowedHere(): boolean {
  if (isAnalyticsHost(window.location.hostname)) return true;
  try {
    return window.localStorage.getItem(ANALYTICS_TEST_KEY) === "1";
  } catch {
    return false;
  }
}

export function readConsent(): Consent | null {
  try {
    const v = window.localStorage.getItem(CONSENT_KEY);
    return v === "granted" || v === "denied" ? v : null;
  } catch {
    return null;
  }
}

/** Saves the visitor's choice and applies it at once. */
export function setConsent(value: Consent): void {
  try {
    window.localStorage.setItem(CONSENT_KEY, value);
  } catch {
    /* private mode: the choice lasts for this page only */
  }
  applyConsent();
  window.dispatchEvent(new Event(CHANGE_EVENT));
}

/** For useSyncExternalStore: fires on a choice here or in another tab (or on a static page). */
export function subscribeConsent(cb: () => void): () => void {
  const onStorage = (e: StorageEvent) => {
    if (e.key === CONSENT_KEY) {
      applyConsent();
      cb();
    }
  };
  window.addEventListener(CHANGE_EVENT, cb);
  window.addEventListener("storage", onStorage);
  return () => {
    window.removeEventListener(CHANGE_EVENT, cb);
    window.removeEventListener("storage", onStorage);
  };
}

/** Opens the consent banner again (profile menu «خيارات الإحصاءات»). */
export function openConsentSettings(): void {
  window.dispatchEvent(new Event(OPEN_EVENT));
}
export function onConsentSettingsOpen(cb: () => void): () => void {
  window.addEventListener(OPEN_EVENT, cb);
  return () => window.removeEventListener(OPEN_EVENT, cb);
}

/** The live session room and the demo room. */
export const LIVE_ROUTES = ["/sessions/:id/live", "/demo"];

/** A live room or the demo room: no banner and no hit of any kind. */
export function isLiveRoute(pathname: string): boolean {
  return LIVE_ROUTES.some((pattern) => matchPath(pattern, pathname) !== null);
}

/** The route template of a match list: `/sessions/:sessionId/students/:studentId`. */
export function routeTemplate(matches: ReadonlyArray<{ route: { path?: string } }>): string | null {
  if (matches.length === 0) return null;
  let out = "";
  for (const m of matches) {
    const p = m.route.path;
    if (!p) continue;
    if (p.startsWith("/")) out = p;
    else out = `${out.replace(/\/$/, "")}/${p}`;
  }
  return out || "/";
}

/**
 * The template for a router state, or null when no route really matches the path (the router then
 * still lists the root routes, for its error page).
 */
export function templateForState(state: {
  location: { pathname: string };
  matches: ReadonlyArray<{ route: { path?: string } }>;
}): string | null {
  const t = routeTemplate(state.matches);
  if (!t) return null;
  return matchPath({ path: t, end: true }, state.location.pathname) ? t : null;
}

/** Shown for a path no route matches (never the raw path, which may hold a token). */
export const UNMATCHED_TEMPLATE = "/(unknown)";

// ---- the tag ---------------------------------------------------------------------------------

let defaultsSet = false;
let loaded = false;
let currentTemplate: string | null = null;
let currentPath = "";
let previousTemplate: string | null = null;
let externalReferrer: string | null = null;

function setDefaults(): void {
  if (defaultsSet) return;
  defaultsSet = true;
  gtag("consent", "default", {
    ad_storage: "denied",
    ad_user_data: "denied",
    ad_personalization: "denied",
    analytics_storage: "denied",
    functionality_storage: "denied",
    personalization_storage: "denied",
    security_storage: "denied",
  });
  gtag("set", "ads_data_redaction", true);
  try {
    if (document.referrer) {
      const r = new URL(document.referrer);
      externalReferrer = r.origin === window.location.origin ? null : `${r.origin}/`;
    }
  } catch {
    externalReferrer = null;
  }
}

function pageFields(template: string) {
  return {
    page_location: `${window.location.origin}${template}`,
    page_path: template,
    page_title: template,
    page_referrer: previousTemplate
      ? `${window.location.origin}${previousTemplate}`
      : (externalReferrer ?? ""),
  };
}

function load(template: string): void {
  if (loaded) return;
  loaded = true;
  // Set globally, not only in config: the Google tag's own first page view ignores the config
  // values and would send the raw address (ids and query included). Checked in a browser (AF-058).
  const noAds = { send_page_view: false, allow_google_signals: false, allow_ad_personalization_signals: false };
  gtag("set", { ...noAds, ...pageFields(template) });
  gtag("js", new Date());
  gtag("config", GA_MEASUREMENT_ID, noAds);
  const s = document.createElement("script");
  s.async = true;
  s.src = `https://www.googletagmanager.com/gtag/js?id=${GA_MEASUREMENT_ID}`;
  s.dataset.afifaAnalytics = "1";
  document.head.appendChild(s);
}

function clearGaCookies(): void {
  const host = window.location.hostname;
  const parts = host.split(".");
  const domains = ["", host, `.${host}`];
  if (parts.length > 2) domains.push(`.${parts.slice(-2).join(".")}`);
  for (const c of document.cookie.split(";")) {
    const name = c.split("=")[0]?.trim() ?? "";
    if (!name.startsWith("_ga")) continue;
    for (const d of domains) {
      document.cookie = `${name}=; expires=Thu, 01 Jan 1970 00:00:00 GMT; path=/${d ? `; domain=${d}` : ""}`;
    }
  }
}

function sending(): boolean {
  return analyticsAllowedHere() && readConsent() === "granted" && !isLiveRoute(currentPath);
}

/** Brings the tag in line with the stored choice and the current route. */
export function applyConsent(): void {
  if (!analyticsAllowedHere()) return;
  setDefaults();
  const w = win();
  if (readConsent() !== "granted") {
    w[DISABLE_FLAG] = true;
    if (loaded) gtag("consent", "update", { analytics_storage: "denied" });
    clearGaCookies();
    return;
  }
  if (isLiveRoute(currentPath)) {
    // Silence the tag (engagement pings included) for as long as she is in the room.
    w[DISABLE_FLAG] = true;
    return;
  }
  w[DISABLE_FLAG] = false;
  gtag("consent", "update", { analytics_storage: "granted" });
  if (!loaded && currentTemplate) {
    load(currentTemplate);
    sendPageView();
  }
}

function sendPageView(): void {
  if (!loaded || !currentTemplate || !sending()) return;
  const fields = pageFields(currentTemplate);
  gtag("set", fields);
  gtag("event", "page_view", fields);
  previousTemplate = currentTemplate;
}

/** Call on every route change with the real pathname and the matched route template. */
export function trackRoute(pathname: string, template: string | null): void {
  const t = template ?? UNMATCHED_TEMPLATE;
  const changed = t !== currentTemplate || pathname !== currentPath;
  currentPath = pathname;
  currentTemplate = t;
  if (!analyticsAllowedHere()) return;
  const wasLoaded = loaded;
  applyConsent();
  // applyConsent() sends the first page view itself when it loads the tag.
  if (wasLoaded && changed) sendPageView();
}

type RouterLike = {
  state: { location: { pathname: string }; matches: ReadonlyArray<{ route: { path?: string } }> };
  subscribe: (fn: (state: RouterLike["state"]) => void) => () => void;
};

/** Wires a data router (createBrowserRouter) to trackRoute. */
export function trackRouter(router: RouterLike): () => void {
  const onState = (state: RouterLike["state"]) => trackRoute(state.location.pathname, templateForState(state));
  onState(router.state);
  return router.subscribe(onState);
}

/** Test helper: forget everything loaded in this page. */
export function resetAnalyticsForTests(): void {
  defaultsSet = false;
  loaded = false;
  currentTemplate = null;
  currentPath = "";
  previousTemplate = null;
  externalReferrer = null;
  delete win()[DISABLE_FLAG];
  win().dataLayer = [];
}
