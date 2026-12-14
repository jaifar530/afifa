// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 2: «دعوة أميرة حلقة» on the users page (`POST /api/admin/staff`).
// Phase 4: the role is a choice (أميرة / مشرفة), with a supervisor picker for a teacher.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

type Reply = () => Promise<unknown>;
let reply: Reply = async () => ({ data: {} });
const post = vi.fn<(url: string, body: unknown) => Promise<unknown>>(() => reply());
const board = {
  supervisors: [
    { id: "s-1", name: "Supervisor One", email: "s1@example.com", never_signed_in: false, teachers: [] },
    { id: "s-2", name: "Supervisor Two", email: "s2@example.com", never_signed_in: false, teachers: [] },
  ],
  unassigned: [],
};
vi.mock("../../lib/api", () => ({
  api: {
    post: (url: string, body: unknown) => post(url, body),
    get: async () => ({ data: board }),
  },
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
import { useAuthStore } from "../../stores/authStore";
import { superAdmin } from "../../test/af031Users";

// AF-031: the viewer is the super admin (the role offers follow the rank rule).
useAuthStore.setState({ user: superAdmin(), isLoading: false });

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
    // Phase 4: with the role chosen in the dialog.
    expect(onChangeRole).toHaveBeenCalledWith({ id: "u-42", role: "student", email: "student@example.com" }, "teacher");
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

  it("invites a teacher with her supervisor", async () => {
    reply = async () => ({
      data: { user: { id: "t-3", email: "t3@example.com", name: "Huda", role: "teacher" }, email_sent: true, sign_in_url: "x" },
    });
    renderModal();
    expect(screen.getByLabelText("users.staffInvite.roleTeacher")).toBeChecked();
    const picker = screen.getByLabelText("users.staffInvite.supervisorLabel");
    await waitFor(() => expect(picker).toHaveTextContent("Supervisor Two"));
    fireEvent.change(picker, { target: { value: "s-2" } });
    fillAndSend("Huda", "t3@example.com");
    await screen.findByTestId("staff-invite-done");
    expect(post).toHaveBeenCalledWith("admin/staff", {
      name: "Huda",
      email: "t3@example.com",
      role: "teacher",
      locale: "ar",
      supervisor_id: "s-2",
    });
  });

  it("invites a supervisor: no supervisor picker, role supervisor", async () => {
    reply = async () => ({
      data: { user: { id: "s-9", email: "s9@example.com", name: "Mona", role: "supervisor" }, email_sent: true, sign_in_url: "x" },
    });
    renderModal();
    fireEvent.click(screen.getByLabelText("users.staffInvite.roleSupervisor"));
    expect(screen.queryByLabelText("users.staffInvite.supervisorLabel")).toBeNull();
    fillAndSend("Mona", "s9@example.com");
    await screen.findByTestId("staff-invite-done");
    expect(post).toHaveBeenCalledWith("admin/staff", {
      name: "Mona",
      email: "s9@example.com",
      role: "supervisor",
      locale: "ar",
    });
  });

  it("offers a teacher's address the change to supervisor", async () => {
    reply = () => Promise.reject(emailExists("teacher"));
    const { onChangeRole } = renderModal();
    fireEvent.click(screen.getByLabelText("users.staffInvite.roleSupervisor"));
    fillAndSend("Amal", "amal@example.com");
    await screen.findByTestId("staff-email-exists");
    fireEvent.click(screen.getByRole("button", { name: "users.staffInvite.changeRoleToSupervisor" }));
    expect(onChangeRole).toHaveBeenCalledWith({ id: "u-42", role: "teacher", email: "amal@example.com" }, "supervisor");
  });

  it("shows a refused supervisor as a message", async () => {
    reply = () =>
      Promise.reject({
        isAxiosError: true,
        response: { status: 400, data: { error: "invalid_supervisor", code: "invalid_supervisor" } },
      });
    renderModal();
    fillAndSend("Someone", "someone@example.com");
    expect(await screen.findByText("users.staffInvite.errors.invalidSupervisor")).toBeInTheDocument();
  });
});
