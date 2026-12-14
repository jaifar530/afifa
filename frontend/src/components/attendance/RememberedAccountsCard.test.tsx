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
      // B3's shape: `known_as` says whose account it is; the name in Meet is `display_name`.
      {
        google_user_id: ID_21,
        student_id: "s1",
        name: "Reem Salim",
        known_as: "student",
        confirmed_at: "2030-02-02T13:10:00Z",
        display_name: "Um Reem",
      },
      { google_user_id: "998877", student_id: "s2", name: "Fatma Ali", known_as: "student", confirmed_at: "2030-02-09T13:10:00Z", display_name: null },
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

  it("W3: never prints `known_as`; no name line after the clean-up; the أميرة's own account is marked as hers", async () => {
    items = [
      ...items,
      {
        google_user_id: "5550001",
        student_id: "t1",
        name: "Maryam Teacher",
        known_as: "teacher",
        confirmed_at: "2030-02-10T13:10:00Z",
        display_name: "Maryam phone",
      },
    ];
    renderCard();
    const card = await screen.findByTestId("remembered-accounts");
    expect(card.textContent?.split(/\s+/)).not.toContain("student");
    const second = screen.getByTestId("remembered-998877");
    expect(second).not.toHaveTextContent("att.meet.remembered.knownAs");
    expect(second).toHaveTextContent("att.meet.remembered.since");
    expect(within(second).queryByTestId("remembered-teacher")).toBeNull();
    const own = screen.getByTestId("remembered-5550001");
    expect(within(own).getByTestId("remembered-teacher")).toHaveTextContent("att.meet.remembered.teacherAccount");
    expect(own).toHaveTextContent("Maryam phone");
    expect(within(own).getByRole("button", { name: "att.meet.remembered.remove" })).toBeInTheDocument();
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
