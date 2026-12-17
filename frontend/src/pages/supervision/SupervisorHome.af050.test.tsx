// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-050 (plan 4.4): the مشرفة's home with «ابدئي من هنا». Before أميرات are
// assigned: the card, no zero totals, no «أميراتي» empty state. Without facts:
// as on main.

import { describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import type { GuidanceFacts } from "../../data/guidance";
import { emptyFacts, roleUser } from "../../test/guidanceFixture";

const supervisor = roleUser("supervisor");
let facts: GuidanceFacts | undefined;

vi.mock("../../lib/api", () => ({
  api: {
    get: async (url: string) => {
      if (url.startsWith("supervision/teachers"))
        return { data: { totals: { teachers: 0, rooms: 0, students: 0, sessions_week: 0 }, teachers: [] } };
      return { data: { items: [], total: 0 } };
    },
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("../../data/guidance", () => ({ useGuidance: () => ({ data: facts }) }));
vi.mock("../../contexts/LiveSessionsContext", () => ({ useLiveSessions: () => ({ sessions: [], hasLiveSession: false }) }));
vi.mock("../../stores/authStore", () => ({
  useAuthStore: (select: (s: { user: unknown }) => unknown) => select({ user: supervisor }),
}));
vi.mock("../../components/help/VideoGuideButton", () => ({ VideoGuideButton: () => null }));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key} ${Object.values(opts).join(" | ")}` : key),
    i18n: { language: "ar" },
  }),
}));

import { SupervisorHome } from "./SupervisorHome";

function renderHome() {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>
        <SupervisorHome user={supervisor} homeGreeting="Welcome" />
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

describe("SupervisorHome with «ابدئي من هنا»", () => {
  it("no أميرات yet: the card says who assigns them; no zero totals, no empty «أميراتي»", async () => {
    facts = emptyFacts("supervisor");
    renderHome();
    expect(await screen.findByTestId("start-here")).toBeInTheDocument();
    expect(screen.getByText("guidance.steps.supervisor.teachers.none")).toBeInTheDocument();
    await screen.findByText("guidance.card.waiting");
    expect(screen.queryByText("supervision.home.totalsTitle")).toBeNull();
    expect(screen.queryByText("supervision.home.noTeachers")).toBeNull();
  });

  it("no facts: today's totals and the «أميراتي» empty state", async () => {
    facts = undefined;
    renderHome();
    expect(await screen.findByText("supervision.home.totalsTitle")).toBeInTheDocument();
    expect(screen.getByText("supervision.home.noTeachers")).toBeInTheDocument();
    expect(screen.queryByTestId("start-here")).toBeNull();
  });
});
