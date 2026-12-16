// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-046 phase R: the two in-app notices of the approval of an أميرة's series
// (`series_pending_approval` to her مشرفة, `series_approval_decided` to her)
// have their own words and lead to «حلقات الأميرات» and «أضيفي حلقاتكِ».

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import type { InboxEntry } from "../../data/inbox";

let items: InboxEntry[] = [];
const get = vi.fn(async (url: string) => {
  if (url === "me/notifications") return { data: { items, unread: items.length } };
  if (url === "me/notifications/unread") return { data: { unread: items.length } };
  throw new Error(`unexpected ${url}`);
});
const post = vi.fn<(url: string) => Promise<{ data: { unread: number } }>>(async () => ({ data: { unread: 0 } }));
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url), post: (url: string) => post(url) },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { NotificationsPage } from "./NotificationsPage";

function Where() {
  const loc = useLocation();
  return <p data-testid="where">{`${loc.pathname}${loc.search}`}</p>;
}

function renderList() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={["/notifications"]}>
        <Routes>
          <Route path="/notifications" element={<NotificationsPage />} />
          <Route path="*" element={<Where />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const at = new Date().toISOString();

describe("AF-046 approval notices", () => {
  beforeEach(() => {
    get.mockClear();
    post.mockClear();
  });

  it("tells her مشرفة how many series wait in a مقرر and opens «حلقات الأميرات»", async () => {
    items = [
      {
        id: "p1",
        kind: "series_pending_approval",
        payload: {
          course_id: "maryam",
          course_name: "سورة مريم",
          count: 3,
          teacher_id: "t1",
          teacher_name: "أمل",
          room_id: "r1",
          room_name: "سورة مريم · الأحد 20:00",
        },
        created_at: at,
        read_at: null,
      },
    ];
    renderList();
    const entry = await screen.findByTestId("inbox-entry-p1");
    expect(entry).toHaveTextContent("inbox.kinds.series_pending_approval سورة مريم");
    expect(entry).toHaveTextContent("inbox.kinds.series_pending_approval_detail 3 | سورة مريم · الأحد 20:00 | أمل");
    expect(entry).not.toHaveTextContent("inbox.kinds.other");
    fireEvent.click(entry);
    await waitFor(() => expect(post).toHaveBeenCalledWith("me/notifications/p1/read"));
    expect(await screen.findByTestId("where")).toHaveTextContent("/supervision/series");
  });

  it("tells the أميرة her series was approved, or returned with the reason, and opens her مقرر", async () => {
    const decided = (id: string, decision: string, note: string | null): InboxEntry => ({
      id,
      kind: "series_approval_decided",
      payload: {
        room_id: "r1",
        room_name: "سورة مريم · الأحد 20:00",
        course_id: "maryam",
        course_name: "سورة مريم",
        decision,
        note,
      },
      created_at: at,
      read_at: null,
    });
    items = [decided("d1", "approved", null), decided("d2", "returned", "غيّري الوقت")];
    renderList();
    const ok = await screen.findByTestId("inbox-entry-d1");
    expect(ok).toHaveTextContent("inbox.kinds.series_approval_approved سورة مريم · الأحد 20:00 | سورة مريم");
    expect(ok).not.toHaveTextContent("courses.approval.note");
    const back = screen.getByTestId("inbox-entry-d2");
    expect(back).toHaveTextContent("inbox.kinds.series_approval_returned سورة مريم · الأحد 20:00 | سورة مريم");
    expect(back).toHaveTextContent("courses.approval.note غيّري الوقت");
    fireEvent.click(back);
    expect(await screen.findByTestId("where")).toHaveTextContent("/my-series?course=maryam");
  });
});
