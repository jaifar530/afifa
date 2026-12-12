// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 4: «الإشراف» (`/admin/supervision`): a column per supervisor and
// «بلا مشرفة»; a teacher moves with «نقل إلى».

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";

const teacher = (id: string, name: string, extra: Record<string, unknown> = {}) => ({
  id,
  name,
  email: `${id}@example.com`,
  rooms_count: 2,
  students_count: 7,
  never_signed_in: false,
  ...extra,
});

let board = {
  supervisors: [
    { id: "s-1", name: "Supervisor One", email: "s1@example.com", never_signed_in: false, teachers: [teacher("t-1", "Teacher One")] },
    { id: "s-2", name: "Supervisor Two", email: "s2@example.com", never_signed_in: false, teachers: [] },
  ],
  unassigned: [teacher("t-3", "Teacher Three", { never_signed_in: true })],
};

const get = vi.fn(async () => ({ data: board }));
const put = vi.fn(async (_url: string, body: { supervisor_id: string | null }) => ({
  data: { teacher_id: "t-1", supervisor: body.supervisor_id ? { id: body.supervisor_id, name: "x" } : null },
}));
vi.mock("../../lib/api", () => ({
  api: {
    get: () => get(),
    put: (url: string, body: { supervisor_id: string | null }) => put(url, body),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { SupervisionBoardPage } from "./SupervisionBoardPage";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <SupervisionBoardPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("SupervisionBoardPage", () => {
  beforeEach(() => {
    get.mockClear();
    put.mockClear();
  });

  it("shows one column per supervisor and «بلا مشرفة»", async () => {
    renderPage();
    const one = await screen.findByTestId("board-column-s-1");
    expect(within(one).getByText("Teacher One")).toBeInTheDocument();
    expect(within(one).getByText("supervision.board.rooms 2")).toBeInTheDocument();
    expect(within(screen.getByTestId("board-column-s-2")).getByText("supervision.board.emptyColumn")).toBeInTheDocument();
    const none = screen.getByTestId("board-column-unassigned");
    expect(within(none).getByText("Teacher Three")).toBeInTheDocument();
    expect(within(none).getByText("supervision.board.neverSignedIn")).toBeInTheDocument();
  });

  it("moves a teacher to another supervisor with «نقل إلى»", async () => {
    renderPage();
    const move = await screen.findByLabelText("supervision.board.moveToAria Teacher One");
    // Her own supervisor is not offered; the others and «بلا مشرفة» are.
    const options = within(move as HTMLSelectElement).getAllByRole("option").map((o) => o.textContent);
    expect(options).toEqual(["supervision.board.moveTo", "Supervisor Two", "supervision.board.unassigned"]);

    fireEvent.change(move, { target: { value: "s-2" } });
    await waitFor(() => expect(put).toHaveBeenCalledWith("admin/supervision/t-1", { supervisor_id: "s-2" }));
    expect(await screen.findByRole("status")).toHaveTextContent("supervision.board.moved Teacher One | Supervisor Two");
    // The board is read again after the move.
    await waitFor(() => expect(get.mock.calls.length).toBeGreaterThan(1));
  });

  it("leaves a teacher without a supervisor, and assigns an unassigned one", async () => {
    renderPage();
    fireEvent.change(await screen.findByLabelText("supervision.board.moveToAria Teacher One"), {
      target: { value: "none" },
    });
    await waitFor(() => expect(put).toHaveBeenCalledWith("admin/supervision/t-1", { supervisor_id: null }));
    expect(await screen.findByRole("status")).toHaveTextContent("supervision.board.unassignedDone Teacher One");

    const three = screen.getByLabelText("supervision.board.moveToAria Teacher Three");
    // No «بلا مشرفة» for a teacher who has none.
    expect(within(three as HTMLSelectElement).queryByText("supervision.board.unassigned")).toBeNull();
    fireEvent.change(three, { target: { value: "s-1" } });
    await waitFor(() => expect(put).toHaveBeenCalledWith("admin/supervision/t-3", { supervisor_id: "s-1" }));
  });

  it("says when there is no supervisor yet", async () => {
    board = { supervisors: [], unassigned: [teacher("t-3", "Teacher Three")] };
    renderPage();
    expect(await screen.findByText("supervision.board.noSupervisors")).toBeInTheDocument();
    expect(screen.queryByLabelText("supervision.board.moveToAria Teacher Three")).toBeNull();
  });
});
