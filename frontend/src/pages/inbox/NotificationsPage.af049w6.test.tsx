// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-049 W6 (WZ4): the in-site notice `course_next_year` (B3) reads «حان وقت
// إعداد مقرر العام القادم» with «ينتهي مقرر سورة الملك (…) في …» and opens the
// set-up wizard from that مقرر (`/admin/courses/setup?from=<id>`).

import { beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { entryLink, type InboxEntry } from "../../data/inbox";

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

const ID = "f55f4b7e-c36d-4772-81f4-a65f1c4369d1";
/** B3's exact payload (its report, «WZ4 notice»). */
const notice = (payload: Record<string, unknown>, id = "n1"): InboxEntry => ({
  id,
  kind: "course_next_year",
  payload,
  created_at: "2027-06-04T20:00:00Z",
  read_at: null,
});
const b3 = {
  course_id: ID,
  course_name: "سورة الملك",
  surah: 67,
  academic_year: "1448",
  teaching_ends_on: "2027-07-05",
  link: `/admin/courses/setup?from=${ID}`,
};

describe("AF-049 WZ4: «حان وقت إعداد مقرر العام القادم»", () => {
  beforeEach(() => {
    get.mockClear();
    post.mockClear();
  });

  it("reads the notice with its مقرر, year and last day, and opens the wizard from that مقرر", async () => {
    items = [notice(b3)];
    renderList();
    const entry = await screen.findByTestId("inbox-entry-n1");
    expect(entry).toHaveTextContent("inbox.kinds.course_next_year");
    // {{course}} is the title «مقرر سورة الملك» (courses.courseTitle), not the stored name.
    expect(entry).toHaveTextContent("inbox.kinds.course_next_year_detail courses.courseTitle سورة الملك | 1448 |");
    expect(entry).not.toHaveTextContent("inbox.kinds.other");
    fireEvent.click(entry);
    await waitFor(() => expect(post).toHaveBeenCalledWith("me/notifications/n1/read"));
    expect(await screen.findByTestId("where")).toHaveTextContent(`/admin/courses/setup?from=${ID}`);
  });

  it("a مقرر made by name (surah null) keeps its stored name; a payload without the date has no detail line", async () => {
    items = [
      notice({ ...b3, course_name: "مقرر الربيع", surah: null }, "n2"),
      notice({ course_id: ID, course_name: "سورة الملك", surah: 67 }, "n3"),
    ];
    renderList();
    const named = await screen.findByTestId("inbox-entry-n2");
    expect(named).toHaveTextContent("inbox.kinds.course_next_year_detail مقرر الربيع | 1448 |");
    const bare = screen.getByTestId("inbox-entry-n3");
    expect(bare).toHaveTextContent("inbox.kinds.course_next_year");
    expect(bare).not.toHaveTextContent("course_next_year_detail");
  });

  it("links: the server's wizard link, else the wizard from course_id, else the wizard; never elsewhere", () => {
    expect(entryLink(notice(b3))).toBe(`/admin/courses/setup?from=${ID}`);
    expect(entryLink(notice({ course_id: "c-9" }))).toBe("/admin/courses/setup?from=c-9");
    expect(entryLink(notice({ course_id: "c-9", link: "https://example.com/x" }))).toBe("/admin/courses/setup?from=c-9");
    expect(entryLink(notice({}))).toBe("/admin/courses/setup");
  });
});
