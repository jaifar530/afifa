// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 2: «سجلّ التدقيق» (`GET /api/admin/audit-log`), read only.

import { beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

type Params = { page?: number; action?: string };
const entry = (id: number, action: string, extra: Record<string, unknown> = {}) => ({
  id,
  at: "2026-12-12T08:30:00Z",
  actor_id: "a-1",
  actor_email: "admin@example.com",
  actor_role: "admin",
  actor_name: "Head Admin",
  action,
  target_type: "user",
  target_id: "u-1",
  target_label: "teacher@example.com",
  details: {},
  ip: "10.20.30.40",
  ...extra,
});

let total = 2;
const get = vi.fn(async (_url: string, opts?: { params?: Params }) => {
  const params = opts?.params ?? {};
  const items =
    params.action === "admin_created"
      ? [
          entry(9, "admin_created", {
            actor_id: null,
            actor_email: "cli",
            actor_name: null,
            target_label: "root@example.com",
            ip: null,
          }),
        ]
      : [
          entry(2, "role_changed", { details: { from: "student", to: "teacher", dropped_enrollments: 2 } }),
          entry(1, "setting_changed", {
            target_type: "setting",
            target_id: null,
            target_label: "role.teacher_invite_students",
            details: { key: "teacher_invite_students", from: true, to: false },
          }),
        ];
  return { data: { items, total: params.action ? items.length : total, page: params.page ?? 1, per_page: 50 } };
});
// AF-042: the «شرح بالفيديو» button fetches its own list; not under test here.
vi.mock("../../components/help/VideoGuideButton", () => ({ VideoGuideButton: () => null }));
vi.mock("../../lib/api", () => ({
  api: { get: (url: string, opts?: { params?: Params }) => get(url, opts) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) =>
      opts ? `${key} ${Object.values(opts).join(" | ")}` : key,
    i18n: { language: "en" },
  }),
}));

import { AuditLogPage } from "./AuditLogPage";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <AuditLogPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("AuditLogPage", () => {
  beforeAll(() => {
    // Radix Select needs these in jsdom.
    Element.prototype.scrollIntoView ??= () => {};
    Element.prototype.hasPointerCapture ??= () => false;
    Element.prototype.releasePointerCapture ??= () => {};
  });

  beforeEach(() => {
    total = 2;
    get.mockClear();
  });

  it("lists the changes newest first, in words, with who did them", async () => {
    renderPage();
    const rows = await screen.findAllByTestId("audit-log-entry");
    expect(get).toHaveBeenCalledWith("admin/audit-log", expect.objectContaining({ params: { page: 1 } }));
    expect(rows).toHaveLength(2);

    expect(rows[0]).toHaveTextContent("auditLog.actions.role_changed");
    expect(rows[0]).toHaveTextContent("teacher@example.com");
    expect(rows[0]).toHaveTextContent("auditLog.details.roleChanged auth.student | auth.teacher");
    expect(rows[0]).toHaveTextContent("auditLog.details.dropped 2");
    expect(rows[0]).toHaveTextContent("Head Admin");
    expect(rows[0]).toHaveTextContent("10.20.30.40");
    // Muscat time: 08:30 UTC is 12:30 in Oman.
    expect(within(rows[0]!).getByText(/12:30/)).toBeInTheDocument();

    expect(rows[1]).toHaveTextContent("auditLog.actions.setting_changed");
    expect(rows[1]).toHaveTextContent(
      "auditLog.details.settingOff rolePermissions.switches.teacher_invite_students.label",
    );
    // Read only: no edit or delete anywhere.
    expect(screen.queryByRole("button", { name: /common\.(edit|delete)/ })).toBeNull();
  });

  it("filters by kind of change and names the command line as the actor", async () => {
    renderPage();
    await screen.findAllByTestId("audit-log-entry");

    const filter = screen.getByRole("combobox", { name: "auditLog.filterLabel" });
    fireEvent.keyDown(filter, { key: "ArrowDown" });
    fireEvent.click(await screen.findByRole("option", { name: "auditLog.actions.admin_created" }));

    await waitFor(() =>
      expect(get).toHaveBeenLastCalledWith(
        "admin/audit-log",
        expect.objectContaining({ params: { page: 1, action: "admin_created" } }),
      ),
    );
    await waitFor(() => expect(screen.getAllByTestId("audit-log-entry")).toHaveLength(1));
    const row = screen.getByTestId("audit-log-entry");
    expect(row).toHaveTextContent("auditLog.actions.admin_created");
    expect(row).toHaveTextContent("auditLog.cli");
  });

  it("pages through 50 entries at a time", async () => {
    total = 120;
    renderPage();
    await screen.findAllByTestId("audit-log-entry");
    fireEvent.click(screen.getByRole("button", { name: "common.pagination.next" }));
    await waitFor(() =>
      expect(get).toHaveBeenLastCalledWith("admin/audit-log", expect.objectContaining({ params: { page: 2 } })),
    );
  });

  it("shows an error when the log cannot be loaded", async () => {
    get.mockImplementationOnce(async () => {
      throw new Error("down");
    });
    renderPage();
    expect(await screen.findByRole("alert")).toHaveTextContent("auditLog.loadError");
  });
});
