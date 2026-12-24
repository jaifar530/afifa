// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-069: the arrows of the calendar have a name in the interface language
// (they were "prev" / "next", also in Arabic), and say what they move.

import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import ar from "../../i18n/locales/ar.json";

vi.mock("../../lib/api", () => ({
  api: { get: vi.fn(async () => ({ data: [] })), post: vi.fn(), request: vi.fn(async () => ({ data: [] })) },
  userFacingApiError: () => "error",
}));
vi.mock("react-i18next", () => ({
  initReactI18next: { type: "3rdParty", init: () => {} },
  Trans: ({ i18nKey }: { i18nKey: string }) => i18nKey,
  useTranslation: () => ({
    t: (key: string) => {
      const v = key.split(".").reduce<unknown>((n, k) => (n as Record<string, unknown> | undefined)?.[k], ar);
      return typeof v === "string" ? v : key;
    },
    i18n: { language: "ar" },
  }),
}));

vi.stubGlobal("matchMedia", (media: string) => ({
  matches: false,
  media,
  addEventListener: () => {},
  removeEventListener: () => {},
}));

import { CalendarPage } from "./CalendarPage";

describe("the calendar's arrows (AF-069)", () => {
  it("say month or week, in Arabic", async () => {
    render(
      <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
        <MemoryRouter>
          <CalendarPage />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    fireEvent.click(await screen.findByRole("button", { name: "شهري" }));
    expect(screen.getByRole("button", { name: "الشهر السابق" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "الشهر التالي" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "أسبوعي" }));
    expect(screen.getByRole("button", { name: "الأسبوع السابق" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "الأسبوع التالي" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /prev|next/ })).toBeNull();
  });
});
