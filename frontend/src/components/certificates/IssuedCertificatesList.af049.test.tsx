// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 phase W2 (SM6, M28): the issued-certificates «مقرر» filter names each
// مقرر with its year («مقرر سورة الملك · 1448»); a custom name is shown as
// stored with its year; an answer without the year gives the name alone.

import { describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { useAuthStore } from "../../stores/authStore";
import type { User } from "../../types";

const get = vi.fn<(url: string, opts?: unknown) => Promise<{ data: unknown }>>(async (url) => {
  if (url === "certificates")
    return { data: { items: [], total: 0, page: 1, per_page: 20, certificate_emails_waiting: 0, certificate_email_limit: 40 } };
  if (url === "rooms") return { data: { items: [], total: 0 } };
  if (url === "admin/courses")
    return {
      data: [
        { id: "c-1", name_ar: "سورة الملك", name_en: "Surah Al-Mulk", surah: 67, academic_year: "1448" },
        { id: "c-0", name_ar: "مقرر الربيع", name_en: "Spring", surah: 19, academic_year: "1447" },
        { id: "c-9", name_ar: "مقرر قديم", name_en: null },
      ],
    };
  return { data: [] };
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string, opts?: unknown) => get(url, opts), post: vi.fn() },
  getApiBaseUrl: () => "/api",
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { IssuedCertificatesList } from "./IssuedCertificatesList";

describe("the certificates «مقرر» filter (AF-049 W2)", () => {
  it("names each مقرر with its year", async () => {
    useAuthStore.setState({
      user: {
        id: "u-1",
        name: "X",
        role: "admin",
        permissions: ["certificates_issue", "certificates_release", "certificates_all", "courses_manage"],
      } as unknown as User,
    });
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <MemoryRouter>
          <IssuedCertificatesList mode="all" userId="u-1" />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    const select = await screen.findByTestId("filter-course");
    const labels = within(select)
      .getAllByRole("option")
      .map((o) => o.textContent);
    expect(labels).toContain("courses.courseTitleWithYear سورة الملك | 1448");
    expect(labels).toContain("مقرر الربيع · 1447");
    expect(labels).toContain("مقرر قديم");
  });
});
