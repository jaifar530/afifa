// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W6 (ST5): `/mushaf` with no page opens on the first page of the
// student's مقرر's سورة (her `course_focus`), else page 1 as before. Staff
// open page 1 with no request. An address with a page is never changed.

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import appSource from "../../App.tsx?raw";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";
import { roleUser } from "../../test/guidanceFixture";
import { focusNoSurah, focusPartly } from "../../test/courseFocusFixture";
import { getPageForSurahStart } from "../../lib/quranService";
import { mushafStartHref } from "../../lib/courseFocus";

let progress: unknown = undefined;
let fails = false;
const get = vi.fn(async (url: string) => {
  if (url.endsWith("/progress")) {
    if (fails) return Promise.reject({ isAxiosError: true, response: { status: 500, data: { error: "x" } } });
    return { data: progress };
  }
  return Promise.reject(new Error(`unexpected ${url}`));
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url) },
  userFacingApiError: () => "generic error",
}));

import { MushafStart } from "./MushafStart";

function Where() {
  const loc = useLocation();
  return <p data-testid="where">{loc.pathname}</p>;
}

function open(path: string, user: User) {
  useAuthStore.setState({ user, isLoading: false });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[path]}>
        <Routes>
          <Route path="/mushaf" element={<MushafStart />} />
          <Route path="/mushaf/:page" element={<Where />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

const progressAnswer = (focus: unknown) => ({ total_recitations: 0, course_focus: focus });

describe("/mushaf with no page (AF-049 ST5)", () => {
  beforeEach(() => {
    get.mockClear();
    progress = undefined;
    fails = false;
  });

  it("a student of سورة الملك opens on its first page", async () => {
    progress = progressAnswer(focusPartly());
    open("/mushaf", roleUser("student"));
    expect(await screen.findByTestId("where")).toHaveTextContent(`/mushaf/${getPageForSurahStart(67, "hafs")}`);
    expect(getPageForSurahStart(67, "hafs")).toBeGreaterThan(1);
  });

  it("a student with no مقرر (no approved seat): page 1", async () => {
    progress = progressAnswer(null);
    open("/mushaf", roleUser("student"));
    expect(await screen.findByTestId("where")).toHaveTextContent("/mushaf/1");
  });

  it("a مقرر with no سورة: page 1", async () => {
    progress = progressAnswer(focusNoSurah());
    open("/mushaf", roleUser("student"));
    expect(await screen.findByTestId("where")).toHaveTextContent("/mushaf/1");
  });

  it("the progress request fails: page 1", async () => {
    fails = true;
    open("/mushaf", roleUser("student"));
    expect(await screen.findByTestId("where")).toHaveTextContent("/mushaf/1");
  });

  it("staff open page 1 at once, with no request", async () => {
    open("/mushaf", roleUser("teacher"));
    expect(await screen.findByTestId("where")).toHaveTextContent("/mushaf/1");
    expect(get).not.toHaveBeenCalled();
  });

  it("an address with a page is never changed (no request either)", async () => {
    progress = progressAnswer(focusPartly());
    open("/mushaf/5", roleUser("student"));
    expect(await screen.findByTestId("where")).toHaveTextContent("/mushaf/5");
    expect(get).not.toHaveBeenCalled();
  });

  it("the router sends /mushaf here and /mushaf/:page to the reader", () => {
    expect(appSource).toContain('{ path: "mushaf", element: <MushafStart /> }');
    expect(appSource).toContain('{ path: "mushaf/:page", element: <MushafPage /> }');
  });

  it("mushafStartHref", () => {
    expect(mushafStartHref(focusPartly())).toBe(`/mushaf/${getPageForSurahStart(67, "hafs")}`);
    expect(mushafStartHref(focusNoSurah())).toBe("/mushaf/1");
    expect(mushafStartHref(null)).toBe("/mushaf/1");
  });
});
