// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 phase W2 (SM3: M16, M17): «حلقات الأميرات» under one مقرر a year
// prints «السلاسل: N» on each أميرة in place of «المقررات: N»; under several
// (or without the open list) «المقررات: N» as before. The setting comes from
// `GET /api/courses/open` (a مشرفة cannot read the admin settings).

import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";
import type { OverviewSeries, SeriesOverview } from "../../data/seriesOverview";

function s(id: string, over: Partial<OverviewSeries> = {}): OverviewSeries {
  return {
    id,
    name: `سلسلة ${id}`,
    course_id: "mulk",
    course_name: "سورة الملك",
    weekday: 6,
    start_minute: 20 * 60,
    duration_minutes: 60,
    approval: null,
    approval_note: null,
    enrolled_count: 4,
    max_students: 15,
    can_approve: true,
    ...over,
  };
}

const overview = (): SeriesOverview => ({
  year: { id: "y1", name: "1448" },
  courses: [{ id: "mulk", name_ar: "سورة الملك", state: "preparing" }],
  teachers: [
    { id: "t1", name: "أمل", supervisor_name: "هدى", courses_count: 1, series: [s("r1"), s("r2"), s("r3")] },
  ],
  gaps: { no_series: [], pending: 0, returned: 0 },
});

let parallel: boolean | null;
let openGate: Promise<void> = Promise.resolve();
const get = vi.fn<(url: string) => Promise<unknown>>(async (url) => {
  if (url === "supervision/series-overview") return { data: overview() };
  if (url === "courses/open") await openGate;
  if (url === "courses/open" && parallel !== null)
    return {
      data: { courses: [], parallel_courses: parallel, teacher_course_limit: 1, series_approval: false, now: "2027-01-05T00:00:00Z" },
    };
  return Promise.reject(new Error(`unexpected ${url}`));
});
vi.mock("../../lib/api", () => ({
  api: { get: (url: string) => get(url), post: vi.fn() },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { SeriesOverviewPage } from "./SeriesOverviewPage";

function renderPage() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <SeriesOverviewPage />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("«حلقات الأميرات» under one مقرر a year (AF-049 W2)", () => {
  beforeEach(() => {
    get.mockClear();
    useAuthStore.setState({
      user: { id: "s-1", name: "هدى", role: "supervisor", permissions: ["supervision_view", "series_manage"] } as User,
    });
  });

  it("one: «السلاسل: 3» on the أميرة, no «المقررات»", async () => {
    parallel = false;
    renderPage();
    const card = await screen.findByTestId("overview-teacher-t1");
    expect(await screen.findByText("courses.overview.seriesCount 3")).toBeInTheDocument();
    expect(card).not.toHaveTextContent("courses.overview.coursesCount");
    expect(get).toHaveBeenCalledWith("courses/open");
  });

  it("prints no count until the setting answers (no «المقررات: N» flash under one)", async () => {
    parallel = false;
    let release!: () => void;
    openGate = new Promise<void>((r) => (release = r));
    renderPage();
    const card = await screen.findByTestId("overview-teacher-t1");
    expect(within(card).queryByTestId("overview-teacher-count")).toBeNull();
    release();
    expect(await within(card).findByTestId("overview-teacher-count")).toHaveTextContent("courses.overview.seriesCount 3");
    openGate = Promise.resolve();
  });

  it("several: «المقررات: 1» as before", async () => {
    parallel = true;
    renderPage();
    const card = await screen.findByTestId("overview-teacher-t1");
    await new Promise((r) => setTimeout(r, 0));
    expect(card).toHaveTextContent("courses.overview.coursesCount 1");
    expect(card).not.toHaveTextContent("courses.overview.seriesCount");
  });

  it("without the open list (an error): «المقررات: 1» as before", async () => {
    parallel = null;
    renderPage();
    const card = await screen.findByTestId("overview-teacher-t1");
    expect(card).toHaveTextContent("courses.overview.coursesCount 1");
  });
});
