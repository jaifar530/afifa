// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042: the «شرح بالفيديو» button, the player and the videos page.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { TooltipProvider } from "@/components/ui/tooltip";
import type { HelpVideo } from "../../data/helpVideos";
import { hv } from "../../test/helpVideosFixture";

let videos: HelpVideo[] = [];
const get = vi.fn(async (url: string) => ({ data: url.startsWith("help/videos") ? videos : [] }));
const put = vi.fn(async (url: string) => ({ data: url ? null : null }));
const del = vi.fn(async (url: string) => ({ data: url ? null : null }));

vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    put: (url: string) => put(url),
    delete: (url: string) => del(url),
    post: vi.fn(),
  },
  userFacingApiError: () => "generic error",
}));
let language = "ar";
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key}|${JSON.stringify(opts)}` : key),
    i18n: { language, exists: () => true },
  }),
}));
// The player API never loads in tests: each test decides what it does.
let attach: (frame: HTMLIFrameElement, events: { onReady?: () => void; onStateChange?: (e: { data: number }) => void; onError?: (e: { data: number }) => void }) => Promise<{ destroy(): void }>;
vi.mock("./youtubeApi", () => ({
  YT_ENDED: 0,
  YT_UNAVAILABLE: new Set([100, 101, 150, 153]),
  attachPlayer: (frame: HTMLIFrameElement, events: never) => attach(frame, events),
}));

import { useAuthStore } from "../../stores/authStore";
import { VideoGuideButton } from "./VideoGuideButton";
import { HelpVideoPlayerHost, READY_TIMEOUT_MS } from "./HelpVideoPlayer";
import { useHelpPlayer } from "./helpPlayerStore";
import { HelpVideosPage } from "../../pages/help/HelpVideosPage";

function setRole(role: "student" | "teacher" | "supervisor" | "platform_staff" | "admin") {
  useAuthStore.setState({ user: { id: "u1", role, permissions: role === "admin" || role === "platform_staff" ? ["operations_settings"] : [] } as never });
}

function renderWith(ui: React.ReactNode) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <TooltipProvider>
        <MemoryRouter>
          {ui}
          <HelpVideoPlayerHost />
        </MemoryRouter>
      </TooltipProvider>
    </QueryClientProvider>,
  );
}

const ST04 = hv({ code: "ST04", screens: [{ key: "home", start: 0, order: 10 }], start_here: true, group_key: "start" });
const ST03 = hv({ code: "ST03", screens: [{ key: "home", start: 0, order: 20 }, { key: "choose-series", start: 18, order: 10 }], group_key: "start", sort_order: 20, keywords: "اختيار، حلقة" });
const T11 = hv({ code: "T11", audience: "teacher", group_key: "changes", screens: [{ key: "session#change-request", start: 30, order: 10 }] });
const T02 = hv({ code: "T02", audience: "teacher", group_key: "start", start_here: true, screens: [{ key: "home", start: 12, order: 10 }] });

beforeEach(() => {
  language = "ar";
  videos = [];
  get.mockClear();
  put.mockClear();
  del.mockClear();
  useHelpPlayer.getState().close();
  attach = async () => ({ destroy() {} });
});
afterEach(() => {
  vi.useRealTimers();
  useAuthStore.setState({ user: null });
});

describe("VideoGuideButton", () => {
  it("is not shown when no video for her explains the screen", async () => {
    setRole("student");
    videos = [ST04, ST03];
    renderWith(<VideoGuideButton screen="users" />);
    await screen.findByText("x").catch(() => undefined);
    expect(screen.queryByRole("button")).toBeNull();
  });

  it("opens the single match at its second, over the page", async () => {
    setRole("student");
    videos = [ST04, ST03];
    renderWith(<VideoGuideButton screen="choose-series" />);
    const btn = await screen.findByRole("button", { name: /help\.guide\.aria/ });
    expect(btn.textContent).toContain("help.guide.label");
    expect(btn.textContent).not.toContain("·");
    // Nothing from YouTube before the press.
    expect(document.querySelector("iframe")).toBeNull();
    fireEvent.click(btn);
    const frame = await screen.findByTestId("help-video-frame");
    const src = new URL(frame.getAttribute("src")!);
    expect(src.pathname).toBe(`/embed/${ST03.youtube_id}`);
    expect(src.searchParams.get("start")).toBe("18");
    expect(screen.getByText(/help\.player\.startsAt/)).toBeInTheDocument();
    // «من البداية» reloads it from 0.
    fireEvent.click(screen.getByText("help.player.fromStart"));
    const again = await screen.findByTestId("help-video-frame");
    expect(new URL(again.getAttribute("src")!).searchParams.get("start")).toBeNull();
    // «كل فيديوهات الشرح» opens in a new tab.
    expect(screen.getByText("help.player.allVideos").closest("a")).toHaveAttribute("target", "_blank");
  });

  it("orders several (own role first) and shows the count", async () => {
    setRole("teacher");
    videos = [ST04, ST03, T02, T11];
    renderWith(<VideoGuideButton screen="home" />);
    const btn = await screen.findByRole("button", { name: /help\.guide\.ariaMany/ });
    expect(btn.textContent).toContain("·");
    expect(btn.textContent).toContain("٣");
    fireEvent.click(btn);
    const frame = await screen.findByTestId("help-video-frame");
    expect(frame.getAttribute("src")).toContain(T02.youtube_id);
    const list = screen.getByText("help.player.moreForScreen").parentElement!;
    const items = within(list).getAllByRole("button");
    expect(items.map((b) => b.textContent)).toEqual([
      expect.stringContaining("فيديو T02"),
      expect.stringContaining("فيديو ST04"),
      expect.stringContaining("فيديو ST03"),
    ]);
  });

  it("drops its label in the icon-only form (tabs and dialogs)", async () => {
    setRole("teacher");
    videos = [T11];
    renderWith(<VideoGuideButton screen="session#change-request" compact />);
    const btn = await screen.findByRole("button", { name: /help\.guide\.aria/ });
    expect(btn.textContent).toBe("");
  });
});

describe("HelpVideoPlayer", () => {
  it("falls back when the player does not report ready in time", async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    setRole("student");
    videos = [ST04];
    attach = () => new Promise(() => undefined);
    renderWith(<div />);
    act(() => useHelpPlayer.getState().open([{ video: ST04, start: 0 }]));
    expect(await screen.findByTestId("help-video-frame")).toBeInTheDocument();
    await act(async () => {
      vi.advanceTimersByTime(READY_TIMEOUT_MS + 10);
    });
    expect(screen.getByRole("alert").textContent).toContain("help.player.blocked");
    const link = screen.getByText("help.player.openOnYoutube").closest("a")!;
    expect(link.getAttribute("href")).toBe(`https://www.youtube.com/watch?v=${ST04.youtube_id}`);
    expect(screen.getByText("help.player.retry")).toBeInTheDocument();
  });

  it("says unavailable on a removed or private video", async () => {
    setRole("platform_staff");
    videos = [ST04];
    attach = async (_f, ev) => {
      setTimeout(() => ev.onError?.({ data: 150 }), 0);
      return { destroy() {} };
    };
    renderWith(<div />);
    act(() => useHelpPlayer.getState().open([{ video: ST04, start: 0 }]));
    expect(await screen.findByText("help.player.unavailable")).toBeInTheDocument();
    expect(screen.getByText("help.player.fixInAdmin")).toBeInTheDocument();
  });

  it("at the end covers YouTube with «التالي» and marks it watched", async () => {
    setRole("student");
    videos = [ST04, ST03];
    attach = async (_f, ev) => {
      setTimeout(() => {
        ev.onReady?.();
        ev.onStateChange?.({ data: 0 });
      }, 0);
      return { destroy() {} };
    };
    renderWith(<div />);
    act(() => useHelpPlayer.getState().open([{ video: ST04, start: 0 }]));
    expect(await screen.findByText("help.player.next")).toBeInTheDocument();
    expect(screen.getByText("فيديو ST03")).toBeInTheDocument();
    expect(put).toHaveBeenCalledWith(`help/videos/${ST04.id}/watched`);
    fireEvent.click(screen.getByText("help.player.playNext"));
    const frame = await screen.findByTestId("help-video-frame");
    expect(frame.getAttribute("src")).toContain(ST03.youtube_id);
  });

  it("uses a portrait frame for phone videos and notes Arabic narration in English", async () => {
    language = "en";
    setRole("student");
    const portrait = hv({ code: "ST06", orientation: "portrait" });
    videos = [portrait];
    renderWith(<div />);
    act(() => useHelpPlayer.getState().open([{ video: portrait, start: 0 }]));
    const frame = await screen.findByTestId("help-video-frame");
    expect((frame.parentElement as HTMLElement).style.aspectRatio).toBe("1080 / 2338");
    expect(new URL(frame.getAttribute("src")!).searchParams.get("hl")).toBe("en");
    expect(screen.getByText("help.player.englishNote")).toBeInTheDocument();
  });
});

describe("HelpVideosPage", () => {
  it("a student sees no tabs, her start-here, groups with videos only, and no YouTube request", async () => {
    setRole("student");
    videos = [ST04, ST03];
    renderWith(<HelpVideosPage />);
    expect(await screen.findByTestId("help-start-ST04")).toBeInTheDocument();
    expect(screen.queryByRole("tablist")).toBeNull();
    expect(screen.getByText("help.groups.start")).toBeInTheDocument();
    expect(screen.queryByText("help.groups.series")).toBeNull();
    expect(screen.getByTestId("help-card-ST03").textContent).toContain("١:٢٨");
    expect(document.querySelector("iframe, script[src*='youtube']")).toBeNull();
    expect(get).toHaveBeenCalledWith("help/videos");
  });

  it("orders «ابدئي من هنا» by group and order, not by the server's order", async () => {
    setRole("teacher");
    const T10 = hv({ code: "T10", audience: "teacher", group_key: "attendance", start_here: true });
    videos = [T10, T02];
    renderWith(<HelpVideosPage />);
    await screen.findByTestId("help-start-T02");
    const ids = [...document.querySelectorAll("[data-testid^=help-start-]")].map((e) => e.getAttribute("data-testid"));
    expect(ids).toEqual(["help-start-T02", "help-start-T10"]);
  });

  it("a أميرة gets «لكِ» first, then what students see", async () => {
    setRole("teacher");
    videos = [ST04, ST03, T02, T11];
    renderWith(<HelpVideosPage />);
    const tabs = await screen.findAllByRole("tab");
    expect(tabs.map((t) => t.textContent)).toEqual(["help.tabs.own", "help.tabs.student"]);
    expect(tabs[0]).toHaveAttribute("aria-selected", "true");
    expect(screen.getByTestId("help-card-T11")).toBeInTheDocument();
    expect(screen.queryByTestId("help-card-ST03")).toBeNull();
    fireEvent.click(tabs[1]!);
    expect(screen.getByTestId("help-card-ST03")).toBeInTheDocument();
  });

  it("searches across tabs with the Arabic normaliser and labels the audience", async () => {
    setRole("teacher");
    videos = [ST04, ST03, T02, T11];
    renderWith(<HelpVideosPage />);
    fireEvent.change(await screen.findByTestId("help-search"), { target: { value: "اختيار" } });
    const card = screen.getByTestId("help-card-ST03");
    expect(card.textContent).toContain("help.audience.student");
    expect(screen.queryByTestId("help-card-T11")).toBeNull();
  });

  it("marks watched videos with a tick", async () => {
    setRole("student");
    videos = [{ ...ST03, watched: true }];
    renderWith(<HelpVideosPage />);
    const card = await screen.findByTestId("help-card-ST03");
    expect(within(card).getByText("help.watchedMark")).toBeInTheDocument();
  });
});
