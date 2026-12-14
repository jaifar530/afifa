// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030 review M2: «أكمل لاحقًا» on the profile step for a join link lets the
// link (and the live page it leads to) through for this session, instead of
// bringing the same form back every time.

import { beforeEach, describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { ProfileCompletionGuard } from "./ProfileCompletionGuard";
import { useAuthStore } from "../../stores/authStore";
import { PROFILE_DEFER_JOIN_KEY, SHARE_NEXT_KEY, stashProfileDeferJoin } from "../../lib/safeNext";
import type { User } from "../../types";

const pending = {
  id: "u1",
  name: "زينب",
  email: "s@example.com",
  role: "student",
  profile_completion_pending: true,
  name_parts_pending: false,
} as unknown as User;

function renderAt(entry: string | { pathname: string; state?: unknown }) {
  return render(
    <MemoryRouter initialEntries={[entry]}>
      <Routes>
        <Route path="/profile/complete" element={<p>details step</p>} />
        <Route
          path="*"
          element={
            <ProfileCompletionGuard>
              <p>page</p>
            </ProfileCompletionGuard>
          }
        />
      </Routes>
    </MemoryRouter>,
  );
}

describe("ProfileCompletionGuard and a deferred join link (AF-030)", () => {
  beforeEach(() => {
    sessionStorage.clear();
    useAuthStore.setState({ user: pending });
  });

  it("sends a pending profile to the step and keeps the link for after it", () => {
    renderAt("/j/k7m2-p9xd");
    expect(screen.getByText("details step")).toBeInTheDocument();
    expect(sessionStorage.getItem(SHARE_NEXT_KEY)).toBe("/j/k7m2-p9xd");
  });

  it("lets the join link through once she chose «أكمل لاحقًا» for it", () => {
    stashProfileDeferJoin("/j/k7m2-p9xd");
    renderAt("/j/k7m2-p9xd");
    expect(screen.getByText("page")).toBeInTheDocument();
  });

  it("lets the live page through when the join link sent her there", () => {
    stashProfileDeferJoin("/j/k7m2-p9xd");
    renderAt({ pathname: "/sessions/s1/live", state: { fromJoinLink: true } });
    expect(screen.getByText("page")).toBeInTheDocument();
  });

  it("still sends her to the step for anything else", () => {
    stashProfileDeferJoin("/j/k7m2-p9xd");
    renderAt("/sessions/s1/live");
    expect(screen.getByText("details step")).toBeInTheDocument();
    sessionStorage.clear();
    stashProfileDeferJoin("/j/k7m2-p9xd");
    renderAt("/j/zzzz-zzzz");
    expect(screen.getAllByText("details step").length).toBeGreaterThan(0);
  });

  it("stores only join links as deferred", () => {
    stashProfileDeferJoin("/rooms/r1");
    expect(sessionStorage.getItem(PROFILE_DEFER_JOIN_KEY)).toBeNull();
    stashProfileDeferJoin("/j/k7m2-p9xd?start=1");
    expect(sessionStorage.getItem(PROFILE_DEFER_JOIN_KEY)).toBe("/j/k7m2-p9xd");
  });
});
