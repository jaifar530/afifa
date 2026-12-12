// SPDX-License-Identifier: AGPL-3.0-or-later

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { NameRequiredGuard } from "./NameRequiredGuard";
import { ProfileCompletionGuard } from "./ProfileCompletionGuard";
import { useAuthStore } from "../../stores/authStore";
import { finishAuthNavigation, peekShareNext, SHARE_NEXT_KEY } from "../../lib/safeNext";
import type { User } from "../../types";

function user(overrides: Partial<User>): User {
  return {
    id: "u1",
    name: "Google Name",
    email: "s@example.com",
    role: "student",
    profile_completion_pending: false,
    gender: null,
    date_of_birth: null,
    country: null,
    birth_year: null,
    country_code: null,
    phone: null,
    spoken_languages: [],
    qiraat_taught: [],
    email_verified: true,
    preferred_language: "ar",
    has_password: false,
    timezone: null,
    first_name: null,
    second_name: null,
    third_name: null,
    tribe_name: null,
    full_name: "Google Name",
    name_parts_pending: false,
    ...overrides,
  };
}

function renderAt(path: string) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route path="/profile/name" element={<p>name step</p>} />
        <Route path="/profile/complete" element={<p>details step</p>} />
        <Route
          path="*"
          element={
            <NameRequiredGuard>
              <ProfileCompletionGuard>
                <p>page</p>
              </ProfileCompletionGuard>
            </NameRequiredGuard>
          }
        />
      </Routes>
    </MemoryRouter>,
  );
}

describe("NameRequiredGuard", () => {
  beforeEach(() => sessionStorage.clear());

  it("sends a user with missing parts to the name step, before the details step", () => {
    useAuthStore.setState({ user: user({ name_parts_pending: true, profile_completion_pending: true }) });
    renderAt("/rooms");
    expect(screen.getByText("name step")).toBeInTheDocument();
  });

  it("has no deferral: a live session link also goes to the name step and is kept for later", () => {
    useAuthStore.setState({ user: user({ name_parts_pending: true }) });
    renderAt("/sessions/abc/live");
    expect(screen.getByText("name step")).toBeInTheDocument();
    expect(peekShareNext()).toBe("/sessions/abc/live");
  });

  it("lets the page through once the parts are saved (then the details guard applies)", () => {
    useAuthStore.setState({ user: user({ name_parts_pending: false }) });
    const first = renderAt("/rooms");
    expect(screen.getByText("page")).toBeInTheDocument();
    first.unmount();
    useAuthStore.setState({ user: user({ name_parts_pending: false, profile_completion_pending: true }) });
    renderAt("/rooms");
    expect(screen.getByText("details step")).toBeInTheDocument();
  });

  it("never gates an admin (the server sends name_parts_pending=false)", () => {
    useAuthStore.setState({ user: user({ role: "admin", name_parts_pending: false }) });
    renderAt("/users");
    expect(screen.getByText("page")).toBeInTheDocument();
  });
});

describe("finishAuthNavigation order", () => {
  beforeEach(() => sessionStorage.clear());

  it("name step first, then details, then the stashed link", () => {
    const navigate = vi.fn();
    sessionStorage.setItem(SHARE_NEXT_KEY, "/share/abc");
    finishAuthNavigation(navigate, user({ name_parts_pending: true, profile_completion_pending: true }));
    expect(navigate).toHaveBeenLastCalledWith("/profile/name", { replace: true });
    finishAuthNavigation(navigate, user({ profile_completion_pending: true }));
    expect(navigate).toHaveBeenLastCalledWith("/profile/complete", { replace: true });
    finishAuthNavigation(navigate, user({}));
    expect(navigate).toHaveBeenLastCalledWith("/share/abc", { replace: true });
  });
});
