// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-030 (plan 3.3): a visitor without a valid sign-in goes to /login with the
// page she wanted as `?next=`, so the sign-in brings her back to her join link.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen } from "@testing-library/react";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import { ProtectedRoute } from "./ProtectedRoute";
import { useAuthStore } from "../../stores/authStore";
import { handleUnauthorized, loginNavigation } from "../../lib/api";
import { loginPathFor, safeNext } from "../../lib/safeNext";

function LoginProbe() {
  const location = useLocation();
  return <p data-testid="login">{`${location.pathname}${location.search}`}</p>;
}

function renderAt(path: string) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route path="/login" element={<LoginProbe />} />
        <Route
          path="/j/:code"
          element={
            <ProtectedRoute>
              <p>join page</p>
            </ProtectedRoute>
          }
        />
        <Route
          path="*"
          element={
            <ProtectedRoute>
              <p>app</p>
            </ProtectedRoute>
          }
        />
      </Routes>
    </MemoryRouter>,
  );
}

/** In-memory `localStorage` (the test environment may not provide one). */
function memoryStorage(): Storage {
  const data = new Map<string, string>();
  return {
    get length() {
      return data.size;
    },
    clear: () => data.clear(),
    getItem: (k) => data.get(k) ?? null,
    key: (i) => [...data.keys()][i] ?? null,
    removeItem: (k) => void data.delete(k),
    setItem: (k, v) => void data.set(k, String(v)),
  };
}

beforeEach(() => {
  vi.stubGlobal("localStorage", memoryStorage());
  useAuthStore.setState({ user: null, token: null, entitlements: null, isLoading: false });
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("ProtectedRoute keeps the path", () => {
  it("sends an expired stored token on /j/<code> to /login?next=/j/<code>", async () => {
    localStorage.setItem("miqraa_token", "expired-token");
    vi.stubGlobal("fetch", vi.fn(async () => new Response("{}", { status: 401 })));
    useAuthStore.setState({ isLoading: true });

    renderAt("/j/k7m2-p9xd");
    await act(async () => {
      await useAuthStore.getState().loadUser();
    });

    expect(screen.getByTestId("login")).toHaveTextContent("/login?next=/j/k7m2-p9xd");
    expect(localStorage.getItem("miqraa_token")).toBeNull();
  });

  it("keeps the query string of the page", () => {
    renderAt("/sessions/abc?tab=attendance");
    // The query of `next` is encoded, so `/login` reads it back whole.
    expect(screen.getByTestId("login")).toHaveTextContent("/login?next=/sessions/abc%3Ftab%3Dattendance");
    const search = new URLSearchParams(screen.getByTestId("login").textContent!.slice("/login".length));
    expect(search.get("next")).toBe("/sessions/abc?tab=attendance");
  });

  it("sends the home page to plain /login", () => {
    renderAt("/");
    expect(screen.getByTestId("login")).toHaveTextContent(/^\/login$/);
  });

  it("shows the page when signed in", () => {
    useAuthStore.setState({
      token: "t",
      user: { id: "u1", name: "x", role: "student" } as never,
      isLoading: false,
    });
    renderAt("/j/k7m2-p9xd");
    expect(screen.getByText("join page")).toBeInTheDocument();
  });
});

describe("401 handler keeps the path", () => {
  it("forgets the token and goes to /login?next=<path+search>", () => {
    localStorage.setItem("miqraa_token", "expired-token");
    const go = vi.spyOn(loginNavigation, "go").mockImplementation(() => undefined);
    handleUnauthorized("join/k7m2p9xd", { pathname: "/j/k7m2-p9xd", search: "" });
    expect(go).toHaveBeenCalledWith("/login?next=/j/k7m2-p9xd");
    expect(localStorage.getItem("miqraa_token")).toBeNull();
  });

  it("stays on a sign-in page that refused typed credentials", () => {
    const go = vi.spyOn(loginNavigation, "go").mockImplementation(() => undefined);
    handleUnauthorized("auth/login", { pathname: "/staff-login", search: "?next=/j/k7m2-p9xd" });
    expect(go).not.toHaveBeenCalled();
  });

  it("drops an unsafe path", () => {
    const go = vi.spyOn(loginNavigation, "go").mockImplementation(() => undefined);
    handleUnauthorized("rooms", { pathname: "//evil.example/x", search: "" });
    expect(go).toHaveBeenCalledWith("/login");
  });
});

describe("loginPathFor", () => {
  it("adds safe in-app paths", () => {
    expect(loginPathFor("/j/k7m2-p9xd")).toBe("/login?next=/j/k7m2-p9xd");
    expect(loginPathFor("/rooms/1?x=1&y=2")).toBe("/login?next=/rooms/1%3Fx%3D1%26y%3D2");
  });

  it("drops unsafe and pointless paths", () => {
    for (const bad of [
      null,
      undefined,
      "",
      "/",
      "//evil.example",
      "/\\evil.example",
      "https://evil.example/j/x",
      "javascript:alert(1)",
      "j/k7m2-p9xd",
      "/j/x\n/evil",
      "/login",
      "/login?next=/j/x",
      "/staff-login",
      "/register",
    ]) {
      expect(loginPathFor(bad), String(bad)).toBe("/login");
    }
  });

  it("safeNext refuses a backslash host and control characters", () => {
    expect(safeNext("/\\evil.example")).toBeNull();
    expect(safeNext("/a\tb")).toBeNull();
    expect(safeNext("/j/k7m2-p9xd")).toBe("/j/k7m2-p9xd");
  });
});
