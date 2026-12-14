// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-035 W4: a venue PUT that lands a running حلقة on a Google-made room opens
// that room, as a start does, and answers `meet_open`. Where the website sends
// that PUT, `failed` and `unmanaged` show the start's lines (W1, W3); `ok`,
// null and an older server's answer without the field show nothing.

import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import i18n from "../../i18n";

const get = vi.fn();
const put = vi.fn();
const post = vi.fn();
vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    put: (url: string, body: unknown) => put(url, body),
    post: (url: string, body: unknown) => post(url, body),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("../../data/google", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../data/google")>()),
  useMeetDeliveryEnabled: () => true,
}));
vi.mock("../../lib/googleAuth", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../lib/googleAuth")>()),
  preloadGooglePopup: () => undefined,
}));

import { SessionDeliveryCard } from "./SessionDeliveryCard";
import { DeliveryModeCard } from "./DeliveryModeCard";
import { VenueChangedNotice } from "./SwitchToMeetDialog";
import { readStartNotice, recordVenueSwitch, saveStartNotice } from "../../lib/startNotices";
import { afterBroadcast, afterOwnSwitch } from "../../lib/movedToMeet";
import { useAuthStore } from "../../stores/authStore";
import { testUser } from "../../test/af031Users";

const SAVED = "https://meet.google.com/abc-defg-hij";
const TEACHER = "teacher-1";
const FAILED = "تعذّر فتح الغرفة تلقائيًا. اقبلي الطالبات من Meet، وعفيفة تعيد المحاولة.";
const UNMANAGED_START = "انقطع الربط مع Google.";

function sessionVenue(over: Record<string, unknown> = {}) {
  return {
    session_id: "s1",
    status: "in_progress",
    venue_override: null,
    venue: "livekit",
    meet_link: null,
    room_meet_link: SAVED,
    venue_changed_at: null,
    join_code: "k7m2-p9xd",
    meet_link_source: "google",
    meet_space: null,
    ...over,
  };
}

function roomVenue(over: Record<string, unknown> = {}) {
  return {
    room_id: "r1",
    venue: "livekit",
    delivery_mode: "online",
    meet_link: SAVED,
    meet_delivery_enabled: true,
    meet_link_source: "google",
    meet_space: null,
    meet_create_offered: false,
    ...over,
  };
}

function wrap(node: React.ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter>{node}</MemoryRouter>
    </QueryClientProvider>,
  );
}

beforeAll(async () => {
  await i18n.changeLanguage("ar");
});

beforeEach(() => {
  get.mockReset();
  put.mockReset();
  post.mockReset();
  window.sessionStorage.clear();
  useAuthStore.setState({ user: testUser("teacher", ["meet_connect", "room_edit", "sessions_manage"], TEACHER) });
  get.mockImplementation((url: string) => {
    if (url === "sessions/s1/venue") return Promise.resolve({ data: sessionVenue() });
    if (url === "rooms/r1/venue") return Promise.resolve({ data: roomVenue() });
    return Promise.reject(Object.assign(new Error("nf"), { isAxiosError: true, response: { status: 404, data: {} } }));
  });
});

afterEach(() => {
  useAuthStore.setState({ user: null });
});

describe("recordVenueSwitch (lib/startNotices)", () => {
  it("failed and unmanaged give the start's lines and are kept for the حلقة page", () => {
    expect(recordVenueSwitch("s1", { meet_open: "failed" }, 1000)).toMatchObject({
      endedPrevious: null,
      meetOpenFailed: true,
      meetOpenUnmanaged: false,
    });
    expect(readStartNotice("s1", 1000)).toMatchObject({ meetOpenFailed: true });
    expect(recordVenueSwitch("s2", { meet_open: "unmanaged" }, 1000)).toMatchObject({
      meetOpenFailed: false,
      meetOpenUnmanaged: true,
    });
    expect(readStartNotice("s2", 1000)).toMatchObject({ meetOpenUnmanaged: true });
  });

  it("keeps the start's ended حلقة beside the new lines, without showing it again here", () => {
    const endedPrevious = { id: "old", title: "حلقة الأمس", scheduled_at: "2026-12-14T10:00:00Z" };
    saveStartNotice("s1", { endedPrevious, meetOpenFailed: false, meetOpenUnmanaged: false, at: 500 });
    const shown = recordVenueSwitch("s1", { meet_open: "unmanaged" }, 1000);
    expect(shown?.endedPrevious).toBeNull();
    expect(readStartNotice("s1", 1000)).toMatchObject({ endedPrevious, meetOpenUnmanaged: true });
  });

  it("ok clears an earlier failed line (the room is open now) and shows nothing", () => {
    saveStartNotice("s1", { endedPrevious: null, meetOpenFailed: true, meetOpenUnmanaged: false, at: 500 });
    expect(recordVenueSwitch("s1", { meet_open: "ok" }, 1000)).toBeNull();
    expect(readStartNotice("s1", 1000)).toBeNull();
  });

  it("null or no field (a pasted link, back to the room, an older server) changes nothing", () => {
    saveStartNotice("s1", { endedPrevious: null, meetOpenFailed: true, meetOpenUnmanaged: false, at: 500 });
    expect(recordVenueSwitch("s1", { meet_open: null }, 1000)).toBeNull();
    expect(recordVenueSwitch("s1", {}, 1000)).toBeNull();
    expect(readStartNotice("s1", 1000)).toMatchObject({ meetOpenFailed: true });
  });
});

async function switchOnSessionCard(answer: Record<string, unknown>) {
  put.mockResolvedValue({ data: { ...sessionVenue({ venue: "google_meet" }), switched: true, ...answer } });
  wrap(<SessionDeliveryCard sessionId="s1" roomId="r1" teacherId={TEACHER} />);
  fireEvent.click(await screen.findByTestId("session-switch-to-meet"));
  fireEvent.click(await screen.findByTestId("switch-confirm"));
  await waitFor(() => expect(put).toHaveBeenCalledWith("sessions/s1/venue", { venue: "google_meet", apply_to_series: false }));
  await screen.findByText("انتقلت الحلقة إلى Google Meet");
}

describe("the live switch on the حلقة page", () => {
  it("meet_open failed: W1's line under the switch, kept for the حلقة page", async () => {
    await switchOnSessionCard({ meet_open: "failed" });
    expect(await screen.findByTestId("start-notice-open-failed")).toHaveTextContent(FAILED);
    expect(readStartNotice("s1")).toMatchObject({ meetOpenFailed: true });
  });

  it("meet_open unmanaged: W3's line and «أعيدي الربط» to the profile", async () => {
    await switchOnSessionCard({ meet_open: "unmanaged" });
    expect(await screen.findByTestId("start-notice-unmanaged")).toHaveTextContent(UNMANAGED_START);
    expect(screen.getByTestId("start-notice-reconnect")).toHaveAttribute("href", "/profile");
  });

  it.each([["ok"], [null], [undefined]])("meet_open %s: nothing", async (value) => {
    await switchOnSessionCard(value === undefined ? {} : { meet_open: value });
    expect(screen.queryByTestId("start-notices")).toBeNull();
    expect(readStartNotice("s1")).toBeNull();
  });
});

describe("the series card's PUT lands on a running حلقة", () => {
  it("meet_open unmanaged after choosing Google Meet shows the line on the card", async () => {
    put.mockResolvedValue({ data: roomVenue({ venue: "google_meet", meet_open: "unmanaged" }) });
    wrap(<DeliveryModeCard roomId="r1" teacherId={TEACHER} />);
    fireEvent.click(await screen.findByTestId("mode-google_meet"));
    await waitFor(() => expect(put).toHaveBeenCalledWith("rooms/r1/venue", { venue: "google_meet" }));
    expect(await screen.findByTestId("start-notice-unmanaged")).toHaveTextContent(UNMANAGED_START);
  });

  it("meet_open failed shows W1's line; ok shows nothing", async () => {
    // A small server: the PUT stores the mode, the GET reads it back.
    let stored = roomVenue();
    get.mockImplementation((url: string) =>
      url === "rooms/r1/venue"
        ? Promise.resolve({ data: stored })
        : Promise.reject(Object.assign(new Error("nf"), { isAxiosError: true, response: { status: 404, data: {} } })),
    );
    put.mockImplementation(async (_url: string, body: { venue: string }) => {
      stored = roomVenue({ venue: body.venue });
      return { data: { ...stored, meet_open: body.venue === "google_meet" ? "failed" : "ok" } };
    });
    wrap(<DeliveryModeCard roomId="r1" teacherId={TEACHER} />);
    fireEvent.click(await screen.findByTestId("mode-google_meet"));
    expect(await screen.findByTestId("start-notice-open-failed")).toHaveTextContent(FAILED);
    await waitFor(() => expect(get.mock.calls.filter(([u]) => u === "rooms/r1/venue").length).toBeGreaterThan(1));
    fireEvent.click(screen.getByTestId("mode-livekit"));
    await waitFor(() => expect(put).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(screen.queryByTestId("start-notices")).toBeNull());
  });
});

describe("the live room's full-screen notice after her switch", () => {
  it("carries the lines, with «أعيدي الربط» in another tab so «انتقلي الآن» stays", () => {
    render(
      <MemoryRouter>
        <VenueChangedNotice
          onGo={() => undefined}
          notice={{ endedPrevious: null, meetOpenFailed: false, meetOpenUnmanaged: true, at: 0 }}
        />
      </MemoryRouter>,
    );
    expect(screen.getByTestId("start-notice-unmanaged")).toBeInTheDocument();
    expect(screen.getByTestId("start-notice-reconnect")).toHaveAttribute("target", "_blank");
    expect(screen.getByTestId("venue-changed-go")).toBeInTheDocument();
  });

  it("for everyone else (no notice) it is as before", () => {
    render(
      <MemoryRouter>
        <VenueChangedNotice onGo={() => undefined} />
      </MemoryRouter>,
    );
    expect(screen.queryByTestId("start-notices")).toBeNull();
  });
});

describe("the live room keeps her lines whichever message comes first", () => {
  const lines = { endedPrevious: null, meetOpenFailed: true, meetOpenUnmanaged: false, at: 1 };

  it("her answer, then the broadcast", () => {
    const afterAnswer = afterOwnSwitch(null, "k7m2-p9xd", lines);
    expect(afterBroadcast(afterAnswer, "k7m2-p9xd")).toEqual({ code: "k7m2-p9xd", notice: lines });
  });

  it("the broadcast, then her answer", () => {
    const afterCast = afterBroadcast(null, "k7m2-p9xd");
    expect(afterCast).toEqual({ code: "k7m2-p9xd", notice: null });
    expect(afterOwnSwitch(afterCast, undefined, lines)).toEqual({ code: "k7m2-p9xd", notice: lines });
  });

  it("everyone else: the broadcast alone, no lines", () => {
    expect(afterBroadcast(null, "k7m2-p9xd")).toEqual({ code: "k7m2-p9xd", notice: null });
  });
});
