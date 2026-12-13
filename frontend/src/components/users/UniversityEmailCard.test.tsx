// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024: the university e-mail card on the admin's user page.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

const post = vi.fn<(url: string, body: unknown) => Promise<{ data: object }>>(async () => ({ data: {} }));
vi.mock("../../lib/api", () => ({
  api: { post: (url: string, body: unknown) => post(url, body) },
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

function renderCard(status: UniversityEmailAdminView, onChanged = vi.fn()) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <UniversityEmailCard userId="st1" status={status} onChanged={onChanged} />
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

  it("says when the check is not needed", () => {
    renderCard({ ...pending, required: false, email: null, domains: [] });
    expect(screen.getByText("users.universityEmail.none")).toBeInTheDocument();
    expect(screen.getByText("users.universityEmail.notRequired")).toBeInTheDocument();
  });
});
