// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: «الشهادات» for the admin. Template cards with their status and
// count; a new template from a starter opens the builder; the issued tab
// marks a certificate whose student's name changed.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes } from "react-router-dom";
import { useAuthStore } from "../../../stores/authStore";
import type { User } from "../../../types";

const TEMPLATES = [
  { id: "tpl-1", name: "Classic", kind: "completion", status: "published", teachers_can_issue: true, version: 2, issued_count: 4, updated_at: "2026-12-12T10:00:00Z" },
  { id: "tpl-2", name: "Fresh", kind: "attendance", status: "draft", teachers_can_issue: false, version: 1, issued_count: 0, updated_at: "2026-12-12T10:00:00Z" },
];

const get = vi.fn<(url: string, opts?: unknown) => Promise<{ data: unknown }>>(async (url) => {
  if (url === "certificate-templates") return { data: TEMPLATES };
  if (url === "certificates") {
    return {
      data: {
        items: [
          {
            id: "c-1",
            serial: "AF-K7QXM-2PD4T",
            template_id: "tpl-1",
            template_name: "Classic",
            kind: "completion",
            student_id: "s-1",
            printed_name: "Old Name",
            current_full_name: "New Name",
            name_changed: true,
            room_id: "r-1",
            room_name: "Halaqah",
            achievement: null,
            grade: null,
            issued_on: "2026-12-12",
            hijri: { y: 1448, m: 7, d: 3 },
            status: "issued",
            issued_by: "t-9",
            issued_by_name: "Teacher",
            revoked_at: null,
            replaced_by_serial: null,
            created_at: "",
            seen_at: null,
          },
        ],
        total: 1,
        page: 1,
        per_page: 20,
      },
    };
  }
  if (url.endsWith("thumb.png")) return { data: new Blob(["x"]) };
  return { data: [] };
});
const post = vi.fn<(url: string, body?: unknown) => Promise<{ data: unknown }>>(async (url) => {
  if (url === "certificate-templates/from-starter") return { data: { id: "tpl-new" } };
  return { data: null };
});
vi.mock("../../../lib/api", () => ({
  api: {
    get: (url: string, opts?: unknown) => get(url, opts),
    post: (url: string, body?: unknown) => post(url, body),
    delete: vi.fn(async () => ({ data: null })),
  },
  getApiBaseUrl: () => "/api",
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { AdminCertificatesPage } from "./AdminCertificatesPage";

function renderAt(path: string) {
  useAuthStore.setState({
    user: {
      id: "a-1",
      name: "Admin",
      email: "a@example.com",
      role: "admin",
      permissions: ["certificate_templates", "certificates_issue", "certificates_all"],
    } as User,
  });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[path]}>
        <Routes>
          <Route path="/admin/certificates" element={<AdminCertificatesPage />} />
          <Route path="/admin/certificates/templates/:id" element={<p>builder opened</p>} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("AdminCertificatesPage", () => {
  beforeEach(() => {
    get.mockClear();
    post.mockClear();
    URL.createObjectURL = vi.fn(() => "blob:x");
    URL.revokeObjectURL = vi.fn();
  });

  it("lists templates with status, count and the actions each status allows", async () => {
    renderAt("/admin/certificates");
    const classic = await screen.findByTestId("template-card-tpl-1");
    expect(within(classic).getByText("certificates.templateStatus.published")).toBeInTheDocument();
    expect(within(classic).getByText("certificates.templates.issuedCount 4")).toBeInTheDocument();
    expect(within(classic).getByText("certificates.templates.teachersCanIssue")).toBeInTheDocument();
    expect(within(classic).getByRole("button", { name: /templates\.archive/ })).toBeInTheDocument();
    // Certificates were issued from it: no delete.
    expect(within(classic).queryByRole("button", { name: /templates\.delete/ })).toBeNull();
    const fresh = screen.getByTestId("template-card-tpl-2");
    expect(within(fresh).getByRole("button", { name: /templates\.publish/ })).toBeInTheDocument();
    expect(within(fresh).getByRole("button", { name: /templates\.delete/ })).toBeInTheDocument();
    expect(within(fresh).getByRole("link", { name: /templates\.edit/ })).toHaveAttribute(
      "href",
      "/admin/certificates/templates/tpl-2",
    );
  });

  it("creates a template from a starter and opens the builder", async () => {
    renderAt("/admin/certificates");
    await screen.findByTestId("template-card-tpl-1");
    fireEvent.click(screen.getByRole("button", { name: /certificates\.templates\.new/ }));
    fireEvent.click(screen.getByRole("radio", { name: /certificates\.starters\.modern\.title/ }));
    fireEvent.change(screen.getByPlaceholderText("certificates.templates.namePlaceholder"), {
      target: { value: "Term one" },
    });
    fireEvent.click(screen.getByRole("button", { name: "certificates.templates.create" }));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("certificate-templates/from-starter", {
        starter: "modern",
        name: "Term one",
        kind: "completion",
      }),
    );
    expect(await screen.findByText("builder opened")).toBeInTheDocument();
  });

  it("shows «تغيّر الاسم» in the issued tab", async () => {
    renderAt("/admin/certificates?tab=issued");
    const row = await screen.findByTestId("issued-row-c-1");
    expect(within(row).getByText("certificates.issued.nameChanged")).toBeInTheDocument();
    expect(within(row).getByText("AF-K7QXM-2PD4T")).toBeInTheDocument();
    // The admin may revoke and re-issue any certificate.
    expect(within(row).getByRole("button", { name: /actions\.revoke/ })).toBeInTheDocument();
    expect(within(row).getByRole("button", { name: /actions\.reissue/ })).toBeInTheDocument();
  });
});
