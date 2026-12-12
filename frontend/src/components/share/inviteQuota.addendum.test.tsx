// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 e-mail addendum: the two daily caps on invitation e-mails,
// `429 invite_quota` (40 per sender) and `429 invite_quota_site` (60 for the
// whole platform), each read with its own message in the user's language
// wherever an invitation e-mail is sent: the invite dialog, a re-send from the
// invitation list, and the staff invitation.

import { afterAll, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { ReactNode } from "react";

import i18n from "../../i18n";
import ar from "../../i18n/locales/ar.json";
import en from "../../i18n/locales/en.json";
import fr from "../../i18n/locales/fr.json";

type Call = (url: string, ...rest: unknown[]) => Promise<unknown>;
const get = vi.fn<Call>(async () => ({ data: [] }));
const post = vi.fn<Call>(async () => ({ data: {} }));
vi.mock("../../lib/api", async (importOriginal) => {
  const real = await importOriginal<typeof import("../../lib/api")>();
  return {
    ...real,
    api: {
      get: (url: string, ...rest: unknown[]) => get(url, ...rest),
      post: (url: string, ...rest: unknown[]) => post(url, ...rest),
    },
  };
});

import { userFacingApiError } from "../../lib/api";
import { InviteLinkList } from "./InviteLinkList";
import { EmailInviteStudentsModal } from "./EmailInviteStudentsModal";
import { StaffInviteModal } from "../users/StaffInviteModal";

/** What the server sends: the code, and an Arabic message. */
const SERVER_MESSAGE: Record<string, string> = {
  invite_quota: "بلغتِ الحد اليومي لرسائل الدعوة (٤٠ رسالة)، حاولي غدًا",
  invite_quota_site: "تم بلوغ الحد اليومي لرسائل الدعوة على المنصة، حاولي غدًا",
};

function refused(code: string) {
  return {
    isAxiosError: true,
    response: { status: 429, data: { code, error: code, message: SERVER_MESSAGE[code] } },
  };
}

function lookup(dict: unknown, key: string): string {
  const value = key
    .split(".")
    .reduce<unknown>(
      (node, part) => (node && typeof node === "object" ? (node as Record<string, unknown>)[part] : undefined),
      dict,
    );
  return typeof value === "string" ? value : "";
}

function wrap(ui: ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  return render(<QueryClientProvider client={qc}>{ui}</QueryClientProvider>);
}

const LINK = {
  id: "link-1",
  token: "tok",
  share_url: "https://example.org/s/tok",
  target_type: "invite",
  target_id: "room-1",
  use_count: 0,
  join_count: 0,
  revoked_at: null,
  expires_at: null,
  max_uses: 1,
  email_bound: "student@example.com",
  auto_approve: true,
  created_at: "2026-12-12T08:00:00Z",
};

describe("invitation caps: texts", () => {
  it("has both messages in Arabic, English and French, each its own", () => {
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      const mine = lookup(dict, "errors.invite_quota");
      const site = lookup(dict, "errors.invite_quota_site");
      expect(mine.length > 0, `${lang}: errors.invite_quota`).toBe(true);
      expect(site.length > 0, `${lang}: errors.invite_quota_site`).toBe(true);
      expect(site, lang).not.toBe(mine);
    }
    expect(lookup(ar, "errors.invite_quota")).toContain("٤٠");
    expect(lookup(en, "errors.invite_quota")).toContain("40");
    expect(lookup(fr, "errors.invite_quota")).toContain("40");
    expect(lookup(ar, "errors.invite_quota_site")).toContain("المنصة");
    expect(lookup(en, "errors.invite_quota_site")).toMatch(/platform/i);
    expect(lookup(fr, "errors.invite_quota_site")).toMatch(/plateforme/i);
  });

  it("maps each 429 to its own message in the user's language, not the server's Arabic", async () => {
    for (const [lang, dict] of [
      ["ar", ar],
      ["en", en],
    ] as const) {
      await i18n.changeLanguage(lang);
      expect(userFacingApiError(refused("invite_quota_site"))).toBe(lookup(dict, "errors.invite_quota_site"));
      expect(userFacingApiError(refused("invite_quota"))).toBe(lookup(dict, "errors.invite_quota"));
    }
  });
});

describe("invitation caps: screens (English)", () => {
  beforeEach(async () => {
    await i18n.changeLanguage("en");
    get.mockReset();
    post.mockReset();
    get.mockResolvedValue({ data: [LINK] });
  });

  afterAll(async () => {
    await i18n.changeLanguage("ar");
  });

  it("a refused re-send says the platform's limit is reached", async () => {
    post.mockRejectedValue(refused("invite_quota_site"));
    wrap(<InviteLinkList roomId="room-1" />);
    fireEvent.click(await screen.findByRole("button", { name: en.invite.resend }));

    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(en.errors.invite_quota_site);
    expect(post).toHaveBeenCalledWith("share-links/link-1/resend");
    expect(screen.queryByText(en.invite.resent)).toBeNull();
  });

  it("a refused re-send over her own limit says so", async () => {
    post.mockRejectedValue(refused("invite_quota"));
    wrap(<InviteLinkList roomId="room-1" />);
    fireEvent.click(await screen.findByRole("button", { name: en.invite.resend }));
    expect(await screen.findByRole("alert")).toHaveTextContent(en.errors.invite_quota);
  });

  it("the invite dialog shows the platform's limit", async () => {
    post.mockRejectedValue(refused("invite_quota_site"));
    const onClose = vi.fn();
    wrap(<EmailInviteStudentsModal open roomId="room-1" onClose={onClose} />);
    fireEvent.change(screen.getByRole("textbox"), { target: { value: "a@example.com" } });
    fireEvent.click(screen.getByRole("button", { name: en.invite.send }));

    expect(await screen.findByRole("alert")).toHaveTextContent(en.errors.invite_quota_site);
    expect(onClose).not.toHaveBeenCalled();
  });

  it("the staff invitation shows the platform's limit", async () => {
    post.mockRejectedValue(refused("invite_quota_site"));
    wrap(<StaffInviteModal open onClose={vi.fn()} onChangeRole={vi.fn()} />);
    fireEvent.change(screen.getByLabelText(en.auth.name), { target: { value: "Mariam" } });
    fireEvent.change(screen.getByLabelText(en.auth.email), { target: { value: "t@example.com" } });
    fireEvent.click(screen.getByRole("button", { name: en.users.staffInvite.submit }));

    expect(await screen.findByRole("alert")).toHaveTextContent(en.errors.invite_quota_site);
    expect(screen.queryByTestId("staff-invite-done")).toBeNull();
  });
});
