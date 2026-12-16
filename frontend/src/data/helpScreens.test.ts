// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042 (plan 7.4): the screens list against the router. A new route without
// a screen key, or a screen whose route is gone, fails here; the coverage
// tab then catches stored mappings to removed keys.

import { describe, expect, it } from "vitest";
import appSource from "../App.tsx?raw";
import { HELP_SCREENS, ROUTES_WITHOUT_SCREEN } from "./helpScreens";

/** Every route path in App.tsx, absolute (children of "/" are relative there). */
function appRoutes(): string[] {
  const out = new Set<string>();
  for (const m of appSource.matchAll(/path:\s*"([^"]+)"/g)) {
    const p = m[1]!;
    out.add(p.startsWith("/") ? p : `/${p}`);
  }
  return [...out].sort();
}

describe("help screens and the router", () => {
  const routes = appRoutes();

  it("reads the router", () => {
    expect(routes.length).toBeGreaterThan(50);
    expect(routes).toContain("/help");
    expect(routes).toContain("/admin/help-videos");
  });

  it("gives every route a screen, or a written reason why not", () => {
    const covered = new Set([...HELP_SCREENS.map((s) => s.route), ...Object.keys(ROUTES_WITHOUT_SCREEN)]);
    expect(routes.filter((r) => !covered.has(r))).toEqual([]);
  });

  it("has no screen or exception whose route is gone", () => {
    const set = new Set(routes);
    expect(HELP_SCREENS.filter((s) => !set.has(s.route)).map((s) => s.key)).toEqual([]);
    expect(Object.keys(ROUTES_WITHOUT_SCREEN).filter((r) => !set.has(r))).toEqual([]);
  });

  it("has unique, well-shaped keys; parts belong to an existing page with the same route or a listed one", () => {
    const keys = HELP_SCREENS.map((s) => s.key);
    expect(new Set(keys).size).toBe(keys.length);
    for (const k of keys) expect(k, k).toMatch(/^[a-z0-9-]+(#[a-z0-9-]+)?$/);
    for (const s of HELP_SCREENS.filter((x) => x.key.includes("#"))) {
      expect(keys, s.key).toContain(s.key.split("#")[0]);
    }
  });

  it("keeps the live room without a screen (plan D12)", () => {
    expect(HELP_SCREENS.some((s) => s.route === "/sessions/:id/live")).toBe(false);
    expect(ROUTES_WITHOUT_SCREEN["/sessions/:id/live"]).toBeDefined();
  });
});
