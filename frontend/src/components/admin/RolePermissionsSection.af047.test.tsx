// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-047: group «الشهادات» on «صلاحيات الأدوار»: مشرفات الأميرات يُصدرن (on)
// and الأميرات يُصدرن (off), each with its description, the confirm box, and
// read-only for platform staff.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const DEFAULTS: Record<string, boolean> = {
  teacher_create_rooms: true,
  supervisor_manage: true,
  supervisor_issue_certificates: true,
  teacher_issue_certificates: false,
};

let stored: Record<string, boolean> = {};
function body() {
  return {
    switches: Object.entries(DEFAULTS).map(([key, def]) => ({
      key,
      enabled: stored[key] ?? def,
      default: def,
      applies_to: key.startsWith("supervisor") ? "supervisor" : "teacher",
      updated_at: null,
    })),
  };
}
const get = vi.fn(async () => ({ data: body() }));
const put = vi.fn(async (_url: string, input: { key: string; enabled: boolean }) => {
  stored = { ...stored, [input.key]: input.enabled };
  return { data: body() };
});
vi.mock("../../lib/api", () => ({
  api: {
    get: () => get(),
    put: (url: string, input: { key: string; enabled: boolean }) => put(url, input),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, string>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { RolePermissionsSection } from "./RolePermissionsSection";

function renderSection(readOnly = false) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <RolePermissionsSection readOnly={readOnly} />
    </QueryClientProvider>,
  );
}

describe("RolePermissionsSection: certificates (AF-047)", () => {
  beforeEach(() => {
    stored = {};
    get.mockClear();
    put.mockClear();
  });

  it("shows the two certificate switches in their own group, supervisors on and teachers off", async () => {
    renderSection();
    const group = await screen.findByTestId("role-group-certificates");
    expect(group).toHaveTextContent("rolePermissions.groups.certificates");
    const sup = within(group).getByTestId("role-switch-supervisor_issue_certificates");
    const tea = within(group).getByTestId("role-switch-teacher_issue_certificates");
    expect(sup).toHaveAttribute("aria-checked", "true");
    expect(tea).toHaveAttribute("aria-checked", "false");
    expect(group).toHaveTextContent("rolePermissions.switches.supervisor_issue_certificates.label");
    expect(group).toHaveTextContent("rolePermissions.switches.supervisor_issue_certificates.description");
    expect(group).toHaveTextContent("rolePermissions.switches.teacher_issue_certificates.description");
    // Not in the other groups.
    expect(within(screen.getByTestId("role-group-supervisors")).queryByTestId("role-switch-supervisor_issue_certificates")).toBeNull();
    expect(within(screen.getByTestId("role-group-teachers")).queryByTestId("role-switch-teacher_issue_certificates")).toBeNull();
  });

  it("asks before giving issuing to the أميرات, then saves", async () => {
    renderSection();
    fireEvent.click(await screen.findByTestId("role-switch-teacher_issue_certificates"));
    const confirm = screen.getByTestId("role-switch-confirm-teacher_issue_certificates");
    expect(confirm).toHaveTextContent("rolePermissions.confirmOn rolePermissions.switches.teacher_issue_certificates.label");
    expect(put).not.toHaveBeenCalled();
    fireEvent.click(within(confirm).getByRole("button", { name: "rolePermissions.turnOn" }));
    await waitFor(() =>
      expect(put).toHaveBeenCalledWith("admin/role-settings", { key: "teacher_issue_certificates", enabled: true }),
    );
    await waitFor(() =>
      expect(screen.getByTestId("role-switch-teacher_issue_certificates")).toHaveAttribute("aria-checked", "true"),
    );
  });

  it("says what turning the supervisors' switch off does", async () => {
    renderSection();
    fireEvent.click(await screen.findByTestId("role-switch-supervisor_issue_certificates"));
    expect(screen.getByTestId("role-switch-confirm-supervisor_issue_certificates")).toHaveTextContent(
      "rolePermissions.switches.supervisor_issue_certificates.off",
    );
  });

  it("is read-only for platform staff", async () => {
    renderSection(true);
    const sw = await screen.findByTestId("role-switch-teacher_issue_certificates");
    expect(sw).toBeDisabled();
    fireEvent.click(sw);
    expect(screen.queryByTestId("role-switch-confirm-teacher_issue_certificates")).toBeNull();
    expect(put).not.toHaveBeenCalled();
  });
});
