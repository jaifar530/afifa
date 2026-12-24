// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-058: consent-first Google Analytics in the app.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { createMemoryRouter } from "react-router-dom";
import { SUPPORT_HIDDEN_ON } from "../components/support/supportButtonShown";
import consentJs from "../../../deploy/afifa/landing/site/landing/consent.js?raw";
import ar from "../i18n/locales/ar.json";
import en from "../i18n/locales/en.json";
import fr from "../i18n/locales/fr.json";
import {
  ANALYTICS_TEST_KEY,
  CONSENT_KEY,
  GA_MEASUREMENT_ID,
  UNMATCHED_TEMPLATE,
  analyticsAllowedHere,
  isAnalyticsHost,
  isLiveRoute,
  resetAnalyticsForTests,
  LIVE_ROUTES,
  routeTemplate,
  setConsent,
  templateForState,
  trackRoute,
  trackRouter,
} from "./analytics";

const UUID_A = "5f0c3a2e-8b1d-4c6e-9f7a-1b2c3d4e5f60";
const UUID_B = "0a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d";

type Entry = unknown[];
const layer = (): Entry[] =>
  ((window as unknown as { dataLayer?: IArguments[] }).dataLayer ?? []).map((a) => Array.from(a));
const events = (name: string) => layer().filter((e) => e[0] === "event" && e[1] === name);
const gaScript = () => document.querySelector('script[data-afifa-analytics="1"]');
const disabled = () => (window as unknown as Record<string, unknown>)[`ga-disable-${GA_MEASUREMENT_ID}`];

/** In-memory `localStorage` (the test environment may not provide one). */
function memoryStorage(): Storage {
  const data = new Map<string, string>();
  return {
    get length() {
      return data.size;
    },
    clear: () => data.clear(),
    getItem: (k) => data.get(k) ?? null,
    key: (i) => Array.from(data.keys())[i] ?? null,
    removeItem: (k) => void data.delete(k),
    setItem: (k, v) => void data.set(k, String(v)),
  };
}
function useMemoryStorage() {
  const s = memoryStorage();
  vi.stubGlobal("localStorage", s);
  Object.defineProperty(window, "localStorage", { value: s, configurable: true });
}

beforeEach(() => {
  useMemoryStorage();
  localStorage.setItem(ANALYTICS_TEST_KEY, "1"); // jsdom runs on localhost
  resetAnalyticsForTests();
  document.head.querySelectorAll("script[data-afifa-analytics]").forEach((s) => s.remove());
});
afterEach(() => {
  localStorage.clear();
});

describe("routeTemplate", () => {
  it("joins nested route paths into the template", () => {
    expect(
      routeTemplate([
        { route: {} },
        { route: { path: "/" } },
        { route: { path: "sessions/:sessionId/students/:studentId" } },
      ]),
    ).toBe("/sessions/:sessionId/students/:studentId");
    expect(routeTemplate([{ route: {} }, { route: { path: "/share/:token" } }])).toBe("/share/:token");
    expect(routeTemplate([{ route: {} }, { route: { path: "/" } }])).toBe("/");
    expect(routeTemplate([])).toBeNull();
  });

  it("gives templates, never ids or tokens, for real app routes", () => {
    const routes = [
      {
        children: [
          { path: "/share/:token", element: null },
          { path: "/j/:code", element: null },
          { path: "/reset-password/:token", element: null },
          { path: "/sessions/:id/live", element: null },
          {
            path: "/",
            element: null,
            children: [
              { path: "sessions/:sessionId/students/:studentId", element: null },
              { path: "rooms/:id", element: null },
            ],
          },
        ],
      },
    ];
    const router = createMemoryRouter(routes, { initialEntries: [`/sessions/${UUID_A}/students/${UUID_B}?tab=notes#x`] });
    expect(templateForState(router.state)).toBe("/sessions/:sessionId/students/:studentId");
    const share = createMemoryRouter(routes, { initialEntries: ["/share/SECRET-TOKEN-123"] });
    expect(templateForState(share.state)).toBe("/share/:token");
    const nowhere = createMemoryRouter(routes, { initialEntries: ["/no/such/page/SECRET"] });
    expect(templateForState(nowhere.state)).toBeNull();
    const home = createMemoryRouter(routes, { initialEntries: ["/"] });
    expect(templateForState(home.state)).toBe("/");
  });
});

describe("live rooms", () => {
  it("are the live session room and the demo room", () => {
    expect(isLiveRoute(`/sessions/${UUID_A}/live`)).toBe(true);
    expect(isLiveRoute("/demo")).toBe(true);
    expect(isLiveRoute(`/sessions/${UUID_A}`)).toBe(false);
    expect(isLiveRoute("/live")).toBe(false);
  });

  it("are the same routes that hide the support button", () => {
    expect([...LIVE_ROUTES].sort()).toEqual([...SUPPORT_HIDDEN_ON].sort());
  });
});

describe("before consent", () => {
  it("loads nothing from Google and sends no event; consent defaults are all denied", () => {
    trackRoute("/rooms", "/rooms");
    expect(gaScript()).toBeNull();
    expect(events("page_view")).toHaveLength(0);
    const def = layer().find((e) => e[0] === "consent" && e[1] === "default");
    expect(def?.[2]).toEqual({
      ad_storage: "denied",
      ad_user_data: "denied",
      ad_personalization: "denied",
      analytics_storage: "denied",
      functionality_storage: "denied",
      personalization_storage: "denied",
      security_storage: "denied",
    });
  });

  it("does nothing at all on a host that is not afifa.om", () => {
    localStorage.removeItem(ANALYTICS_TEST_KEY);
    expect(analyticsAllowedHere()).toBe(false);
    localStorage.setItem(CONSENT_KEY, "granted");
    trackRoute("/rooms", "/rooms");
    expect(gaScript()).toBeNull();
    expect(layer()).toHaveLength(0);
  });

  it("after a refusal still loads nothing", () => {
    trackRoute("/rooms", "/rooms");
    setConsent("denied");
    trackRoute("/calendar", "/calendar");
    expect(gaScript()).toBeNull();
    expect(events("page_view")).toHaveLength(0);
    expect(disabled()).toBe(true);
  });
});

describe("with consent", () => {
  it("loads gtag with ads signals off and sends the template only", () => {
    trackRoute(`/sessions/${UUID_A}/students/${UUID_B}`, "/sessions/:sessionId/students/:studentId");
    setConsent("granted");
    const s = gaScript() as HTMLScriptElement | null;
    expect(s?.src).toBe(`https://www.googletagmanager.com/gtag/js?id=${GA_MEASUREMENT_ID}`);
    const config = layer().find((e) => e[0] === "config");
    expect(config?.[1]).toBe(GA_MEASUREMENT_ID);
    expect(config?.[2]).toMatchObject({
      send_page_view: false,
      allow_google_signals: false,
      allow_ad_personalization_signals: false,
    });
    // Also set globally before config (the Google tag's own first page view reads only these).
    const firstSet = layer().findIndex((e) => e[0] === "set" && typeof e[1] === "object");
    expect(firstSet).toBeGreaterThan(-1);
    expect(firstSet).toBeLessThan(layer().findIndex((e) => e[0] === "config"));
    expect(layer()[firstSet]?.[1]).toMatchObject({
      send_page_view: false,
      allow_google_signals: false,
      allow_ad_personalization_signals: false,
      page_location: `${window.location.origin}/sessions/:sessionId/students/:studentId`,
    });
    const pv = events("page_view");
    expect(pv).toHaveLength(1);
    expect(pv[0]?.[2]).toMatchObject({
      page_location: `${window.location.origin}/sessions/:sessionId/students/:studentId`,
      page_title: "/sessions/:sessionId/students/:studentId",
    });
    trackRoute("/rooms", "/rooms");
    expect(events("page_view")).toHaveLength(2);
    expect(events("page_view")[1]?.[2]).toMatchObject({
      page_referrer: `${window.location.origin}/sessions/:sessionId/students/:studentId`,
    });
    const all = JSON.stringify(layer());
    expect(all).not.toContain(UUID_A);
    expect(all).not.toContain(UUID_B);
    // Ads consent is never granted.
    for (const e of layer().filter((x) => x[0] === "consent")) {
      const v = e[2] as Record<string, string>;
      expect(v.ad_storage ?? "denied").toBe("denied");
      expect(v.ad_user_data ?? "denied").toBe("denied");
      expect(v.ad_personalization ?? "denied").toBe("denied");
    }
  });

  it("sends an unmatched path as a placeholder", () => {
    localStorage.setItem(CONSENT_KEY, "granted");
    trackRoute("/no/such/SECRET", null);
    expect(events("page_view")[0]?.[2]).toMatchObject({ page_path: UNMATCHED_TEMPLATE });
    expect(JSON.stringify(layer())).not.toContain("SECRET");
  });

  it("is silent in a live room and resumes after it", () => {
    localStorage.setItem(CONSENT_KEY, "granted");
    trackRoute("/live", "/live");
    expect(events("page_view")).toHaveLength(1);
    trackRoute(`/sessions/${UUID_A}/live`, "/sessions/:id/live");
    expect(events("page_view")).toHaveLength(1);
    expect(disabled()).toBe(true);
    trackRoute("/demo", "/demo");
    expect(events("page_view")).toHaveLength(1);
    trackRoute("/calendar", "/calendar");
    expect(disabled()).toBe(false);
    expect(events("page_view")).toHaveLength(2);
  });

  it("does not load the tag while the first page is a live room", () => {
    localStorage.setItem(CONSENT_KEY, "granted");
    trackRoute(`/sessions/${UUID_A}/live`, "/sessions/:id/live");
    expect(gaScript()).toBeNull();
    trackRoute("/", "/");
    expect(gaScript()).not.toBeNull();
    expect(events("page_view")).toHaveLength(1);
  });

  it("withdrawing stops sending and deletes the _ga cookies", () => {
    localStorage.setItem(CONSENT_KEY, "granted");
    trackRoute("/rooms", "/rooms");
    document.cookie = "_ga=GA1.1.123.456; path=/";
    document.cookie = "_ga_0RGC3KVKYB=GS1.1.1; path=/";
    document.cookie = "keep=1; path=/";
    setConsent("denied");
    expect(localStorage.getItem(CONSENT_KEY)).toBe("denied");
    expect(disabled()).toBe(true);
    expect(layer().some((e) => e[0] === "consent" && e[1] === "update" && (e[2] as Record<string, string>).analytics_storage === "denied")).toBe(true);
    expect(document.cookie).not.toContain("_ga");
    expect(document.cookie).toContain("keep=1");
    trackRoute("/calendar", "/calendar");
    expect(events("page_view")).toHaveLength(1);
  });

  it("follows the router (trackRouter)", async () => {
    localStorage.setItem(CONSENT_KEY, "granted");
    const router = createMemoryRouter(
      [{ path: "/", element: null, children: [{ path: "rooms/:id", element: null }, { path: "calendar", element: null }] }],
      { initialEntries: [`/rooms/${UUID_A}`] },
    );
    const stop = trackRouter(router);
    await router.navigate("/calendar?q=SECRETNAME#frag");
    stop();
    expect(events("page_view").map((e) => (e[2] as { page_path: string }).page_path)).toEqual(["/rooms/:id", "/calendar"]);
    expect(JSON.stringify(layer())).not.toContain(UUID_A);
    expect(JSON.stringify(layer())).not.toContain("SECRETNAME");
  });
});

describe("consent strings", () => {
  it("are in Arabic, English and French", () => {
    const keys = ["regionLabel", "title", "text", "more", "accept", "decline", "currentGranted", "currentDenied", "settings"];
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      const block = (dict as unknown as { consent: Record<string, string> }).consent;
      for (const k of keys) expect(typeof block[k] === "string" && block[k].length > 0, `${lang}: consent.${k}`).toBe(true);
    }
  });
});

describe("which addresses may count visits", () => {
  const hosts: [string, boolean][] = [
    ["afifa.om", true],
    ["www.afifa.om", true],
    ["test.afifa.om", false],
    ["notafifa.om", false],
    ["afifa.om.example.com", false],
    ["localhost", false],
  ];

  it.each(hosts)("%s: %s", (host, expected) => {
    expect(isAnalyticsHost(host)).toBe(expected);
  });

  it("the static pages follow the same rule", () => {
    const rule = /var allowed = \/(.+)\/\.test\(location\.hostname\)/.exec(consentJs);
    expect(rule).not.toBeNull();
    for (const [host, expected] of hosts) expect(new RegExp(rule![1]).test(host)).toBe(expected);
  });
});
