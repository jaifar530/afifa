// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-069 (faults 5 and 9): what the live banner says about the start, and the
// words for the طالبة who recites, with the real texts and a real i18next.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import { MemoryRouter } from "react-router-dom";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import i18next from "i18next";
import { initReactI18next } from "react-i18next";
import ar from "./locales/ar.json";
import en from "./locales/en.json";
import type { SessionPublic } from "../types";

let live: Partial<SessionPublic> = {};
vi.mock("../contexts/LiveSessionsContext", () => ({
  useLiveSessions: () => ({ sessions: [live], hasLiveSession: true, primaryLiveSession: live, pollVersion: 1 }),
}));
vi.mock("../data/google", () => ({ useMeetDeliveryEnabled: () => false }));

import { LiveSessionBanner } from "../components/layout/LiveSessionBanner";
import { LiveNowDashboardCard } from "../components/home/LiveNowDashboardCard";

void i18next.use(initReactI18next).init({
  lng: "ar",
  fallbackLng: false,
  initImmediate: false,
  resources: { ar: { translation: ar }, en: { translation: en } },
  interpolation: { escapeValue: false },
});

const NOW = new Date("2026-12-23T14:00:30Z").getTime();
const before = (minutes: number) => new Date(NOW - minutes * 60_000).toISOString();
function show(started_at: string | null | undefined) {
  live = {
    id: "s1", room_id: "r1", room_name: "حلقات الأحد", teacher_id: "t1", title: "حلقة تدريب",
    scheduled_at: before(20), started_at, status: "in_progress", room_timezone: "Asia/Muscat",
  };
  const view = render(
    <QueryClientProvider client={new QueryClient()}>
      <MemoryRouter>
        <LiveSessionBanner />
        <LiveNowDashboardCard />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  const said = { banner: screen.getByRole("status").textContent!, card: screen.getByTestId("live-now-card").textContent! };
  view.unmount();
  return said;
}

beforeEach(() => vi.spyOn(Date, "now").mockReturnValue(NOW));
afterEach(() => vi.restoreAllMocks());

describe("the live banner counts from the real start", () => {
  it.each([
    [0, "بدأت الآن"],
    [1, "بدأت منذ دقيقة واحدة"],
    [2, "بدأت منذ دقيقتين"],
    [4, "بدأت منذ 4 دقائق"],
    [10, "بدأت منذ 10 دقائق"],
    [11, "بدأت منذ 11 دقيقة"],
    [25, "بدأت منذ 25 دقيقة"],
  ])("%i minutes after she pressed «بدء الحلقة», planned 20 minutes ago", (minutes, text) => {
    const { banner, card } = show(before(minutes));
    expect(banner).toContain(` · ${text}`);
    expect(card).toContain(` · ${text}`);
    if (minutes !== 20) expect(banner + card).not.toContain("20 دقيقة");
  });

  it("claims no number when the server does not say when it started", () => {
    const { banner, card } = show(undefined);
    expect(banner + card).not.toContain("بدأت");
    expect(banner).toContain("حلقات الأحد");
  });
});

describe("the live room speaks of a طالبة", () => {
  it("«تسمّع الآن», «تتلو الآن», «هي القارئة»", () => {
    const l = ar.liveSession;
    expect([l.turn.recitingNow, l.drawer.recitingGroup, l.zoneNow]).toEqual(["تسمّع الآن", "تسمّع الآن", "تتلو الآن"]);
    expect(i18next.t("liveSession.reciterChangedAnnounce", { name: "أمل" })).toBe("أمل هي القارئة الآن");
    expect(JSON.stringify(l)).not.toMatch(/يسمّع|يتلو|القارئ[ "]|كقارئ/);
  });

  it("the minutes since the planned time agree with their number", () => {
    const say = (count: number) => i18next.t("sessions.primaryRunningFor", { count });
    expect(say(4)).toBe("4 دقائق تقريبًا منذ الموعد المجدول");
    expect(say(12)).toBe("12 دقيقة تقريبًا منذ الموعد المجدول");
  });
});
