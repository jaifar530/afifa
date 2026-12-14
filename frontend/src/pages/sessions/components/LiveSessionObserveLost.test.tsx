// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 5 fix-up (browser pass): an observer dropped from a live
// session (her teacher moved away, her role changed) sees why, instead of
// «إعادة الاتصال...» forever, and has a way out: her home page, loaded afresh
// so a changed role takes effect.

import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: "ar" } }),
}));

import { LiveSessionObserveLost } from "./LiveSessionEarlyStates";

describe("LiveSessionObserveLost", () => {
  it("says why and leads to her home page", () => {
    render(
      <MemoryRouter>
        <LiveSessionObserveLost />
      </MemoryRouter>,
    );
    expect(screen.getByRole("heading", { name: "liveSession.observeLost.title" })).toBeInTheDocument();
    expect(screen.getByText("liveSession.observeLost.body")).toBeInTheDocument();
    const home = screen.getByRole("link", { name: "liveSession.observeLost.action" });
    expect(home).toHaveAttribute("href", "/");
  });
});
