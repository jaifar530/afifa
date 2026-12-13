// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase E: «طلبات التغيير» (to /change-requests) for those who decide
// (a مشرفة, the admin) and «طلباتي» (to /my-change-requests) for those who ask
// (an أميرة, a مشرفة who teaches); a student has neither.

import { beforeAll, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { TooltipProvider } from "../ui/tooltip";
import { SidebarProvider } from "../ui/sidebar";
import { AppSidebar } from "./AppSidebar";
import type { User } from "../../types";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

beforeAll(() => {
  Object.defineProperty(window, "matchMedia", {
    writable: true,
    value: (query: string) => ({
      matches: false,
      media: query,
      addEventListener: () => {},
      removeEventListener: () => {},
      addListener: () => {},
      removeListener: () => {},
      onchange: null,
      dispatchEvent: () => false,
    }),
  });
});

function user(role: User["role"], permissions: string[]): User {
  return { id: `${role}-1`, name: role, email: `${role}@example.com`, role, permissions } as User;
}

function renderSidebar(u: User, unseen = 0) {
  render(
    <MemoryRouter>
      <TooltipProvider>
        <SidebarProvider>
          <AppSidebar side="right" dir="rtl" user={u} showPendingDot={false} onLogout={() => {}} certificatesUnseen={unseen} />
        </SidebarProvider>
      </TooltipProvider>
    </MemoryRouter>,
  );
}

describe("change-request menu entries", () => {
  it("gives the admin «طلبات التغيير» only", () => {
    renderSidebar(user("admin", ["users_manage", "change_request_decide"]));
    expect(screen.getByRole("link", { name: "changeRequests.nav.decide" })).toHaveAttribute("href", "/change-requests");
    expect(screen.queryByRole("link", { name: "changeRequests.nav.mine" })).toBeNull();
  });

  it("gives an أميرة «طلباتي» only", () => {
    renderSidebar(user("teacher", ["series_manage", "change_request_create"]));
    expect(screen.getByRole("link", { name: "changeRequests.nav.mine" })).toHaveAttribute("href", "/my-change-requests");
    expect(screen.queryByRole("link", { name: "changeRequests.nav.decide" })).toBeNull();
  });

  it("gives a مشرفة both", () => {
    renderSidebar(user("supervisor", ["supervision_view", "change_request_create", "change_request_decide"]));
    expect(screen.getByRole("link", { name: "changeRequests.nav.decide" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "changeRequests.nav.mine" })).toBeInTheDocument();
  });

  it("gives a student neither", () => {
    renderSidebar(user("student", ["room_join"]));
    expect(screen.queryByRole("link", { name: "changeRequests.nav.decide" })).toBeNull();
    expect(screen.queryByRole("link", { name: "changeRequests.nav.mine" })).toBeNull();
  });
});
