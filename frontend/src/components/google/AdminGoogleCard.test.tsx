// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-035 phase W3, item 5: the dashboard's Google card and «إعدادات Google»
// show one grants counter (`grants.count` of `GET /api/admin/google`), with the
// same colour rule; AF-009's calendar-only count only for an older server.

import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18n from "../../i18n";
import { useAuthStore } from "../../stores/authStore";
import type { User } from "../../types";

let google: Record<string, unknown> = {};
let settings: Record<string, unknown> | null = {};
let status: Record<string, unknown> = {};
const get = vi.fn(async (url: string) => {
  if (url === "admin/google") return { data: google };
  if (url === "admin/settings") {
    if (settings === null) throw Object.assign(new Error("forbidden"), { isAxiosError: true, response: { status: 403, data: {} } });
    return { data: settings };
  }
  if (url === "google/status") return { data: status };
  throw new Error(`unexpected ${url}`);
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url), post: vi.fn() },
  userFacingApiError: () => "generic error",
}));

import { AdminGoogleCard } from "./AdminGoogleCard";

function grants(count: number) {
  return { count, cap: 100, warn_at: 50, guard_at: 80, guard_lifted: false };
}

function base(over: Record<string, unknown> = {}) {
  return {
    sign_in_enabled: true,
    calendar_enabled: true,
    meet_enabled: true,
    missing_settings: [],
    queue_length: 0,
    failed_jobs: 0,
    recent_failed: [],
    connected_teachers: 3,
    credentials_in_error: 0,
    paused_teachers: 0,
    // AF-009's calendar-only table: a different number from `grants.count`.
    lifetime_grants: 7,
    last_quota_exceeded_at: null,
    ...over,
  };
}

function signIn(permissions: string[]) {
  useAuthStore.setState({
    user: { id: "a1", name: "Admin", role: "admin", permissions, timezone: "Asia/Muscat" } as User,
  });
}

function renderCard() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <AdminGoogleCard />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

beforeAll(async () => {
  await i18n.changeLanguage("ar");
});

beforeEach(() => {
  google = base({ grants: grants(12) });
  settings = { meet_delivery_enabled: true, google_verified: false };
  status = { google_verified: false };
  signIn(["google_admin", "app_settings"]);
});

describe("W3: the dashboard's grants tile", () => {
  it("reads grants.count of the settings card, not AF-009's calendar-only count, and links to «الإعدادات»", async () => {
    renderCard();
    const tile = await screen.findByTestId("admin-google-grants");
    expect(tile).toHaveTextContent("12 / 100");
    expect(tile).not.toHaveTextContent("7 / 100");
    expect(tile).toHaveTextContent("أميرات منحن إذن Google");
    expect(tile).toHaveAttribute("data-tone", "normal");
    expect(screen.getByTestId("admin-google-settings-link")).toHaveAttribute("href", "/admin/settings");
  });

  it("the same colours as the settings card: amber from 50, red from 80, plain once verified", async () => {
    google = base({ grants: grants(50) });
    const first = renderCard();
    expect(await screen.findByTestId("admin-google-grants")).toHaveAttribute("data-tone", "warn");
    first.unmount();

    google = base({ grants: grants(82) });
    const second = renderCard();
    expect(await screen.findByTestId("admin-google-grants")).toHaveAttribute("data-tone", "danger");
    second.unmount();

    settings = { ...settings, google_verified: true };
    renderCard();
    const tile = await screen.findByTestId("admin-google-grants");
    // Wait for the settings answer before reading the colour.
    await screen.findByTestId("admin-google-meet");
    await vi.waitFor(() => expect(tile).toHaveAttribute("data-tone", "normal"));
  });

  it("W4: without operations_settings (settings refused) the tile reads Google's review from her status", async () => {
    signIn(["google_admin"]);
    settings = null;
    google = base({ grants: grants(82) });
    status = { google_verified: true };
    const first = renderCard();
    const tile = await screen.findByTestId("admin-google-grants");
    await vi.waitFor(() => expect(get).toHaveBeenCalledWith("google/status"));
    await vi.waitFor(() => expect(tile).toHaveAttribute("data-tone", "normal"));
    first.unmount();

    status = { google_verified: false };
    renderCard();
    expect(await screen.findByTestId("admin-google-grants")).toHaveAttribute("data-tone", "danger");
  });

  it("no link for a google_admin holder without app_settings", async () => {
    signIn(["google_admin"]);
    renderCard();
    expect(await screen.findByTestId("admin-google-grants-hint")).toBeInTheDocument();
    expect(screen.queryByTestId("admin-google-settings-link")).toBeNull();
  });

  it("an older server without `grants` keeps AF-009's tile", async () => {
    google = base();
    renderCard();
    const tile = await screen.findByTestId("admin-google-grants");
    expect(tile).toHaveTextContent("7 / 100");
    expect(tile).toHaveTextContent(i18n.t("adminGoogle.lifetimeGrants"));
    expect(screen.queryByTestId("admin-google-settings-link")).toBeNull();
  });
});
