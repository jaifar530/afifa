// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: «شهاداتي». A student sees her issued certificates as cards and the
// page marks them seen after loading; staff who issue also get «ما أصدرتُه»
// with revoke and re-issue only on the ones they issued.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { useAuthStore } from "../../stores/authStore";
import type { Certificate } from "../../lib/certificates";
import type { User } from "../../types";

function cert(id: string, extra: Partial<Certificate> = {}): Certificate {
  return {
    id,
    serial: `AF-${id.toUpperCase().padEnd(5, "0").slice(0, 5)}-00000`,
    template_id: "tpl-1",
    template_name: "شهادة جزء عمّ",
    kind: "memorization",
    student_id: "s-1",
    printed_name: "فاطمة بنت سالم بن حمد البوسعيدية",
    current_full_name: "فاطمة بنت سالم بن حمد البوسعيدية",
    name_changed: false,
    room_id: "r-1",
    room_name: "حلقة نور البيان",
    achievement: "حفظ جزء عمّ",
    grade: null,
    issued_on: "2026-12-12",
    hijri: { y: 1448, m: 7, d: 3 },
    status: "issued",
    issued_by: "t-1",
    issued_by_name: "نورة",
    revoked_at: null,
    replaced_by_serial: null,
    created_at: "2026-12-12T10:00:00Z",
    seen_at: null,
    ...extra,
  };
}

const get = vi.fn<(url: string, opts?: unknown) => Promise<{ data: unknown }>>(async (url) => {
  if (url === "certificates/mine") {
    return { data: { items: [cert("c1"), cert("c2", { seen_at: "2026-12-12T11:00:00Z" })], unseen_count: 1 } };
  }
  if (url === "certificates") {
    return {
      data: {
        items: [cert("c3", { issued_by: "t-1" }), cert("c4", { issued_by: "someone-else", printed_name: "Other" })],
        total: 2,
        page: 1,
        per_page: 20,
      },
    };
  }
  if (url.endsWith("/thumb.png")) return { data: new Blob(["x"], { type: "image/png" }) };
  return { data: null };
});
const post = vi.fn<(url: string, body?: unknown) => Promise<{ data: null }>>(async () => ({ data: null }));
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: unknown) => get(url, opts),
    post: (url: string, body?: unknown) => post(url, body),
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

import { CertificatesPage } from "./CertificatesPage";

function renderAs(permissions: string[], role: User["role"] = "student") {
  useAuthStore.setState({ user: { id: "t-1", name: "U", email: "u@example.com", role, permissions } as User });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <CertificatesPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("CertificatesPage", () => {
  beforeEach(() => {
    get.mockClear();
    post.mockClear();
    URL.createObjectURL = vi.fn(() => "blob:thumb");
    URL.revokeObjectURL = vi.fn();
  });

  it("shows a student's certificates as cards and marks them seen after loading", async () => {
    renderAs(["room_join"]);
    const card = await screen.findByTestId("my-certificate-c1");
    expect(within(card).getByText("شهادة جزء عمّ")).toBeInTheDocument();
    expect(within(card).getByText("certificates.mine.newBadge")).toBeInTheDocument();
    expect(within(screen.getByTestId("my-certificate-c2")).queryByText("certificates.mine.newBadge")).toBeNull();
    expect(within(card).getByRole("button", { name: /certificates\.actions\.downloadPdf/ })).toBeEnabled();
    expect(within(card).getByRole("button", { name: /certificates\.actions\.downloadPng/ })).toBeEnabled();
    expect(within(card).getByRole("button", { name: /certificates\.actions\.copyLinkAria/ })).toBeEnabled();
    // AF-069: the verification page opens from the card, in a new tab.
    const verify = within(card).getByRole("link", { name: "certificates.actions.openVerify" });
    expect(verify).toHaveAttribute("href", expect.stringMatching(/\/c\/AF-/));
    expect(verify).toHaveAttribute("target", "_blank");
    await waitFor(() => expect(post).toHaveBeenCalledWith("certificates/mine/seen", undefined));
    // The thumbnail is a blob URL fetched with the token, never a URL carrying it.
    await waitFor(() => expect(within(card).getByRole("img")).toHaveAttribute("src", "blob:thumb"));
    // No staff tab and no issue button for a student.
    expect(screen.queryByText("certificates.mine.tabIssued")).toBeNull();
    expect(screen.queryByText("certificates.mine.issueButton")).toBeNull();
  });

  it("gives staff «ما أصدرتُه» with revoke and re-issue only on her own", async () => {
    renderAs(["certificates_issue"], "teacher");
    expect(screen.getByRole("link", { name: /certificates\.mine\.issueButton/ })).toHaveAttribute(
      "href",
      "/certificates/issue",
    );
    const tab = screen.getByRole("tab", { name: "certificates.mine.tabIssued" });
    fireEvent.mouseDown(tab);
    fireEvent.click(tab);
    const own = await screen.findByTestId("issued-row-c3");
    expect(within(own).getByRole("button", { name: /certificates\.actions\.revoke/ })).toBeInTheDocument();
    expect(within(own).getByRole("button", { name: /certificates\.actions\.reissue/ })).toBeInTheDocument();
    const other = screen.getByTestId("issued-row-c4");
    expect(within(other).queryByRole("button", { name: /certificates\.actions\.revoke/ })).toBeNull();
    expect(within(other).queryByRole("button", { name: /certificates\.actions\.reissue/ })).toBeNull();
  });
});
