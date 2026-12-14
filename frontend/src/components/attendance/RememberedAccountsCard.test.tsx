// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-035 phase W2 (plan 5.9.7): the سلسلة's remembered accounts with «إزالة».

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { AxiosError, AxiosHeaders } from "axios";
import type { MeetIdentity } from "../../data/attendance";

let items: MeetIdentity[] = [];
let getError: unknown = null;
const get = vi.fn(async (url: string) => {
  void url;
  if (getError) throw getError;
  return { data: items };
});
const del = vi.fn(async (url: string) => {
  void url;
  return { data: null };
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url), delete: (url: string) => del(url) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { RememberedAccountsCard } from "./RememberedAccountsCard";

const ID_21 = "112233445566778899001"; // Google's IDs are long; kept as text.

function renderCard(enabled = true) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <RememberedAccountsCard roomId="room-1" enabled={enabled} />
    </QueryClientProvider>,
  );
}

describe("AF-035 remembered accounts on the سلسلة's students page", () => {
  beforeEach(() => {
    items = [
      { google_user_id: ID_21, student_id: "s1", name: "Reem Salim", known_as: "Um Reem", confirmed_at: "2030-02-02T13:10:00Z" },
      { google_user_id: "998877", student_id: "s2", name: "Fatma Ali", known_as: null, confirmed_at: "2030-02-09T13:10:00Z" },
    ];
    getError = null;
    get.mockClear();
    del.mockClear();
    vi.spyOn(window, "confirm").mockReturnValue(true);
  });

  it("lists each account with the student, the name in Meet and «إزالة»", async () => {
    renderCard();
    const card = await screen.findByTestId("remembered-accounts");
    expect(get).toHaveBeenCalledWith("rooms/room-1/meet-identities");
    expect(card).toHaveTextContent("att.meet.remembered.title");
    const first = screen.getByTestId(`remembered-${ID_21}`);
    expect(first).toHaveTextContent("Reem Salim");
    expect(first).toHaveTextContent("att.meet.remembered.knownAs");
    expect(first).toHaveTextContent("Um Reem");
    expect(within(first).getByRole("button", { name: "att.meet.remembered.remove" })).toBeInTheDocument();
    // The raw Google ID is never shown.
    expect(card.textContent).not.toContain(ID_21);
  });

  it("«إزالة» asks first, then deletes that account (the long ID sent as text)", async () => {
    renderCard();
    const first = await screen.findByTestId(`remembered-${ID_21}`);
    fireEvent.click(within(first).getByRole("button", { name: "att.meet.remembered.remove" }));
    expect(window.confirm).toHaveBeenCalledWith("att.meet.remembered.removeConfirm Reem Salim");
    await waitFor(() => expect(del).toHaveBeenCalledWith(`rooms/room-1/meet-identities/${ID_21}`));
  });

  it("nothing is deleted when she says no", async () => {
    vi.spyOn(window, "confirm").mockReturnValue(false);
    renderCard();
    const first = await screen.findByTestId(`remembered-${ID_21}`);
    fireEvent.click(within(first).getByRole("button", { name: "att.meet.remembered.remove" }));
    expect(del).not.toHaveBeenCalled();
  });

  it("is absent with no account, on a 403, and when not enabled (no call)", async () => {
    items = [];
    const a = renderCard();
    await waitFor(() => expect(get).toHaveBeenCalled());
    expect(screen.queryByTestId("remembered-accounts")).not.toBeInTheDocument();
    a.unmount();

    getError = new AxiosError("forbidden", "403", undefined, undefined, {
      status: 403,
      statusText: "Forbidden",
      headers: {},
      config: { headers: new AxiosHeaders() },
      data: { error: "forbidden", code: "forbidden" },
    });
    const b = renderCard();
    await waitFor(() => expect(get).toHaveBeenCalledTimes(2));
    expect(screen.queryByTestId("remembered-accounts")).not.toBeInTheDocument();
    b.unmount();

    get.mockClear();
    renderCard(false);
    expect(get).not.toHaveBeenCalled();
  });
});
