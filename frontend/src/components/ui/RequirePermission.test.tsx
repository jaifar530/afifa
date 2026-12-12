// SPDX-License-Identifier: AGPL-3.0-or-later

import { afterEach, describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { RequirePermission } from "./RequirePermission";
import { useAuthStore } from "../../stores/authStore";
import type { User } from "../../types";

function signedIn(role: User["role"], permissions: string[] | undefined) {
  useAuthStore.setState({
    isLoading: false,
    user: { id: "u1", name: "U", email: "u@example.com", role, permissions } as User,
  });
}

function renderAt(path: string) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <Routes>
        <Route path="/" element={<p>home</p>} />
        <Route
          path="/users"
          element={
            <RequirePermission need="users_manage">
              <p>users page</p>
            </RequirePermission>
          }
        />
      </Routes>
    </MemoryRouter>,
  );
}

describe("RequirePermission", () => {
  afterEach(() => useAuthStore.setState({ user: null, isLoading: false }));

  it("opens the page when the server lists the permission", () => {
    signedIn("admin", ["scope_all", "users_manage"]);
    renderAt("/users");
    expect(screen.getByText("users page")).toBeInTheDocument();
  });

  it("sends everyone else home, whatever the role says", () => {
    signedIn("teacher", ["room_create"]);
    const first = renderAt("/users");
    expect(screen.getByText("home")).toBeInTheDocument();
    first.unmount();
    // No list (an older server): nothing is granted, not even to an admin.
    signedIn("admin", undefined);
    renderAt("/users");
    expect(screen.getByText("home")).toBeInTheDocument();
  });

  it("waits while the user is loading", () => {
    useAuthStore.setState({ user: null, isLoading: true });
    renderAt("/users");
    expect(screen.queryByText("home")).toBeNull();
    expect(screen.queryByText("users page")).toBeNull();
  });
});
