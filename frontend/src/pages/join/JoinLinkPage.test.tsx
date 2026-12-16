// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-030: the join link page in every state of plan 3.3 / contract 2.1.

import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes, useLocation } from "react-router-dom";
import i18n from "../../i18n";
import { useAuthStore } from "../../stores/authStore";
import type { JoinAnswer } from "../../types";

const openJoinLink = vi.fn();
const fetchJoinStatus = vi.fn();
vi.mock("../../data/join", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../data/join")>()),
  openJoinLink: (...args: unknown[]) => openJoinLink(...args),
  fetchJoinStatus: (...args: unknown[]) => fetchJoinStatus(...args),
}));

// AF-046 (phase R): the «حلقتي» link reads the open مقررات; here one مقرر
// (an unknown answer counts as one), so it stays as it was.
vi.mock("../../data/courses", async (importOriginal) => ({
  ...(await importOriginal<typeof import("../../data/courses")>()),
  useOpenCourses: () => ({ data: undefined, isError: true }),
}));

import { JoinLinkPage, JOIN_POLL_MS, MEET_AUTO_MOVE_MS, meetNavigation } from "./JoinLinkPage";

const MEET = "https://meet.google.com/abc-defg-hij";
const START = Date.parse("2026-12-16T12:00:00Z");

function answer(over: Partial<JoinAnswer> = {}): JoinAnswer {
  return {
    state: "enter",
    mode: "livekit",
    relation: "student",
    series_title: "سلسلة الأربعاء",
    session: {
      id: "s1",
      title: null,
      scheduled_at: new Date(START).toISOString(),
      duration_minutes: 60,
      status: "in_progress",
      timezone: "Asia/Muscat",
    },
    opens_at: null,
    next: null,
    place_name: null,
    url: null,
    needs_start: false,
    ...over,
  };
}

function refusal(status: number, code: string) {
  return { isAxiosError: true, response: { status, data: { error: code, code } } };
}

function Probe({ label }: { label: string }) {
  const location = useLocation();
  return <p data-testid="probe">{`${label}:${location.pathname}`}</p>;
}

function renderAt(path = "/j/k7m2-p9xd") {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <MemoryRouter initialEntries={[path]}>
        <Routes>
          <Route path="/j/:code" element={<JoinLinkPage />} />
          <Route path="/sessions/:id/live" element={<Probe label="live" />} />
          <Route path="/sessions/:id" element={<Probe label="session" />} />
          <Route path="/choose-series" element={<Probe label="choose" />} />
          <Route path="/" element={<Probe label="home" />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
}

async function flush(ms = 0) {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

function setPointer(desktop: boolean) {
  window.matchMedia = vi.fn().mockImplementation((query: string) => ({
    matches: desktop,
    media: query,
    onchange: null,
    addListener: vi.fn(),
    removeListener: vi.fn(),
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    dispatchEvent: vi.fn(),
  }));
}

beforeAll(async () => {
  await i18n.changeLanguage("ar");
});

beforeEach(() => {
  vi.useFakeTimers({ shouldAdvanceTime: true });
  vi.setSystemTime(START);
  openJoinLink.mockReset();
  fetchJoinStatus.mockReset();
  setPointer(false);
  useAuthStore.setState({
    token: "t",
    user: { id: "u1", name: "x", role: "student", permissions: ["room_join"] } as never,
    isLoading: false,
  });
});

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe("JoinLinkPage: entering", () => {
  it("opens the link once and goes into the running Afifa room", async () => {
    openJoinLink.mockResolvedValue(answer());
    renderAt();
    await flush();
    expect(openJoinLink).toHaveBeenCalledTimes(1);
    expect(openJoinLink).toHaveBeenCalledWith("k7m2-p9xd", { start: false });
    expect(screen.getByTestId("probe")).toHaveTextContent("live:/sessions/s1/live");
  });

  it("Meet: says she is recorded and offers a real link, never jumping on a phone", async () => {
    const go = vi.spyOn(meetNavigation, "go").mockImplementation(() => undefined);
    openJoinLink.mockResolvedValue(answer({ mode: "google_meet", url: MEET }));
    renderAt();
    await flush();
    expect(screen.getByText("تم تسجيل دخولكِ")).toBeInTheDocument();
    const link = screen.getByTestId("join-meet-link");
    expect(link.tagName).toBe("A");
    expect(link).toHaveAttribute("href", MEET);
    expect(link).toHaveTextContent("ادخلي إلى Google Meet");
    await flush(MEET_AUTO_MOVE_MS * 3);
    expect(go).not.toHaveBeenCalled();
  });

  it("Meet: a computer moves on by itself after a moment", async () => {
    setPointer(true);
    const go = vi.spyOn(meetNavigation, "go").mockImplementation(() => undefined);
    openJoinLink.mockResolvedValue(answer({ mode: "google_meet", url: MEET }));
    renderAt();
    await flush();
    expect(go).not.toHaveBeenCalled();
    await flush(MEET_AUTO_MOVE_MS + 50);
    expect(go).toHaveBeenCalledWith(MEET);
  });

  it("Meet: a refused start says why and does not move her by itself (review L3)", async () => {
    setPointer(true);
    useAuthStore.setState({ user: { id: "t1", name: "t", role: "teacher", permissions: [] } as never });
    const go = vi.spyOn(meetNavigation, "go").mockImplementation(() => undefined);
    openJoinLink.mockResolvedValue(
      answer({ mode: "google_meet", url: MEET, relation: "teacher", start_refused: "session_already_in_progress" }),
    );
    renderAt();
    await flush();
    expect(screen.getByTestId("join-start-refused")).toHaveTextContent("حلقة أخرى لكِ ما زالت جارية");
    expect(screen.queryByText("ستنتقلين إلى Google Meet خلال لحظات…")).toBeNull();
    expect(screen.getByTestId("join-meet-link")).toHaveAttribute("href", MEET);
    await flush(MEET_AUTO_MOVE_MS * 3);
    expect(go).not.toHaveBeenCalled();
  });

  it("Meet: never offers an address that is not Google Meet", async () => {
    openJoinLink.mockResolvedValue(answer({ mode: "google_meet", url: "https://evil.example/x" }));
    renderAt();
    await flush();
    expect(screen.queryByTestId("join-meet-link")).toBeNull();
    expect(screen.getByTestId("join-meet-missing")).toBeInTheDocument();
  });

  it("teacher on a Meet حلقة not started: one press starts it, then the Meet link", async () => {
    useAuthStore.setState({ user: { id: "t1", name: "t", role: "teacher", permissions: [] } as never });
    openJoinLink
      .mockResolvedValueOnce(
        answer({ mode: "google_meet", relation: "teacher", needs_start: true, can_manage: true, room_id: "r1" }),
      )
      .mockResolvedValueOnce(answer({ mode: "google_meet", relation: "teacher", url: MEET, can_manage: true, room_id: "r1" }));
    renderAt();
    await flush();
    const start = screen.getByTestId("join-start-meet");
    expect(start).toHaveTextContent("ابدئي الحلقة وانتقلي إلى Google Meet");
    // The mode line with «تغيير» for the أميرة.
    expect(screen.getByTestId("join-mode-line")).toHaveTextContent("الطريقة الآن: Google Meet");
    expect(screen.getByRole("link", { name: "تغيير" })).toHaveAttribute("href", "/sessions/s1");
    fireEvent.click(start);
    await flush();
    expect(openJoinLink).toHaveBeenLastCalledWith("k7m2-p9xd", { start: true });
    expect(screen.getByTestId("join-meet-link")).toHaveAttribute("href", MEET);
    // Staff are not told they were recorded.
    expect(screen.queryByText("تم تسجيل دخولكِ")).toBeNull();
  });

  it("?start=1&s=<id> from the حلقة page starts it without a second press", async () => {
    openJoinLink
      .mockResolvedValueOnce(answer({ mode: "google_meet", relation: "teacher", needs_start: true }))
      .mockResolvedValueOnce(answer({ mode: "google_meet", relation: "teacher", url: MEET }));
    renderAt("/j/k7m2-p9xd?start=1&s=s1");
    await flush();
    await flush();
    expect(openJoinLink).toHaveBeenCalledTimes(2);
    expect(openJoinLink).toHaveBeenLastCalledWith("k7m2-p9xd", { start: true });
  });

  it("?start=1 for another حلقة does not start the one the clock picked", async () => {
    openJoinLink.mockResolvedValue(answer({ mode: "google_meet", relation: "teacher", needs_start: true }));
    renderAt("/j/k7m2-p9xd?start=1&s=other");
    await flush();
    await flush();
    expect(openJoinLink).toHaveBeenCalledTimes(1);
    expect(screen.getByTestId("join-start-meet")).toBeInTheDocument();
  });
});

describe("JoinLinkPage: waiting", () => {
  it("student waits for the start: read-only checks, then ONE real call", async () => {
    openJoinLink
      .mockResolvedValueOnce(answer({ state: "wait_start", session: { ...answer().session!, status: "scheduled" } }))
      .mockResolvedValueOnce(answer());
    fetchJoinStatus
      .mockResolvedValueOnce(answer({ state: "wait_start" }))
      .mockResolvedValueOnce(answer({ state: "wait_start" }))
      .mockResolvedValue(answer({ state: "enter" }));
    renderAt();
    await flush();
    expect(screen.getByTestId("join-wait-start")).toHaveTextContent(
      "لم تبدأ الأميرة الحلقة بعد. ستدخلين تلقائيًا عند بدئها.",
    );
    await flush(JOIN_POLL_MS);
    await flush(JOIN_POLL_MS);
    expect(fetchJoinStatus).toHaveBeenCalledTimes(2);
    expect(openJoinLink).toHaveBeenCalledTimes(1);
    await flush(JOIN_POLL_MS);
    await flush();
    expect(openJoinLink).toHaveBeenCalledTimes(2);
    expect(screen.getByTestId("probe")).toHaveTextContent("live:/sessions/s1/live");
  });

  it("the أميرة before the start is sent to the حلقة's page", async () => {
    openJoinLink.mockResolvedValue(answer({ state: "wait_start", relation: "teacher" }));
    renderAt();
    await flush();
    expect(screen.getByTestId("probe")).toHaveTextContent("session:/sessions/s1");
  });

  it("not open yet: day, time in the room's zone, countdown; checks again", async () => {
    const scheduled = START + 40 * 60_000;
    openJoinLink.mockResolvedValueOnce(
      answer({
        state: "not_open",
        session: { ...answer().session!, status: "scheduled", scheduled_at: new Date(scheduled).toISOString() },
        opens_at: new Date(scheduled - 15 * 60_000).toISOString(),
      }),
    );
    openJoinLink.mockResolvedValue(answer({ state: "wait_start" }));
    fetchJoinStatus.mockResolvedValue(answer({ state: "wait_start" }));
    renderAt();
    await flush();
    const box = screen.getByTestId("join-not-open");
    expect(box).toHaveTextContent("لم يُفتح الدخول بعد");
    expect(box).toHaveTextContent("يُفتح الدخول قبل الموعد بـ 15 دقيقة.");
    // 16:40 Muscat (12:40 UTC).
    expect(box).toHaveTextContent("4:40");
    expect(screen.getByTestId("join-countdown")).toHaveTextContent("25:00");
    await flush(1_000);
    expect(screen.getByTestId("join-countdown")).toHaveTextContent("24:59");
    // When the window opens: ONE logged call (an opening, plan 6.1, review
    // L6), then the page waits for the start with read-only checks.
    await flush(JOIN_POLL_MS);
    expect(fetchJoinStatus).toHaveBeenCalled();
    expect(screen.getByTestId("join-wait-start")).toBeInTheDocument();
    expect(openJoinLink).toHaveBeenCalledTimes(2);
    await flush(JOIN_POLL_MS);
    expect(openJoinLink).toHaveBeenCalledTimes(2);
  });
});

describe("JoinLinkPage: nothing to enter", () => {
  it("ended today, with the next date", async () => {
    openJoinLink.mockResolvedValue(
      answer({
        state: "ended",
        next: { id: "s2", scheduled_at: new Date(START + 7 * 86_400_000).toISOString(), timezone: "Asia/Muscat" },
      }),
    );
    renderAt();
    await flush();
    const box = screen.getByTestId("join-ended");
    expect(box).toHaveTextContent("انتهت حلقة اليوم.");
    expect(box).toHaveTextContent("الحلقة القادمة:");
  });

  it("cancelled today", async () => {
    openJoinLink.mockResolvedValue(answer({ state: "cancelled" }));
    renderAt();
    await flush();
    expect(screen.getByTestId("join-cancelled")).toHaveTextContent("أُلغيت حلقة اليوم.");
  });

  it("nothing scheduled", async () => {
    openJoinLink.mockResolvedValue(answer({ state: "none", session: null }));
    renderAt();
    await flush();
    expect(screen.getByTestId("join-none")).toHaveTextContent("لا توجد حلقة قادمة في هذه السلسلة.");
  });

  it("in person: the place and the time", async () => {
    openJoinLink.mockResolvedValue(answer({ state: "in_person", mode: "in_person", place_name: "قاعة 3" }));
    renderAt();
    await flush();
    expect(screen.getByTestId("join-in-person")).toHaveTextContent(
      "هذه الحلقة حضورية في قاعة 3، ويُسجَّل الحضور في المكان.",
    );
  });
});

describe("JoinLinkPage: refusals", () => {
  it("not enrolled: the plain message and her own series (D6)", async () => {
    openJoinLink.mockRejectedValue(refusal(403, "not_enrolled"));
    renderAt();
    await flush();
    expect(screen.getByRole("alert")).toHaveTextContent("هذا الرابط لطالبات سلسلة أخرى.");
    expect(screen.getByRole("link", { name: "حلقتي" })).toHaveAttribute("href", "/choose-series");
    expect(screen.queryByText("سلسلة الأربعاء")).toBeNull();
  });

  it("not enrolled, not a student: home instead", async () => {
    useAuthStore.setState({ user: { id: "t2", name: "t", role: "teacher", permissions: [] } as never });
    openJoinLink.mockRejectedValue(refusal(403, "not_enrolled"));
    renderAt();
    await flush();
    expect(screen.getByRole("link", { name: "الصفحة الرئيسية" })).toHaveAttribute("href", "/");
  });

  it("unknown code", async () => {
    openJoinLink.mockRejectedValue(refusal(404, "unknown_link"));
    renderAt();
    await flush();
    expect(screen.getByRole("alert")).toHaveTextContent("الرابط غير صحيح.");
  });

  it("rate limited: try again", async () => {
    openJoinLink.mockRejectedValueOnce(refusal(429, "rate_limited")).mockResolvedValueOnce(answer());
    renderAt();
    await flush();
    expect(screen.getByRole("alert")).toHaveTextContent("محاولات كثيرة");
    fireEvent.click(screen.getByRole("button", { name: "حاولي مرة أخرى" }));
    await flush();
    expect(screen.getByTestId("probe")).toHaveTextContent("live:/sessions/s1/live");
  });
});

describe("JoinLinkPage in English", () => {
  it("has the English strings of plan 10", async () => {
    await i18n.changeLanguage("en");
    try {
      openJoinLink.mockResolvedValue(answer({ mode: "google_meet", url: MEET }));
      renderAt();
      await flush();
      expect(screen.getByText("Your arrival is recorded")).toBeInTheDocument();
      expect(screen.getByTestId("join-meet-link")).toHaveTextContent("Go to Google Meet");
    } finally {
      await i18n.changeLanguage("ar");
    }
  });
});

describe("AF-039 / AF-035: what her start answered", () => {
  function teacher() {
    useAuthStore.setState({ user: { id: "t1", name: "t", role: "teacher", permissions: [] } as never });
  }

  it("an earlier حلقة ended: the notice, and no automatic move to Meet", async () => {
    teacher();
    setPointer(true);
    const go = vi.spyOn(meetNavigation, "go").mockImplementation(() => undefined);
    openJoinLink
      .mockResolvedValueOnce(answer({ mode: "google_meet", relation: "teacher", needs_start: true }))
      .mockResolvedValueOnce(
        answer({
          mode: "google_meet",
          relation: "teacher",
          url: MEET,
          ended_previous: { id: "s0", title: "حلقة الفجر", scheduled_at: "2026-12-16T09:00:00Z" },
          meet_open: "ok",
        }),
      );
    renderAt();
    await flush();
    fireEvent.click(screen.getByTestId("join-start-meet"));
    await flush();
    expect(screen.getByTestId("start-notice-previous-ended")).toHaveTextContent(
      "أُنهيت حلقتكِ السابقة «حلقة الفجر» تلقائيًا لأن وقتها انتهى.",
    );
    await flush(MEET_AUTO_MOVE_MS + 500);
    expect(go).not.toHaveBeenCalled();
    expect(screen.getByTestId("join-meet-link")).toHaveAttribute("href", MEET);
    // Kept for the حلقة page.
    expect(window.sessionStorage.getItem("afifa.startNotice.s1")).toContain("s0");
  });

  it("the room could not be opened: the open-failed line", async () => {
    teacher();
    openJoinLink
      .mockResolvedValueOnce(answer({ mode: "google_meet", relation: "teacher", needs_start: true }))
      .mockResolvedValueOnce(answer({ mode: "google_meet", relation: "teacher", url: MEET, meet_open: "failed" }));
    renderAt();
    await flush();
    fireEvent.click(screen.getByTestId("join-start-meet"));
    await flush();
    expect(screen.getByTestId("start-notice-open-failed")).toHaveTextContent("تعذّر فتح الغرفة تلقائيًا");
  });

  it("W3: the room is no longer managed (dead permission): the plan's line, a way to the profile, no automatic move", async () => {
    teacher();
    setPointer(true);
    window.sessionStorage.clear();
    const go = vi.spyOn(meetNavigation, "go").mockImplementation(() => undefined);
    openJoinLink
      .mockResolvedValueOnce(answer({ mode: "google_meet", relation: "teacher", needs_start: true }))
      .mockResolvedValueOnce(answer({ mode: "google_meet", relation: "teacher", url: MEET, meet_open: "unmanaged" }));
    renderAt();
    await flush();
    fireEvent.click(screen.getByTestId("join-start-meet"));
    await flush();
    expect(screen.getByTestId("start-notice-unmanaged")).toHaveTextContent(
      "انقطع الربط مع Google. من عناصر تحكم المضيف في Meet اجعلي الدخول \"مفتوح\"، أو اقبلي الطالبات يدويًا، ثم أعيدي الربط من ملفكِ.",
    );
    expect(screen.getByTestId("start-notice-reconnect")).toHaveAttribute("href", "/profile");
    // The Meet button stays on this page: the profile opens in another tab.
    expect(screen.getByTestId("start-notice-reconnect")).toHaveAttribute("target", "_blank");
    expect(screen.queryByTestId("start-notice-open-failed")).toBeNull();
    expect(window.sessionStorage.getItem("afifa.startNotice.s1")).toContain("meetOpenUnmanaged");
    await flush(MEET_AUTO_MOVE_MS + 500);
    expect(go).not.toHaveBeenCalled();
    go.mockRestore();
  });

  it("a plain start: no notice, the usual automatic move", async () => {
    teacher();
    setPointer(true);
    window.sessionStorage.clear();
    const go = vi.spyOn(meetNavigation, "go").mockImplementation(() => undefined);
    openJoinLink
      .mockResolvedValueOnce(answer({ mode: "google_meet", relation: "teacher", needs_start: true }))
      .mockResolvedValueOnce(answer({ mode: "google_meet", relation: "teacher", url: MEET, meet_open: "ok", ended_previous: null }));
    renderAt();
    await flush();
    fireEvent.click(screen.getByTestId("join-start-meet"));
    await flush();
    expect(screen.queryByTestId("start-notices")).toBeNull();
    await flush(MEET_AUTO_MOVE_MS + 500);
    expect(go).toHaveBeenCalledWith(MEET);
  });

  it("a student waiting for a Google-made room sees no meet.google.com address", async () => {
    openJoinLink.mockResolvedValue(answer({ state: "wait_start", mode: "google_meet", url: null }));
    fetchJoinStatus.mockResolvedValue(answer({ state: "wait_start", mode: "google_meet", url: null }));
    const { container } = renderAt();
    await flush();
    expect(screen.getByTestId("join-wait-start")).toBeInTheDocument();
    expect(container.innerHTML).not.toContain("meet.google.com");
  });
});

describe("AF-035 W2: the account line and the phone's waiting text", () => {
  const EMAIL = "reem@example.org";
  const waiting = (over: Partial<JoinAnswer> = {}) =>
    answer({
      state: "wait_start",
      mode: "google_meet",
      url: null,
      session: { ...answer().session!, status: "scheduled" },
      ...over,
    });

  it("a student waiting on a phone for a Google-made room: the button will appear here, with her e-mail, no Meet address", async () => {
    setPointer(false);
    openJoinLink.mockResolvedValue(waiting({ same_account_email: EMAIL }));
    // The read-only status answer has no e-mail: the line stays.
    fetchJoinStatus.mockResolvedValue(waiting());
    const { container } = renderAt();
    await flush();
    const box = screen.getByTestId("join-wait-start");
    expect(box).toHaveTextContent("لم تبدأ الأميرة الحلقة بعد. سيظهر زر الدخول هنا عند بدئها.");
    expect(screen.getByTestId("join-same-account")).toHaveTextContent(
      "ادخلي Google Meet بحساب Google نفسه الذي تدخلين به عفيفة",
    );
    expect(screen.getByTestId("join-same-account")).toHaveTextContent(EMAIL);
    await flush(JOIN_POLL_MS);
    expect(fetchJoinStatus).toHaveBeenCalled();
    expect(screen.getByTestId("join-same-account")).toHaveTextContent(EMAIL);
    expect(container.innerHTML).not.toContain("meet.google.com");
  });

  it("on a computer the waiting text stays AF-030's (it moves on by itself)", async () => {
    setPointer(true);
    openJoinLink.mockResolvedValue(waiting({ same_account_email: EMAIL }));
    fetchJoinStatus.mockResolvedValue(waiting());
    renderAt();
    await flush();
    expect(screen.getByTestId("join-wait-start")).toHaveTextContent("ستدخلين تلقائيًا عند بدئها.");
  });

  it("an Afifa-room wait on a phone keeps AF-030's text and has no account line", async () => {
    setPointer(false);
    openJoinLink.mockResolvedValue(waiting({ mode: "livekit", same_account_email: EMAIL }));
    fetchJoinStatus.mockResolvedValue(waiting({ mode: "livekit" }));
    renderAt();
    await flush();
    expect(screen.getByTestId("join-wait-start")).toHaveTextContent("ستدخلين تلقائيًا عند بدئها.");
    expect(screen.queryByTestId("join-same-account")).toBeNull();
  });

  it("entering Meet: the account line with her e-mail under the button; the address only in the link itself", async () => {
    setPointer(false);
    openJoinLink.mockResolvedValue(
      answer({ mode: "google_meet", url: `${MEET}?authuser=${encodeURIComponent(EMAIL)}`, same_account_email: EMAIL }),
    );
    renderAt();
    await flush();
    expect(screen.getByTestId("join-meet-link")).toHaveAttribute("href", `${MEET}?authuser=${encodeURIComponent(EMAIL)}`);
    expect(screen.getByTestId("join-same-account")).toHaveTextContent(EMAIL);
    // The address is never written out as text on her page.
    expect(screen.getByTestId("join-page").textContent).not.toContain("meet.google.com");
  });

  it("no account line without the field (older server, pasted link) nor for the أميرة", async () => {
    openJoinLink.mockResolvedValue(answer({ mode: "google_meet", url: MEET }));
    const first = renderAt();
    await flush();
    expect(screen.getByTestId("join-meet")).toBeInTheDocument();
    expect(screen.queryByTestId("join-same-account")).toBeNull();
    first.unmount();

    openJoinLink.mockResolvedValue(
      answer({ mode: "google_meet", url: MEET, relation: "teacher", same_account_email: EMAIL }),
    );
    renderAt();
    await flush();
    expect(screen.getByTestId("join-meet")).toBeInTheDocument();
    expect(screen.queryByTestId("join-same-account")).toBeNull();
  });

  it("the أميرة on a managed room still gets needs_start, so ?start=1 starts it (no redirect first)", async () => {
    openJoinLink
      .mockResolvedValueOnce(answer({ mode: "google_meet", relation: "teacher", needs_start: true, url: null }))
      .mockResolvedValueOnce(answer({ mode: "google_meet", relation: "teacher", url: MEET, meet_open: "ok" }));
    renderAt("/j/k7m2-p9xd?start=1&s=s1");
    await flush();
    await flush();
    expect(openJoinLink).toHaveBeenCalledTimes(2);
    expect(openJoinLink.mock.calls[1]![1]).toEqual({ start: true });
    expect(screen.queryByTestId("probe")).toBeNull();
  });
});
