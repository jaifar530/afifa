// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 (build notes 1.7, 1.8 W2): «حلقات الأميرات» (/supervision/series) in
// the menu of مشرفة الأميرات, مشرفة المنصة and the admin (the roles holding
// `supervision_view`), never for an أميرة or a student. On that page «أميراتي»
// is not lit as well.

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

/** Each role's relevant rights as the server's matrix gives them. */
const ROLES: Record<User["role"], string[]> = {
  admin: ["scope_all", "users_manage", "supervision_view", "series_manage", "series_add_for_teacher", "courses_manage"],
  platform_staff: ["supervision_view", "series_manage", "series_add_for_teacher", "courses_manage", "operations_settings"],
  supervisor: ["supervision_view", "series_manage", "series_add_for_teacher"],
  teacher: ["series_manage", "change_request_create"],
  student: ["room_join"],
} as Record<User["role"], string[]>;

function renderSidebar(role: User["role"], at = "/") {
  const u = { id: `${role}-1`, name: role, email: `${role}@example.com`, role, permissions: ROLES[role] } as User;
  render(
    <MemoryRouter initialEntries={[at]}>
      <TooltipProvider>
        <SidebarProvider>
          <AppSidebar side="right" dir="rtl" user={u} showPendingDot={false} onLogout={() => {}} certificatesUnseen={0} />
        </SidebarProvider>
      </TooltipProvider>
    </MemoryRouter>,
  );
}

describe("«حلقات الأميرات» menu entry", () => {
  for (const role of ["admin", "platform_staff", "supervisor"] as const) {
    it(`is shown to ${role}`, () => {
      renderSidebar(role);
      expect(screen.getByRole("link", { name: "courses.overview.nav" })).toHaveAttribute("href", "/supervision/series");
    });
  }

  for (const role of ["teacher", "student"] as const) {
    it(`is hidden from ${role}`, () => {
      renderSidebar(role);
      expect(screen.queryByRole("link", { name: "courses.overview.nav" })).toBeNull();
    });
  }

  it("is the lit entry on its page, not «أميراتي»", () => {
    renderSidebar("supervisor", "/supervision/series");
    const entry = screen.getByRole("link", { name: "courses.overview.nav" });
    const teachers = screen.getByRole("link", { name: "nav.myTeachers" });
    expect(entry).toHaveAttribute("data-active", "true");
    expect(teachers).toHaveAttribute("data-active", "false");
  });
});
