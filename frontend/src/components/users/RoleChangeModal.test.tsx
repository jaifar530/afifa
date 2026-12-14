// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 4: «تغيير الدور» for a supervisor who follows teachers. Her
// teachers go to another supervisor (`reassign_to`) or to no one (`unassign`);
// without a choice the server answers `409 supervisor_has_teachers`.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

let board = {
  supervisors: [
    {
      id: "s-1",
      name: "Supervisor One",
      email: "s1@example.com",
      never_signed_in: false,
      teachers: [
        { id: "t-1", name: "T1", email: "t1@example.com", rooms_count: 1, students_count: 2, never_signed_in: false },
        { id: "t-2", name: "T2", email: "t2@example.com", rooms_count: 0, students_count: 0, never_signed_in: false },
      ],
    },
    { id: "s-2", name: "Supervisor Two", email: "s2@example.com", never_signed_in: false, teachers: [] },
  ],
  unassigned: [],
};
type Reply = () => Promise<unknown>;
let reply: Reply = async () => ({ data: { id: "s-1", role: "teacher" } });
const put = vi.fn<(url: string, body: unknown) => Promise<unknown>>(() => reply());
vi.mock("../../lib/api", () => ({
  api: {
    get: async () => ({ data: board }),
    put: (url: string, body: unknown) => put(url, body),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { RoleChangeModal } from "./RoleChangeModal";
import { useAuthStore } from "../../stores/authStore";
import { superAdmin } from "../../test/af031Users";

// AF-031: the viewer is the super admin (the role offers follow the rank rule).
useAuthStore.setState({ user: superAdmin(), isLoading: false });

function renderModal(role: "supervisor" | "teacher", suggestedRole?: "teacher" | "supervisor" | "student") {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const onClose = vi.fn();
  render(
    <QueryClientProvider client={qc}>
      <RoleChangeModal
        open
        target={{ id: role === "supervisor" ? "s-1" : "t-1", label: "Someone", role }}
        suggestedRole={suggestedRole}
        onClose={onClose}
      />
    </QueryClientProvider>,
  );
  return { onClose };
}

describe("RoleChangeModal for a supervisor", () => {
  beforeEach(() => {
    put.mockClear();
    reply = async () => ({ data: { id: "s-1", role: "teacher" } });
  });

  it("asks where her teachers go, and moves them to the chosen supervisor", async () => {
    const { onClose } = renderModal("supervisor", "teacher");
    const box = await screen.findByTestId("supervisor-teachers");
    expect(box).toHaveTextContent("users.roleDialog.teachersTitle (2)");
    const picker = within(box).getByLabelText("users.roleDialog.reassignTo");
    // Not herself: only the other supervisors.
    expect(within(picker).queryByText("Supervisor One")).toBeNull();
    fireEvent.change(picker, { target: { value: "s-2" } });
    fireEvent.click(screen.getByRole("button", { name: "users.roleDialog.submit" }));
    await waitFor(() =>
      expect(put).toHaveBeenCalledWith("admin/users/s-1/role", { role: "teacher", reassign_to: "s-2" }),
    );
    await waitFor(() => expect(onClose).toHaveBeenCalled());
  });

  it("can leave her teachers without a supervisor", async () => {
    renderModal("supervisor", "student");
    const box = await screen.findByTestId("supervisor-teachers");
    fireEvent.click(within(box).getByLabelText("users.roleDialog.unassign"));
    fireEvent.click(screen.getByRole("button", { name: "users.roleDialog.submit" }));
    await waitFor(() =>
      expect(put).toHaveBeenCalledWith("admin/users/s-1/role", { role: "student", unassign: true }),
    );
  });

  it("shows the server's count when it still has teachers for her (409)", async () => {
    board = { ...board, supervisors: [{ ...board.supervisors[0], teachers: [] }, board.supervisors[1]] };
    reply = () =>
      Promise.reject({
        isAxiosError: true,
        response: { status: 409, data: { error: "supervisor_has_teachers", code: "supervisor_has_teachers", count: 3 } },
      });
    renderModal("supervisor", "teacher");
    fireEvent.click(await screen.findByRole("button", { name: "users.roleDialog.submit" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("users.roleChange.supervisorHasTeachers 3");
    expect(screen.getByTestId("supervisor-teachers")).toHaveTextContent("users.roleDialog.teachersTitle (3)");
  });

  it("explains that a teacher who becomes a supervisor keeps her halaqat", async () => {
    renderModal("teacher", "supervisor");
    expect(await screen.findByRole("note")).toHaveTextContent("users.roleDialog.toSupervisorNote");
    expect(screen.queryByTestId("supervisor-teachers")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "users.roleDialog.submit" }));
    await waitFor(() => expect(put).toHaveBeenCalledWith("admin/users/t-1/role", { role: "supervisor" }));
  });
});
