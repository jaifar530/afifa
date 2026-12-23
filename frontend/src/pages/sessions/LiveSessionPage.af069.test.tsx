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
  const state = useLocation().state as { sessionEndedMessage?: string; liveSessionError?: string } | null;
  return (
    <p data-testid={name}>
      {name} {state?.sessionEndedMessage ?? state?.liveSessionError ?? ""}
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
/** The headed part of the list («تتلو الآن», «التالية», …), or null when it is not there. */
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

describe("AF-069 fault 3: whoever has the turn can be graded", () => {
  it("after «إعطاء الدور» alone: «إنهاء وتقييم» records what she recited and grades it, once", async () => {
    open();
    await inRoom();
    press("إنهاء وتقييم", reciting(await giveTurn()));
    server.failOnce = "/complete"; // the grade is lost on the way: she presses again
    await grade(ar.recitations.good);
    await screen.findByText("generic error");
    await grade(ar.recitations.good);
    await waitFor(() => expect(server.recitations.map((r) => [r.student_id, r.plan_status, r.grade])).toEqual([["u1", "completed", "good"]]));
    await waitFor(() => expect(screen.queryByText(ar.liveSession.gradeRecitation)).toBeNull());
    const list = await drawer();
    await waitFor(() => expect(zone(list, ar.liveSession.zoneDone)).toHaveTextContent("أمل"));
    expect(zone(list, ar.liveSession.zoneNext)).toBeNull();
  });

  it("with a recitation prepared for her: that one is graded, and the turn itself changed nothing else", async () => {
    server.recitations = [recitation({ id: "p1", student_id: "u1" })];
    open();
    await inRoom();
    const list = await giveTurn();
    expect(calls).toMatchObject({ reciter: ["u1"], posts: [] });
    press("إنهاء وتقييم", reciting(list));
    await grade(ar.recitations.excellent);
    await waitFor(() => expect(server.recitations.map((r) => [r.id, r.plan_status, r.grade])).toEqual([["p1", "completed", "excellent"]]));
  });

  it("marking a word of hers: she is under «تتلو الآن», not under «التالية» with «ابدئي»", async () => {
    open();
    await inRoom();
    const list = await giveTurn();
    press("إغلاق", list);
    press("كلمة من المصحف");
    press("أحسنت");
    await waitFor(() => expect(server.recitations[0]?.plan_status).toBe("in_progress"));
    const again = await drawer();
    await waitFor(() => expect(zone(again, ar.liveSession.zoneNow)).toHaveTextContent("أمل"));
    expect(zone(again, ar.liveSession.zoneNext)).toBeNull();
    expect(within(again).getAllByRole("button", { name: "إنهاء وتقييم" })).toHaveLength(1);
  });

  it("no reference audio on the site: nothing in the list says that a recitation failed", async () => {
    server.recitations = [recitation({ id: "p1", student_id: "u1" })];
    open();
    await inRoom();
    const list = await drawer();
    await waitFor(() => expect(zone(list, ar.liveSession.zoneNext)).toHaveTextContent("أمل"));
    await waitFor(() => expect(within(list).queryByRole("button", { name: /تلاوة|استم/ })).toBeNull());
    expect(within(list).queryByTitle(ar.recitations.audio.failed)).toBeNull();
  });
});

describe("AF-069 fault 4: «إنهاء التسميع» on a phone", () => {
  it("stands beside the name of the طالبة who has the turn, and grades her", async () => {
    open();
    await inRoom();
    act(() => roomState.set({ activeReciterId: "u2" }));
    // The computer's chip is inside «hidden md:block».
    const onPhone = (await screen.findAllByRole("button", { name: "إنهاء التسميع" })).filter((b) => !b.closest(".hidden"));
    expect(onPhone).toHaveLength(1);
    fireEvent.click(onPhone[0]!);
    expect(await screen.findByText(ar.liveSession.gradeRecitation)).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: ar.recitations.weak }));
    await waitFor(() => expect(server.recitations.map((r) => [r.student_id, r.grade])).toEqual([["u2", "weak"]]));
  });
});

describe("AF-069 fault 7: «إعطاء الدور» is always visible", () => {
  it("is not hidden until the mouse is over the row", async () => {
    open();
    await inRoom();
    for (const b of within(await drawer()).getAllByRole("button", { name: "إعطاء الدور" })) expect(b.className).not.toMatch(/opacity-0/);
  });
});

describe("AF-069 fault 5: the clock in the room", () => {
  it("counts from the real start, not from the planned time 20 minutes earlier", async () => {
    server.session.started_at = new Date(Date.now() - 3 * 60_000).toISOString();
    server.session.scheduled_at = new Date(Date.now() - 23 * 60_000).toISOString();
    open();
    await inRoom();
    expect((await screen.findAllByText(/^03:0\d$/)).length).toBeGreaterThan(0);
    expect(screen.queryByText(/^23:0\d$/)).toBeNull();
  });
});

const reciting = (list: HTMLElement) => zone(list, ar.liveSession.drawer.recitingGroup)!;
async function giveTurn(name = "أمل") {
  const list = await drawer();
  const row = within(zone(list, ar.liveSession.drawer.othersGroup)!).getByText(name).closest("div.flex-wrap") as HTMLElement;
  press("إعطاء الدور", row);
  await waitFor(() => expect(reciting(list)).toHaveTextContent(name));
  return list;
}
const closeList = () => press("إغلاق", screen.getByRole("dialog", { name: "المشاركون" }));
const grade = async (name: string) => fireEvent.click(await screen.findByRole("button", { name }));

describe("AF-069 review 1: marks and grade go to one recitation, the right one", () => {
  const mark = async () => {
    closeList();
    press("كلمة من المصحف");
    press("أحسنت");
    await waitFor(() => expect(calls.marks.length).toBeGreaterThan(0));
  };
  const rows = () => Object.fromEntries(server.recitations.map((r) => [r.id, [r.plan_status, r.grade]]));
  // Prepared in this order; the مراجعة was typed first, so it is not the newest.
  const twoPrepared = () => [
    recitation({ id: "muraja", student_id: "u1", surah: 78, ayah_start: 1, ayah_end: 9, turn_type: "muraja", order_index: 1, created_at: "2026-12-23T13:59:00Z" }),
    recitation({ id: "dars", student_id: "u1", surah: 67, ayah_start: 1, ayah_end: 5, order_index: 0, created_at: "2026-12-23T13:58:00Z" }),
  ];

  it("with two prepared: the first of the list is graded, and the second on her next turn", async () => {
    server.recitations = twoPrepared();
    open();
    await inRoom();
    press("إنهاء وتقييم", reciting(await giveTurn()));
    await grade(ar.recitations.good);
    await waitFor(() => expect(rows()).toEqual({ dars: ["completed", "good"], muraja: ["planned", null] }));
    press("إنهاء وتقييم", reciting(await giveTurn()));
    await grade(ar.recitations.weak);
    await waitFor(() => expect(rows()).toEqual({ dars: ["completed", "good"], muraja: ["completed", "weak"] }));
  });

  it("a mark goes to the same one as the grade", async () => {
    server.recitations = twoPrepared();
    open();
    await inRoom();
    await giveTurn();
    await mark();
    expect(calls.marks).toEqual(["dars"]);
  });

  it("a recitation that already has its grade is never graded again", async () => {
    // Graded on the page of the طالبة: stored as planned, with a grade.
    server.recitations = [recitation({ id: "graded", student_id: "u1", grade: "excellent", plan_status: "planned" })];
    open();
    await inRoom();
    press("إنهاء وتقييم", reciting(await giveTurn()));
    await grade(ar.recitations.weak);
    await waitFor(() => expect(server.recitations).toHaveLength(2));
    await waitFor(() => expect(rows()).toEqual({ graded: ["planned", "excellent"], new2: ["completed", "weak"] }));
  });

  it("a second turn: her marks and her grade share a new recitation, not the finished one", async () => {
    server.recitations = [recitation({ id: "first", student_id: "u1", grade: "good", plan_status: "completed" })];
    open();
    await inRoom();
    await giveTurn();
    await mark();
    expect(calls.marks).toEqual(["new2"]);
    press("إنهاء التسميع");
    await grade(ar.recitations.excellent);
    await waitFor(() => expect(rows()).toEqual({ first: ["completed", "good"], new2: ["completed", "excellent"] }));
  });
});

describe("AF-069 review 2: the آيات proposed for a turn with nothing marked", () => {
  const range = (r = server.recitations.at(-1)!) => [r.student_id, r.surah, r.ayah_start, r.ayah_end];
  const PAGE = 564; // starts at سورة الملك 27

  it("come from the page on screen, not from the طالبة before her", async () => {
    roomState.set({ currentPage: PAGE });
    open();
    await inRoom();
    await giveTurn("أمل");
    closeList();
    press("كلمة من المصحف"); // she tapped الملك 3 while أمل was reciting, and marked nothing
    press("إنهاء التسميع");
    await grade(ar.recitations.good);
    await waitFor(() => expect(server.recitations[0]?.grade).toBe("good"));
    expect(range()).toEqual(["u1", 67, 3, 3]);

    // The tap brought the page of الملك 3 on screen; it starts at الملك 1.
    press("إنهاء وتقييم", reciting(await giveTurn("هاجر")));
    await grade(ar.recitations.weak);
    await waitFor(() => expect(server.recitations[1]?.grade).toBe("weak"));
    expect(range()).toEqual(["u2", 67, 1, 1]);
  });

  it("a page where the سورة of the مقرر begins lower down: that سورة, from its first آية", async () => {
    server.session.course_surah = 114;
    roomState.set({ currentPage: 604 }); // starts at سورة الإخلاص
    open();
    await inRoom();
    press("إنهاء وتقييم", reciting(await giveTurn()));
    await grade(ar.recitations.good);
    await waitFor(() => expect(server.recitations[0]?.grade).toBe("good"));
    expect(range()).toEqual(["u1", 114, 1, 1]);
  });

  it("another طالبة gets the turn while the panel of the first is open: the panel keeps what it proposed", async () => {
    roomState.set({ currentPage: PAGE });
    open();
    await inRoom();
    press("إنهاء وتقييم", reciting(await giveTurn("أمل")));
    await screen.findByText(ar.liveSession.gradeRecitation);
    act(() => roomState.set({ activeReciterId: "u2", currentPage: 1 }));
    press("كلمة من المصحف");
    await grade(ar.recitations.good);
    await waitFor(() => expect(server.recitations[0]?.grade).toBe("good"));
    expect(range(server.recitations[0]!)).toEqual(["u1", 67, 27, 27]);
  });

  it("the آيات she typed are not replaced by the next word she taps", async () => {
    roomState.set({ currentPage: PAGE });
    open();
    await inRoom();
    press("إنهاء وتقييم", reciting(await giveTurn()));
    fireEvent.change(await screen.findByLabelText(ar.recitations.ayahEnd), { target: { value: "30" } });
    press("كلمة من المصحف");
    await grade(ar.recitations.good);
    await waitFor(() => expect(server.recitations[0]?.grade).toBe("good"));
    expect(range()).toEqual(["u1", 67, 27, 30]);
  });
});

describe("AF-069 review 3: a grade that fails halfway ends in one recitation", () => {
  const openPanel = async () => {
    roomState.set({ currentPage: 564 });
    open();
    await inRoom();
    press("إنهاء وتقييم", reciting(await giveTurn()));
    await screen.findByText(ar.liveSession.gradeRecitation);
  };
  const type = (label: string, value: string) => fireEvent.change(screen.getByLabelText(label), { target: { value } });
  const failed = () => screen.findByText("generic error");
  const recorded = () => server.recitations.map((r) => [r.student_id, r.surah, r.ayah_start, r.ayah_end, r.plan_status, r.grade]);
  /** Where the first press breaks off. */
  const breaks: [string, () => void][] = [
    ["recorded, the grade refused", () => (server.failOnce = "/complete")],
    ["recorded, but the answer never came", () => (server.loseOnce = "recitations")],
    ["graded, but the answer never came", () => (server.loseOnce = "/complete")],
    ["nothing arrived", () => (server.failOnce = "recitations")],
  ];

  it.each(breaks)("%s: a second press", async (_what, breakOff) => {
    await openPanel();
    server.broadcast = false;
    breakOff();
    await grade(ar.recitations.good);
    await failed();
    await grade(ar.recitations.weak);
    await waitFor(() => expect(screen.queryByText(ar.liveSession.gradeRecitation)).toBeNull());
    expect(recorded()).toEqual([["u1", 67, 27, 27, "completed", "weak"]]);
  });

  it.each(breaks.filter(([what]) => !what.startsWith("graded")))("%s: the panel closed and opened again", async (_what, breakOff) => {
    await openPanel();
    breakOff();
    await grade(ar.recitations.good);
    await failed();
    press("إغلاق");
    await waitFor(() => expect(screen.queryByText(ar.liveSession.gradeRecitation)).toBeNull());
    press("إنهاء التسميع");
    await grade(ar.recitations.good);
    await waitFor(() => expect(recorded()).toEqual([["u1", 67, 27, 27, "completed", "good"]]));
    expect(server.recitations).toHaveLength(1);
  });

  it.each(breaks)("%s: the آيات corrected before the second press", async (_what, breakOff) => {
    await openPanel();
    server.broadcast = false;
    breakOff();
    await grade(ar.recitations.good);
    await failed();
    type(ar.recitations.ayahEnd, "30");
    await grade(ar.recitations.good);
    await waitFor(() => expect(recorded()).toEqual([["u1", 67, 27, 30, "completed", "good"]]));
    expect(server.recitations).toHaveLength(1);
  });

  const mark = () => {
    press("كلمة من المصحف");
    press("أحسنت");
  };

  it("a mark whose recitation was recorded, but the answer never came: the next mark goes to that one", async () => {
    open();
    await inRoom();
    await giveTurn();
    closeList();
    server.loseOnce = "recitations";
    mark();
    await waitFor(() => expect(server.recitations).toHaveLength(1));
    await screen.findByText(ar.annotation.creationFailed);
    mark();
    await waitFor(() => expect(calls.marks).toEqual(["new1"]));
    expect(server.recitations).toHaveLength(1);
  });

  it("a mark for أمل still on its way when هاجر gets the turn: the mark of هاجر goes to her own", async () => {
    open();
    await inRoom();
    await giveTurn("أمل");
    closeList();
    let arrive = () => {};
    server.hold = new Promise<void>((done) => (arrive = done));
    mark();
    await waitFor(() => expect(calls.posts).toHaveLength(1));
    server.hold = null;
    act(() => roomState.set({ activeReciterId: "u2" }));
    mark();
    await waitFor(() => expect(calls.marks).toHaveLength(1));
    await act(async () => arrive());
    await waitFor(() => expect(calls.marks).toHaveLength(2));
    const whose = calls.marks.map((id) => server.recitations.find((r) => r.id === id)!.student_id);
    expect(whose).toEqual(["u2", "u1"]);
  });

  it("graded, but the answer never came, and the room says so: the panel closes by itself", async () => {
    await openPanel();
    server.loseOnce = "/complete";
    await grade(ar.recitations.good);
    await waitFor(() => expect(screen.queryByText(ar.liveSession.gradeRecitation)).toBeNull());
    expect(recorded()).toEqual([["u1", 67, 27, 27, "completed", "good"]]);
  });
});

describe("AF-069 review 5: a طالبة who missed the end of the حلقة", () => {
  /** Her phone was locked when it ended: no message, only the next answer of the server. */
  const wake = async (qc: QueryClient) => act(() => qc.invalidateQueries({ queryKey: ["sessions", "detail", "s1"] }));
  const notStarted = () => screen.queryByText(ar.liveSession.notStarted.title);

  it.each([
    ["completed", ar.liveSession.sessionEndedMessage],
    ["cancelled", ar.liveSession.sessionNotActive],
  ] as const)("wakes up to a حلقة that is %s: its page, not «لم تبدأ الحلقة بعد»", async (status, message) => {
    const { qc } = open(student);
    await inRoom();
    server.session.status = status;
    await wake(qc);
    expect(await screen.findByTestId("session-page")).toHaveTextContent(message);
    expect(notStarted()).toBeNull();
  });

  it("opens the address of a حلقة that is over: its page too", async () => {
    server.session.status = "completed";
    open(student);
    expect(await screen.findByTestId("session-page")).toBeInTheDocument();
  });

  it("before the start she waits, and enters by herself when it starts", async () => {
    server.session.status = "scheduled";
    const { qc } = open(student);
    await waitFor(() => expect(notStarted()).toBeInTheDocument());
    server.session.status = "in_progress";
    await wake(qc);
    await inRoom();
    expect(notStarted()).toBeNull();
  });
});

describe("AF-069 review 6: the server fails once in the middle of the حلقة", () => {
  it.each([
    ["the أميرة", undefined],
    ["a طالبة", student],
  ])("%s stays in the room", async (_who, user) => {
    const { qc } = open(user);
    await inRoom();
    server.failOnce = "sessions/s1";
    await act(() => qc.refetchQueries({ queryKey: ["sessions", "detail", "s1"] }));
    expect(qc.getQueryState(["sessions", "detail", "s1"])?.error).toBeTruthy();
    await inRoom();
    expect(screen.queryByText("generic error")).toBeNull();
    expect(last.audio!.autoConnect).toBe(true);
  });

  it("with nothing loaded yet, the error is said", async () => {
    server.failOnce = "sessions/s1";
    open();
    expect(await screen.findByText("generic error")).toBeInTheDocument();
  });
});

describe("AF-069: leaving the room", () => {
  const closingTheTabAsks = () => !window.dispatchEvent(new Event("beforeunload", { cancelable: true }));

  it("closing the tab asks while the حلقة runs, and no more once it ended", async () => {
    open(student);
    await inRoom();
    expect(closingTheTabAsks()).toBe(true);
    act(() => last.ws!.onSessionEnded!());
    await screen.findByTestId("session-page");
    expect(closingTheTabAsks()).toBe(false);
  });

  it("a full room sends her to the page of the حلقة without a question", async () => {
    open(student);
    await inRoom();
    act(() => last.ws!.onJoinRejected!("Room is full"));
    expect(await screen.findByTestId("session-page")).toHaveTextContent(ar.liveSession.roomFull);
  });
});
