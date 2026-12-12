// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 2: «دعوة أميرة حلقة» on the users page (`POST /api/admin/staff`).

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

type Reply = () => Promise<unknown>;
let reply: Reply = async () => ({ data: {} });
const post = vi.fn<(url: string, body: unknown) => Promise<unknown>>(() => reply());
vi.mock("../../lib/api", () => ({
  api: { post: (url: string, body: unknown) => post(url, body) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, string>) =>
      opts ? `${key} ${Object.values(opts).join(" | ")}` : key,
    i18n: { language: "ar" },
  }),
}));

import { StaffInviteModal } from "./StaffInviteModal";

/** What axios rejects with for `409 {"error": "email_exists", ...}`. */
function emailExists(role: string) {
  return {
    isAxiosError: true,
    response: {
      status: 409,
      data: { error: "email_exists", code: "email_exists", id: "u-42", role },
    },
  };
}

function renderModal(onChangeRole = vi.fn(), onClose = vi.fn()) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <StaffInviteModal open onClose={onClose} onChangeRole={onChangeRole} />
    </QueryClientProvider>,
  );
  return { onChangeRole, onClose };
}

function fillAndSend(name: string, email: string) {
  fireEvent.change(screen.getByLabelText("auth.name"), { target: { value: name } });
  fireEvent.change(screen.getByLabelText("auth.email"), { target: { value: email } });
  fireEvent.click(screen.getByRole("button", { name: "users.staffInvite.submit" }));
}

describe("StaffInviteModal", () => {
  beforeEach(() => {
    post.mockClear();
  });

  it("invites a teacher by e-mail and always shows the sign-in link", async () => {
    reply = async () => ({
      data: {
        user: { id: "t-1", email: "new.teacher@example.com", name: "Mariam", role: "teacher" },
        email_sent: false,
        sign_in_url: "https://example.org/login",
      },
    });
    renderModal();
    fillAndSend("Mariam", " New.Teacher@example.com ");

    const done = await screen.findByTestId("staff-invite-done");
    expect(post).toHaveBeenCalledWith("admin/staff", {
      name: "Mariam",
      email: "New.Teacher@example.com",
      role: "teacher",
      locale: "ar",
    });
    expect(done).toHaveTextContent("users.staffInvite.done new.teacher@example.com");
    expect(done).toHaveTextContent("users.staffInvite.emailOff");
    expect(screen.getByLabelText("users.staffInvite.linkLabel")).toHaveValue("https://example.org/login");
  });

  it("says the e-mail went out when mail is configured", async () => {
    reply = async () => ({
      data: {
        user: { id: "t-2", email: "t2@example.com", name: "Aisha", role: "teacher" },
        email_sent: true,
        sign_in_url: "https://example.org/login",
      },
    });
    renderModal();
    fillAndSend("Aisha", "t2@example.com");
    expect(await screen.findByTestId("staff-invite-done")).toHaveTextContent("users.staffInvite.emailSent");
  });

  it("offers the role change when the address belongs to a student (409 email_exists)", async () => {
    reply = () => Promise.reject(emailExists("student"));
    const { onChangeRole } = renderModal();
    fillAndSend("Fatma", "Student@example.com");

    const exists = await screen.findByTestId("staff-email-exists");
    expect(exists).toHaveTextContent("users.staffInvite.exists");
    expect(screen.queryByTestId("staff-invite-done")).toBeNull();

    fireEvent.click(screen.getByRole("button", { name: "users.staffInvite.changeRoleInstead" }));
    expect(onChangeRole).toHaveBeenCalledWith({ id: "u-42", role: "student", email: "student@example.com" });
  });

  it("only explains when the address already belongs to a teacher or an admin", async () => {
    reply = () => Promise.reject(emailExists("admin"));
    renderModal();
    fillAndSend("Someone", "boss@example.com");
    expect(await screen.findByTestId("staff-email-exists")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "users.staffInvite.changeRoleInstead" })).toBeNull();
  });

  it("shows a refused address as a message", async () => {
    reply = () =>
      Promise.reject({
        isAxiosError: true,
        response: { status: 400, data: { error: "invalid_email", code: "invalid_email" } },
      });
    renderModal();
    fillAndSend("Someone", "not-an-address@x");
    expect(await screen.findByText("users.staffInvite.errors.invalidEmail")).toBeInTheDocument();
  });
});
