// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: the sidebar shows «الشهادات» (to /admin/certificates) to those with
// `certificate_templates`, and «شهاداتي» (to /certificates, with the unseen
// count) to everyone else. AF-047: «شهاداتي» only for a student or someone
// who issues (`certificates_issue`).

import { beforeAll, describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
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

describe("certificate menu entries", () => {
  it("gives the admin «الشهادات» to /admin/certificates and no «شهاداتي»", () => {
    renderSidebar(user("admin", ["users_manage", "certificate_templates", "certificates_issue", "certificates_all"]), 3);
    const link = screen.getByRole("link", { name: "nav.certificates" });
    expect(link).toHaveAttribute("href", "/admin/certificates");
    expect(screen.queryByRole("link", { name: /nav\.myCertificates/ })).toBeNull();
  });

  it("gives a student «شهاداتي» with the unseen count", () => {
    renderSidebar(user("student", ["room_join"]), 2);
    const link = screen.getByRole("link", { name: /nav\.myCertificates/ });
    expect(link).toHaveAttribute("href", "/certificates");
    expect(within(link).getByTestId("nav-badge-/certificates")).toHaveTextContent("2");
    expect(within(link).getByLabelText("nav.certificatesUnseen 2")).toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "nav.certificates" })).toBeNull();
  });

  it("shows no badge when everything was seen", () => {
    renderSidebar(user("student", ["room_join"]), 0);
    expect(screen.queryByTestId("nav-badge-/certificates")).toBeNull();
  });

  it("gives a teacher and a supervisor «شهاداتي», not the admin page", () => {
    renderSidebar(user("teacher", ["certificates_issue", "room_create"]));
    expect(screen.getByRole("link", { name: /nav\.myCertificates/ })).toHaveAttribute("href", "/certificates");
    expect(screen.queryByRole("link", { name: "nav.certificates" })).toBeNull();
  });
});

// AF-024 phase C: «اختاري حلقتك» for students (room_join) only.
describe("choose-your-series entry", () => {
  it("gives a student «اختاري حلقتك» to /choose-series", () => {
    renderSidebar(user("student", ["room_join"]));
    expect(screen.getByRole("link", { name: "courses.nav.choose" })).toHaveAttribute("href", "/choose-series");
  });

  it("gives staff no such entry", () => {
    renderSidebar(user("teacher", ["certificates_issue", "room_create", "series_manage"]));
    expect(screen.queryByRole("link", { name: "courses.nav.choose" })).toBeNull();
    renderSidebar(user("admin", ["users_manage", "courses_manage", "certificate_templates"]));
    expect(screen.queryByRole("link", { name: "courses.nav.choose" })).toBeNull();
  });
});

// AF-047: staff never receive certificates, so «شهاداتي» needs `certificates_issue`.
describe("«شهاداتي» and the issuing switches", () => {
  it("hides «شهاداتي» from an أميرة who may not issue (the default)", () => {
    renderSidebar(user("teacher", ["room_create", "sessions_manage"]));
    expect(screen.queryByRole("link", { name: /nav\.myCertificates/ })).toBeNull();
  });

  it("hides «شهاداتي» from a مشرفة whose issuing switch is off", () => {
    renderSidebar(user("supervisor", ["supervision_view", "room_create"]));
    expect(screen.queryByRole("link", { name: /nav\.myCertificates/ })).toBeNull();
  });

  it("shows «شهاداتي» to a مشرفة who issues and hands over", () => {
    renderSidebar(user("supervisor", ["supervision_view", "certificates_issue", "certificates_release"]));
    expect(screen.getByRole("link", { name: /nav\.myCertificates/ })).toHaveAttribute("href", "/certificates");
  });
});
