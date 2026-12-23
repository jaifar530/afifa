// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-047: «التسليم» in the issued-certificates list. Each certificate in force
// says whether the student has it; a holder of `certificates_release` selects
// held rows, hands over one, a selection, a whole series or a whole مقرر; the
// dialog's e-mail box is locked when more than 40 e-mails would wait. An
// أميرة (no `certificates_release`) sees the badges and nothing to hand over.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { useAuthStore } from "../../stores/authStore";
import { roomKeys } from "../../lib/queryKeys";
import type { User } from "../../types";

function cert(id: string, extra: Record<string, unknown>) {
  return {
    id,
    serial: `AF-${id.toUpperCase()}-2PD4T`,
    template_id: "tpl-1",
    template_name: "Classic",
    kind: "completion",
    student_id: `s-${id}`,
    printed_name: `Student ${id}`,
    current_full_name: `Student ${id}`,
    name_changed: false,
    room_id: "r-1",
    room_name: "Series one",
    achievement: null,
    grade: null,
    issued_on: "2026-12-16",
    hijri: { y: 1448, m: 6, d: 26 },
    status: "issued",
    issued_by: "t-1",
    issued_by_name: "Teacher",
    revoked_at: null,
    replaced_by_serial: null,
    created_at: "",
    seen_at: null,
    released_at: null,
    released_by: null,
    released_by_name: null,
    ...extra,
  };
}

const ITEMS = [
  cert("held1", {}),
  cert("held2", {}),
  cert("given", { released_at: "2026-12-01T08:00:00Z", released_by: "a-1", released_by_name: "Admin" }),
  cert("gone", { status: "revoked", revoked_at: "2026-12-16T09:00:00Z" }),
];

let waiting = 0;
const get = vi.fn<(url: string, opts?: { params?: Record<string, unknown> }) => Promise<{ data: unknown }>>(
  async (url, opts) => {
    if (url === "certificates") {
      // The held count of a series or a مقرر (one row per page).
      if (opts?.params?.per_page === 1) {
        return { data: { items: [], total: 3, page: 1, per_page: 1, certificate_emails_waiting: waiting, certificate_email_limit: 40 } };
      }
      return {
        data: { items: ITEMS, total: ITEMS.length, page: 1, per_page: 20, certificate_emails_waiting: waiting, certificate_email_limit: 40 },
      };
    }
    if (url === "rooms") {
      return { data: { items: [{ id: "r-1", name: "Series one" }], total: 1 } };
    }
    if (url === "admin/courses") return { data: [{ id: "c-1", name_ar: "مقرر الربيع", name_en: "Spring" }] };
    if (url.endsWith(".png")) return { data: new Blob(["x"]) };
    return { data: [] };
  },
);
const post = vi.fn<(url: string, body?: unknown, opts?: unknown) => Promise<{ data: unknown }>>(async (url) => {
  if (url === "certificates/release") return { data: { released: 2, skipped: 0, emails_queued: 2 } };
  return { data: null };
});
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string, opts?: { params?: Record<string, unknown> }) => get(url, opts),
    post: (url: string, body?: unknown, opts?: unknown) => post(url, body, opts),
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

import { IssuedCertificatesList } from "./IssuedCertificatesList";

function renderAs(
  user: Partial<User>,
  mode: "all" | "mine" = "all",
  qc = new QueryClient({ defaultOptions: { queries: { retry: false } } }),
) {
  useAuthStore.setState({ user: { id: "u-1", name: "X", email: "x@example.com", ...user } as User });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <IssuedCertificatesList mode={mode} userId="u-1" />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const ADMIN = {
  role: "admin",
  permissions: ["certificate_templates", "certificates_issue", "certificates_release", "certificates_all", "courses_manage"],
} as Partial<User>;

describe("IssuedCertificatesList: hand-over (AF-047)", () => {
  beforeEach(() => {
    waiting = 0;
    get.mockClear();
    post.mockClear();
    URL.createObjectURL = vi.fn(() => "blob:x");
    URL.revokeObjectURL = vi.fn();
  });

  it("marks each certificate in force held or handed over; only held rows can be selected", async () => {
    renderAs(ADMIN);
    const held = await screen.findByTestId("issued-row-held1");
    expect(within(held).getByText("certificates.release.held")).toBeInTheDocument();
    expect(within(held).getByTestId("release-select-held1")).toBeInTheDocument();
    expect(within(held).getByTestId("release-one-held1")).toBeInTheDocument();
    const given = screen.getByTestId("issued-row-given");
    expect(within(given).getByText("certificates.release.handedOver")).toBeInTheDocument();
    expect(within(given).queryByRole("checkbox")).toBeNull();
    expect(within(given).queryByTestId("release-one-given")).toBeNull();
    const gone = screen.getByTestId("issued-row-gone");
    expect(within(gone).queryByText("certificates.release.held")).toBeNull();
    expect(within(gone).queryByRole("checkbox")).toBeNull();
  });

  it("filters on «التسليم»", async () => {
    renderAs(ADMIN);
    await screen.findByTestId("issued-row-held1");
    fireEvent.change(screen.getByTestId("filter-released"), { target: { value: "false" } });
    await waitFor(() =>
      expect(get).toHaveBeenCalledWith(
        "certificates",
        expect.objectContaining({ params: expect.objectContaining({ released: "false", page: 1 }) }),
      ),
    );
  });

  it("hands over a selection with the e-mail ticked", async () => {
    renderAs(ADMIN);
    await screen.findByTestId("issued-row-held1");
    fireEvent.click(screen.getByTestId("release-select-page"));
    const bar = screen.getByTestId("release-bar");
    fireEvent.click(within(bar).getByTestId("release-selected"));
    const dialog = await screen.findByTestId("release-dialog");
    expect(within(dialog).getByTestId("release-count").textContent).toContain("certificates.release.body 2");
    const email = within(dialog).getByTestId("release-email") as HTMLInputElement;
    expect(email.checked).toBe(true);
    expect(email.disabled).toBe(false);
    // AF-069: the box starts ticked, so the window says how many e-mails go out.
    expect(within(dialog).getByTestId("release-email-count")).toHaveTextContent("certificates.issue.emailCount 2");
    fireEvent.click(email);
    expect(within(dialog).getByTestId("release-email-count")).toHaveTextContent("certificates.issue.emailCount 0");
    fireEvent.click(email);
    fireEvent.click(within(dialog).getByTestId("release-confirm"));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith(
        "certificates/release",
        { ids: ["held1", "held2"], send_email: true },
        expect.anything(),
      ),
    );
    expect(await screen.findByRole("status")).toHaveTextContent("certificates.release.done 2");
  });

  it("locks the e-mail box when more than 40 e-mails would wait", async () => {
    waiting = 39;
    renderAs(ADMIN);
    await screen.findByTestId("issued-row-held1");
    fireEvent.click(screen.getByTestId("release-select-held1"));
    fireEvent.click(screen.getByTestId("release-select-held2"));
    fireEvent.click(screen.getByTestId("release-selected"));
    const dialog = await screen.findByTestId("release-dialog");
    const email = within(dialog).getByTestId("release-email") as HTMLInputElement;
    expect(email.checked).toBe(false);
    expect(email.disabled).toBe(true);
    expect(within(dialog).getByTestId("release-email-limit")).toHaveTextContent("certificates.release.emailLimit");
    fireEvent.click(within(dialog).getByTestId("release-confirm"));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith(
        "certificates/release",
        { ids: ["held1", "held2"], send_email: false },
        expect.anything(),
      ),
    );
  });

  // AF-069: on a phone the row is a block: no sideways table, and each line has its column's name.
  it("names each cell by its column, for the narrow list without a header", async () => {
    renderAs(ADMIN);
    const row = await screen.findByTestId("issued-row-held1");
    const table = row.closest("table")!;
    expect(table.parentElement!.parentElement).toHaveClass("@container"); // the width the block layout goes by
    expect(table).toHaveClass("@max-4xl:block", "@max-4xl:min-w-0");
    const heads = within(table).getAllByRole("columnheader").map((h) => h.textContent);
    const labels = [...row.querySelectorAll("td[data-label]")].map((c) => c.getAttribute("data-label"));
    expect(labels).toEqual(["kind", "room", "date", "serial", "status", "issuer"].map((k) => `certificates.issued.${k}`));
    expect(heads).toEqual(expect.arrayContaining(labels));
  });

  it("hands over one row from its own button", async () => {
    renderAs(ADMIN);
    fireEvent.click(await screen.findByTestId("release-one-held2"));
    const dialog = await screen.findByTestId("release-dialog");
    fireEvent.click(within(dialog).getByTestId("release-confirm"));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("certificates/release", { ids: ["held2"], send_email: true }, expect.anything()),
    );
  });

  it("hands over a whole series once one is chosen", async () => {
    renderAs({ role: "supervisor", permissions: ["certificates_issue", "certificates_release"] }, "mine");
    await screen.findByTestId("issued-row-held1");
    fireEvent.change(await screen.findByTestId("filter-room"), { target: { value: "r-1" } });
    const button = await screen.findByTestId("release-room");
    expect(button).toHaveTextContent("certificates.release.wholeRoom 3");
    fireEvent.click(button);
    const dialog = await screen.findByTestId("release-dialog");
    expect(within(dialog).getByTestId("release-count").textContent).toContain("certificates.release.bodyRoom 3 | Series one");
    fireEvent.click(within(dialog).getByTestId("release-confirm"));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("certificates/release", { room_id: "r-1", send_email: true }, expect.anything()),
    );
    // A مشرفة has no مقرر filter.
    expect(screen.queryByTestId("filter-course")).toBeNull();
  });

  it("hands over a whole مقرر (the platform team)", async () => {
    renderAs(ADMIN);
    await screen.findByTestId("issued-row-held1");
    fireEvent.change(await screen.findByTestId("filter-course"), { target: { value: "c-1" } });
    fireEvent.click(await screen.findByTestId("release-course"));
    const dialog = await screen.findByTestId("release-dialog");
    expect(within(dialog).getByTestId("release-count").textContent).toContain("certificates.release.bodyCourse 3 | مقرر الربيع");
    fireEvent.click(within(dialog).getByTestId("release-confirm"));
    await waitFor(() =>
      expect(post).toHaveBeenCalledWith("certificates/release", { course_id: "c-1", send_email: true }, expect.anything()),
    );
  });

  it("does not read the Rooms page's cached {stats, rooms} as its series list", async () => {
    // The Rooms page with «الكل» caches `{stats, rooms}` under this key; the list used to read it as
    // an array and crash («find is not a function»).
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    qc.setQueryData(roomKeys.list({ search: "", active: "all", myStatus: undefined, role: "admin" }), {
      stats: { total: 1 },
      rooms: [{ id: "r-9", name: "Other" }],
    });
    renderAs(ADMIN, "all", qc);
    expect(await screen.findByTestId("issued-row-held1")).toBeInTheDocument();
    const options = within(await screen.findByTestId("filter-room")).getAllByRole("option");
    expect(options.map((o) => o.textContent)).toEqual(["certificates.issued.filterAll", "Series one"]);
  });

  it("an أميرة sees whether the student has it, and nothing to hand over", async () => {
    renderAs({ role: "teacher", permissions: ["certificates_issue"] }, "mine");
    const held = await screen.findByTestId("issued-row-held1");
    expect(within(held).getByText("certificates.release.held")).toBeInTheDocument();
    expect(screen.queryByRole("checkbox")).toBeNull();
    expect(screen.queryByTestId("release-one-held1")).toBeNull();
    expect(screen.queryByTestId("release-bar")).toBeNull();
    fireEvent.change(await screen.findByTestId("filter-room"), { target: { value: "r-1" } });
    await waitFor(() =>
      expect(get).toHaveBeenCalledWith(
        "certificates",
        expect.objectContaining({ params: expect.objectContaining({ room_id: "r-1" }) }),
      ),
    );
    expect(screen.queryByTestId("release-room")).toBeNull();
    // The held count is a release holder's question only.
    expect(get).not.toHaveBeenCalledWith(
      "certificates",
      expect.objectContaining({ params: expect.objectContaining({ per_page: 1 }) }),
    );
  });
});
