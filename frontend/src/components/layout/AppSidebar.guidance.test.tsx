// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-050 (plan 4.5): a greyed entry is still a link, carries its reason in its
// name and `data-nav-state="empty"`, and is not `aria-disabled`; «فيديوهات
// الشرح» is absent while the catalogue is empty; no facts means today's menu.

import { beforeAll, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { TooltipProvider } from "../ui/tooltip";
import { SidebarProvider } from "../ui/sidebar";
import { AppSidebar } from "./AppSidebar";
import type { GuidanceFacts } from "../../data/guidance";
import type { User } from "../../types";
import { emptyFacts, roleUser, zeroStudent } from "../../test/guidanceFixture";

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

function renderSidebar(u: User, guidance: GuidanceFacts | null, unseen = 0) {
  return render(
    <MemoryRouter>
      <TooltipProvider>
        <SidebarProvider>
          <AppSidebar
            side="right"
            dir="rtl"
            user={u}
            showPendingDot={false}
            onLogout={() => {}}
            certificatesUnseen={unseen}
            guidance={guidance}
          />
        </SidebarProvider>
      </TooltipProvider>
    </MemoryRouter>,
  );
}

describe("menu guidance", () => {
  it("student on an empty platform: «شهاداتي» greyed but still a link, videos hidden", () => {
    renderSidebar(roleUser("student"), emptyFacts("student"));
    const link = screen.getByRole("link", { name: /nav\.myCertificates/ });
    expect(link).toHaveAttribute("href", "/certificates");
    expect(link).toHaveAttribute("data-nav-state", "empty");
    expect(link).not.toHaveAttribute("aria-disabled");
    expect(link.textContent).toContain("guidance.menu.noCertificates");
    expect(screen.getByRole("link", { name: /courses\.nav\.choose/ })).toHaveAttribute("data-nav-state", "empty");
    expect(screen.getByRole("link", { name: "nav.home" })).not.toHaveAttribute("data-nav-state");
    expect(screen.queryByRole("link", { name: /help\.nav/ })).toBeNull();
  });

  it("a handed-over certificate lights «شهاداتي»; an unseen badge does too", () => {
    const student = { ...zeroStudent(), certificates: 1 };
    const { unmount } = renderSidebar(roleUser("student"), emptyFacts("student", { student, help_videos: 3 }));
    expect(screen.getByRole("link", { name: /nav\.myCertificates/ })).not.toHaveAttribute("data-nav-state");
    expect(screen.getByRole("link", { name: /help\.nav/ })).toHaveAttribute("href", "/help");
    unmount();
    renderSidebar(roleUser("student"), emptyFacts("student"), 1);
    expect(screen.getByRole("link", { name: /nav\.myCertificates/ })).not.toHaveAttribute("data-nav-state");
  });

  it("staff on an empty platform: «الشهادات» greyed with «لا قوالب بعد», set-up pages lit", () => {
    renderSidebar(roleUser("platform_staff"), emptyFacts("platform_staff"));
    const certs = screen.getByRole("link", { name: /nav\.certificates/ });
    expect(certs).toHaveAttribute("href", "/admin/certificates");
    expect(certs.textContent).toContain("guidance.menu.noTemplates");
    for (const name of ["nav.users", "courses.nav.courses", "adminSettings.nav"])
      expect(screen.getByRole("link", { name })).not.toHaveAttribute("data-nav-state");
    // The catalogue page stays in «الإدارة» even while «فيديوهات الشرح» for users is hidden.
    expect(screen.getByRole("link", { name: "help.admin.nav" })).toHaveAttribute("href", "/admin/help-videos");
  });

  it("no facts: today's menu, nothing greyed or hidden", () => {
    renderSidebar(roleUser("student"), null);
    expect(document.querySelector('[data-nav-state="empty"]')).toBeNull();
    expect(screen.getByRole("link", { name: /help\.nav/ })).toBeInTheDocument();
  });
});
