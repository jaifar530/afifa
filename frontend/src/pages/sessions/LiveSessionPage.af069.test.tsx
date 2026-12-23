// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-069: the live حلقة as the أميرة meets it on her phone. The page, its
// lists, the query cache and the Arabic texts are the real ones; the server,
// the room's messages and the audio come from `test/liveRoomFixture`.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryRouter, RouterProvider, useLocation } from "react-router-dom";
import i18next from "i18next";
import { initReactI18next } from "react-i18next";
import ar from "../../i18n/locales/ar.json";
import type { User } from "../../types";
import { useAuthStore } from "../../stores/authStore";
import { TooltipProvider } from "../../components/ui/tooltip";
import { answer, audio, calls, last, recitation, resetLiveRoom, roomState, server, TEACHER } from "../../test/liveRoomFixture";

vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => answer("get", url),
    post: (url: string, body: Record<string, unknown>) => answer("post", url, body),
    put: (url: string, body: Record<string, unknown>) => answer("put", url, body),
    request: (c: { method: string; url: string; data?: Record<string, unknown> }) => answer(c.method, c.url, c.data),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("../../hooks/useSessionState", async () => ({
  useSessionState: (await import("../../test/liveRoomFixture")).useSessionStateFake,
}));
vi.mock("@/hooks/useLivekitConnection", async () => ({
  useLivekitConnection: (await import("../../test/liveRoomFixture")).useLivekitConnectionFake,
}));
vi.mock("../../lib/publicConfig", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../lib/publicConfig")>()),
  usePublicConfig: () => null,
}));
vi.mock("./MeetVenueGate", () => ({ MeetVenueGate: ({ children }: { children: React.ReactNode }) => children }));
// The page of the Mushaf is one word she can tap.
vi.mock("../../components/mushaf/MushafCanvas", () => ({
  MushafCanvas: ({ onWordClick }: { onWordClick: (w: object) => void }) => (
    <button onClick={() => onWordClick({ surah: 67, ayah: 3, wordIndex: 2, rect: new DOMRect(10, 10, 20, 20) })}>كلمة من المصحف</button>
  ),
}));
vi.mock("../../components/mushaf/MushafReader", () => ({ MushafReader: ({ children }: { children: React.ReactNode }) => children }));
vi.mock("../../components/mushaf/MushafNavigatorSheet", () => ({ MushafNavigatorSheet: () => null }));
vi.mock("../../components/session/SessionGuidedTour", () => ({
  SessionGuidedTour: () => null,
  hasOptedOutOfLiveSessionTour: () => true,
  hasSeenLiveTourForSession: () => true,
  markLiveTourSeenForSession: () => {},
}));

import { LiveSessionPage } from "./LiveSessionPage";

void i18next.use(initReactI18next).init({
  lng: "ar",
  fallbackLng: false,
  initImmediate: false,
  resources: { ar: { translation: ar } },
  interpolation: { escapeValue: false },
});

function Elsewhere({ name }: { name: string }) {
  const state = useLocation().state as { sessionEndedMessage?: string } | null;
  return (
    <p data-testid={name}>
      {name} {state?.sessionEndedMessage ?? ""}
    </p>
  );
}

function open(user: Partial<User> = {}) {
  useAuthStore.setState({
    user: { id: TEACHER, name: "حنان", role: "teacher", permissions: [], timezone: "Asia/Muscat", ...user } as unknown as User,
    token: "t",
    isLoading: false,
  });
  roomState.set({ me: user.id ?? TEACHER });
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false, staleTime: 30_000 } } });
  const router = createMemoryRouter(
    [
      { path: "/", element: <Elsewhere name="home" /> },
      { path: "/sessions/:id", element: <Elsewhere name="session-page" /> },
      { path: "/sessions/:id/live", element: <LiveSessionPage /> },
    ],
    { initialEntries: ["/sessions/s1/live"] },
  );
  render(
    <QueryClientProvider client={qc}>
      <TooltipProvider>
        <RouterProvider router={router} />
      </TooltipProvider>
    </QueryClientProvider>,
  );
  return { router, qc };
}

const student = { id: "u1", name: "أمل", role: "student", permissions: ["room_join"] } as unknown as Partial<User>;
/** The phone's bar and the computer's bar are both in the page (css is off here): any of the two. */
const press = (name: string | RegExp, scope: HTMLElement = document.body) =>
  fireEvent.click(within(scope).getAllByRole("button", { name })[0]!);
const inRoom = () => screen.findAllByRole("button", { name: "المشاركون" });
async function drawer() {
  if (!screen.queryByRole("dialog", { name: "المشاركون" })) press("المشاركون");
  return screen.findByRole("dialog", { name: "المشاركون" });
}
/** The headed part of the list («يتلو الآن», «التالية», …), or null when it is not there. */
const zone = (list: HTMLElement, title: string) => within(list).queryByText(title, { selector: "h3" })?.closest("section") ?? null;

beforeEach(() => {
  resetLiveRoom();
});
afterEach(() => vi.restoreAllMocks());

describe("AF-069 fault 1: when the حلقة is over she reaches its page", () => {
  it("the أميرة ends it: its page opens by itself, already ended", async () => {
    const { qc } = open();
    await inRoom();
    press("إنهاء الحلقة");
    press("إنهاء الحلقة", await screen.findByRole("dialog"));
    expect(await screen.findByTestId("session-page")).toHaveTextContent(ar.liveSession.sessionEndedMessage);
    expect(qc.getQueryData<{ status: string }>(["sessions", "detail", "s1"])?.status).toBe("completed");
  });

  it("a طالبة hears that it ended: she is taken out too, and the audio stops reconnecting", async () => {
    const { qc } = open(student);
    await inRoom();
    const live = ["sessions", "live", "u1"];
    qc.setQueryData(live, [{ id: "s1", status: "in_progress" }]);
    act(() => last.ws!.onSessionEnded!());
    expect(last.audio!.autoConnect).toBe(false);
    expect(qc.getQueryState(live)?.isInvalidated, "the banner would still say «انضمي»").toBe(true);
    expect(await screen.findByTestId("session-page")).toBeInTheDocument();
  });

  it("the later of the two answers does not pull her back", async () => {
    const { router } = open();
    await inRoom();
    const { onSessionEnded } = last.ws!;
    act(() => onSessionEnded!());
    await screen.findByTestId("session-page");
    await act(() => router.navigate("/"));
    act(() => onSessionEnded!());
    expect(await screen.findByTestId("home")).toBeInTheDocument();
  });

  it("«الذهاب إلى الحلقة» on «ليست مباشرة حالياً» goes there", async () => {
    open(student);
    await inRoom();
    act(() => audio.set({ accessBlock: "not_live", status: "error" }));
    press("الذهاب إلى الحلقة");
    expect(await screen.findByTestId("session-page")).toBeInTheDocument();
  });

  it("«مغادرة» asks once", async () => {
    open(student);
    await inRoom();
    press("مغادرة");
    press("مغادرة", await screen.findByRole("dialog"));
    expect(await screen.findByTestId("session-page")).toBeInTheDocument();
  });

  it("while the حلقة runs, leaving the page still asks first", async () => {
    const { router } = open();
    await inRoom();
    await act(() => router.navigate("/"));
    expect(await screen.findByText(ar.liveSession.navigationLeaveHint)).toBeInTheDocument();
    expect(screen.queryByTestId("home")).toBeNull();
  });
});

describe("AF-069 fault 2: «المشاركون» follows what she does, without a reload", () => {
  it("«ابدئي» moves the طالبة out of «التالية», and grading her moves her to «تمّ»", async () => {
    server.recitations = [recitation({ id: "p1", student_id: "u1" })];
    server.broadcast = false; // even when the room's message is lost
    open();
    await inRoom();
    let list = await drawer();
    await waitFor(() => expect(zone(list, ar.liveSession.zoneNext)).toHaveTextContent("أمل"));
    press("ابدئي", list);
    await waitFor(() => expect(zone(list, ar.liveSession.zoneNow)).toHaveTextContent("أمل"));
    expect(zone(list, ar.liveSession.zoneNext)).toBeNull();

    press("إنهاء وتقييم", zone(list, ar.liveSession.zoneNow)!);
    fireEvent.click(await screen.findByRole("button", { name: ar.recitations.excellent }));
    await waitFor(() => expect(server.recitations[0]!.plan_status).toBe("completed"));
    list = await drawer();
    await waitFor(() => expect(zone(list, ar.liveSession.zoneDone)).toHaveTextContent("أمل"));
    expect(zone(list, ar.liveSession.zoneNow)).toBeNull();
  });

  it("after «إعطاء الميكروفون» too (her row was made in this حلقة)", async () => {
    open();
    await inRoom();
    let list = await drawer();
    press("إعطاء الميكروفون", zone(list, ar.liveSession.zoneOnlineNotInPlan)!);
    press("إعطاء الميكروفون", await screen.findByRole("dialog", { name: ar.liveSession.adHocTitle }));
    await waitFor(() => expect(zone(list, ar.liveSession.zoneNow)).not.toBeNull());
    press("إنهاء وتقييم", zone(list, ar.liveSession.zoneNow)!);
    fireEvent.click(await screen.findByRole("button", { name: ar.recitations.good }));
    await waitFor(() => expect(server.recitations[0]!.plan_status).toBe("completed"));
    list = await drawer();
    await waitFor(() => expect(zone(list, ar.liveSession.zoneDone)).not.toBeNull());
    expect(zone(list, ar.liveSession.zoneNow)).toBeNull();
  });
});
