// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024: the university e-mail card on the admin's user page.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const post = vi.fn<(url: string, body: unknown) => Promise<{ data: object }>>(async () => ({ data: {} }));
const put = vi.fn<(url: string, body: unknown) => Promise<{ data: object }>>(async () => ({ data: {} }));
const institutions = [
  { code: "utas", name_ar: "جامعة التقنية", name_en: "UTAS", kind: "university", enabled: true, email_domains: ["utas.edu.om"] },
  { code: "school1", name_ar: "مدرسة", name_en: "School", kind: "school", enabled: true, email_domains: [] },
];
const get = vi.fn(async (url: string) => {
  if (url === "admin/institutions") return { data: institutions };
  throw new Error(`unexpected ${url}`);
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    post: (url: string, body: unknown) => post(url, body),
    put: (url: string, body: unknown) => put(url, body),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts && "name" in opts ? `${key}:${String(opts.name)}` : key),
    i18n: { language: "ar" },
  }),
}));

import { useAuthStore } from "../../stores/authStore";
import type { UniversityEmailAdminView, User } from "../../types";
import { UniversityEmailCard } from "./UniversityEmailCard";

const pending: UniversityEmailAdminView = {
  applies: true,
  required: true,
  email: "s1@utas.edu.om",
  verified_at: null,
  verified_by: null,
  verified_by_name: null,
  domains: ["utas.edu.om"],
};

function renderCard(status: UniversityEmailAdminView, onChanged = vi.fn(), universityCode: string | null = "utas") {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <UniversityEmailCard userId="st1" status={status} universityCode={universityCode} onChanged={onChanged} />
    </QueryClientProvider>,
  );
  return onChanged;
}

function signedIn(permissions: string[]) {
  useAuthStore.setState({ user: { id: "a1", role: "admin", permissions } as unknown as User });
}

describe("UniversityEmailCard", () => {
  beforeEach(() => {
    post.mockClear();
    put.mockClear();
    get.mockClear();
    signedIn(["users_manage", "university_email_verify_manual"]);
  });

  it("shows a pending address and confirms it by hand after a second press", async () => {
    const onChanged = renderCard(pending);
    expect(screen.getByText("s1@utas.edu.om")).toBeInTheDocument();
    expect(screen.getByText("users.universityEmail.pending")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("university-email-manual"));
    expect(post).not.toHaveBeenCalled();
    expect(screen.getByText("users.universityEmail.manualConfirm")).toBeInTheDocument();
    fireEvent.click(screen.getByTestId("university-email-manual-confirm"));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("admin/users/st1/university-email/verify", { email: "s1@utas.edu.om" }),
    );
    expect(await screen.findByRole("status")).toHaveTextContent("users.universityEmail.manualDone");
    expect(onChanged).toHaveBeenCalled();
  });

  it("offers no manual confirmation without the permission, or once verified", () => {
    signedIn(["users_manage"]);
    renderCard(pending);
    expect(screen.queryByTestId("university-email-manual")).toBeNull();
  });

  it("says who confirmed by hand", () => {
    renderCard({
      ...pending,
      required: false,
      verified_at: "2026-12-13T10:00:00Z",
      verified_by: "a1",
      verified_by_name: "الإدارة",
    });
    expect(screen.getByText("users.universityEmail.verifiedManually:الإدارة")).toBeInTheDocument();
    expect(screen.queryByTestId("university-email-manual")).toBeNull();
  });

  // Fix pass 1 (finding 4): a pending student cannot move herself to an
  // institution without domains; the admin can, here.
  it("f04 lets the admin change the institution", async () => {
    const onChanged = renderCard(pending);
    expect(await screen.findByText("users.universityEmail.institution.current:جامعة التقنية")).toBeInTheDocument();
    const save = screen.getByTestId("institution-change-save");
    expect(save).toBeDisabled();
    fireEvent.change(screen.getByLabelText("users.universityEmail.institution.change"), { target: { value: "school1" } });
    expect(save).not.toBeDisabled();
    fireEvent.click(save);
    await waitFor(() => expect(put).toHaveBeenCalledWith("admin/users/st1/institution", { university_code: "school1" }));
    expect(await screen.findByRole("status")).toHaveTextContent("users.universityEmail.institution.saved");
    expect(onChanged).toHaveBeenCalled();
  });

  it("f04 offers no institution change without the permission", () => {
    signedIn(["users_manage"]);
    renderCard(pending);
    expect(screen.queryByTestId("institution-change")).toBeNull();
    expect(get).not.toHaveBeenCalledWith("admin/institutions");
  });

  it("says when the check is not needed", () => {
    renderCard({ ...pending, required: false, email: null, domains: [] });
    expect(screen.getByText("users.universityEmail.none")).toBeInTheDocument();
    expect(screen.getByText("users.universityEmail.notRequired")).toBeInTheDocument();
  });
});
