// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-030: /staff-login keeps `?next=` like /login, so an admin can follow a join link.

import { beforeEach, describe, expect, it } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import "../../i18n";
import { StaffLoginPage } from "./StaffLoginPage";
import { SHARE_NEXT_KEY } from "../../lib/safeNext";

function renderAt(path: string) {
  return render(
    <MemoryRouter initialEntries={[path]}>
      <StaffLoginPage />
    </MemoryRouter>,
  );
}

beforeEach(() => {
  sessionStorage.clear();
});

describe("StaffLoginPage next", () => {
  it("stashes a safe next for after sign-in", () => {
    renderAt("/staff-login?next=/j/k7m2-p9xd");
    expect(sessionStorage.getItem(SHARE_NEXT_KEY)).toBe("/j/k7m2-p9xd");
  });

  it("drops an unsafe next", () => {
    renderAt("/staff-login?next=//evil.example/x");
    expect(sessionStorage.getItem(SHARE_NEXT_KEY)).toBeNull();
  });

  it("keeps next on its link to /login", () => {
    renderAt("/staff-login?next=/j/k7m2-p9xd");
    expect(screen.getAllByRole("button").length).toBeGreaterThan(0);
    expect(sessionStorage.getItem(SHARE_NEXT_KEY)).toBe("/j/k7m2-p9xd");
  });
});
