// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042: the «شرح بالفيديو» button, the player and the videos page.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter } from "react-router-dom";
import { TooltipProvider } from "@/components/ui/tooltip";
import type { HelpVideo } from "../../data/helpVideos";
import { hv } from "../../test/helpVideosFixture";

let videos: HelpVideo[] = [];
/** The signed links the server would make for `…/{id}/media`. */
let media: (url: string) => unknown = (url) => {
  const id = url.split("/").at(-2);
  return { video: `/api/help/media/${id}/video?u=u1&e=9&s=sig`, captions: `/api/help/media/${id}/captions?u=u1&e=9&s=sig`, expires_at: "2030-01-01T00:00:00Z" };
};
const get = vi.fn(async (url: string) => ({ data: url.endsWith("/media") ? media(url) : url.startsWith("help/videos") ? videos : [] }));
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
// jsdom has no media playback: each test decides what play() does.
let playImpl: () => Promise<void> = () => Promise.resolve();
const play = vi.fn(() => playImpl());

import { useAuthStore } from "../../stores/authStore";
import { VideoGuideButton } from "./VideoGuideButton";
import { HelpVideoPlayerHost } from "./HelpVideoPlayer";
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
  playImpl = () => Promise.resolve();
  play.mockClear();
  vi.spyOn(HTMLMediaElement.prototype, "play").mockImplementation(play);
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => undefined);
  media = (url) => {
    const id = url.split("/").at(-2);
    return { video: `/api/help/media/${id}/video?u=u1&e=9&s=sig`, captions: `/api/help/media/${id}/captions?u=u1&e=9&s=sig`, expires_at: "2030-01-01T00:00:00Z" };
  };
});
const mediaCalls = () => get.mock.calls.map((c) => c[0]).filter((u) => u.endsWith("/media"));
const videoEl = async () => (await screen.findByTestId("help-video-element")) as HTMLVideoElement;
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
    // Nothing about the video is fetched before the press.
    expect(document.querySelector("video, iframe")).toBeNull();
    expect(mediaCalls()).toEqual([]);
    fireEvent.click(btn);
    const el = await videoEl();
    // Its own links, asked for when the player opened; at the screen's second.
    expect(mediaCalls()).toEqual([`help/videos/${ST03.id}/media`]);
    expect(el.getAttribute("src")).toBe(`/api/help/media/${ST03.id}/video?u=u1&e=9&s=sig#t=18`);
    expect(el.getAttribute("preload")).toBe("none");
    expect(el.hasAttribute("controls") && el.hasAttribute("playsinline")).toBe(true);
    // The Arabic subtitles track, on by default.
    const track = el.querySelector("track")!;
    expect([track.getAttribute("kind"), track.getAttribute("srclang"), track.hasAttribute("default")]).toEqual(["subtitles", "ar", true]);
    expect(track.getAttribute("src")).toBe(`/api/help/media/${ST03.id}/captions?u=u1&e=9&s=sig`);
    expect(play).toHaveBeenCalledTimes(1);
    expect(screen.getByText(/help\.player\.startsAt/)).toBeInTheDocument();
    // «من البداية» loads it again from 0.
    fireEvent.click(screen.getByText("help.player.fromStart"));
    await waitFor(() => expect(screen.getByTestId("help-video-element").getAttribute("src")).toBe(`/api/help/media/${ST03.id}/video?u=u1&e=9&s=sig`));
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
    expect((await videoEl()).getAttribute("src")).toContain(`/media/${T02.id}/video`);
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
  it("says unavailable when the server gives no links (hidden, above her role, file missing)", async () => {
    setRole("platform_staff");
    videos = [ST04];
    media = () => {
      throw new Error("404");
    };
    renderWith(<div />);
    act(() => useHelpPlayer.getState().open([{ video: ST04, start: 0 }]));
    expect(await screen.findByText("help.player.unavailable")).toBeInTheDocument();
    expect(screen.getByText("help.player.fixInAdmin")).toBeInTheDocument();
    expect(document.querySelector("video")).toBeNull();
    // «إعادة المحاولة» asks again.
    media = (url) => ({ video: `/api/help/media/${url.split("/").at(-2)}/video?s=x`, captions: null, expires_at: "" });
    fireEvent.click(screen.getByText("help.player.retry"));
    const el = await videoEl();
    expect(el.querySelector("track")).toBeNull();
  });

  it("makes the links again once after an error (expired), from where she was, then says it failed", async () => {
    setRole("student");
    videos = [ST04];
    renderWith(<div />);
    act(() => useHelpPlayer.getState().open([{ video: ST04, start: 0 }]));
    const el = await videoEl();
    Object.defineProperty(el, "currentTime", { value: 42, writable: true, configurable: true });
    fireEvent.error(el);
    await waitFor(() => expect(mediaCalls()).toHaveLength(2));
    await waitFor(() => expect(screen.getByTestId("help-video-element").getAttribute("src")).toContain("#t=42"));
    fireEvent.error(screen.getByTestId("help-video-element"));
    expect((await screen.findByRole("alert")).textContent).toContain("help.player.failed");
    expect(screen.queryByText("help.player.fixInAdmin")).toBeNull();
  });

  it("offers a big play button when the browser will not start by itself", async () => {
    setRole("student");
    videos = [ST04];
    playImpl = () => Promise.reject(new Error("NotAllowedError"));
    renderWith(<div />);
    act(() => useHelpPlayer.getState().open([{ video: ST04, start: 0 }]));
    const tap = await screen.findByTestId("help-video-tap");
    expect(tap.textContent).toContain("help.player.tapToPlay");
    playImpl = () => Promise.resolve();
    fireEvent.click(tap);
    expect(play).toHaveBeenCalledTimes(2);
    fireEvent.playing(screen.getByTestId("help-video-element"));
    expect(screen.queryByTestId("help-video-tap")).toBeNull();
  });

  it("at the end covers the picture with «التالي» and marks it watched", async () => {
    setRole("student");
    videos = [ST04, ST03];
    renderWith(<div />);
    act(() => useHelpPlayer.getState().open([{ video: ST04, start: 0 }]));
    fireEvent.ended(await videoEl());
    expect(await screen.findByText("help.player.next")).toBeInTheDocument();
    expect(screen.getByText("فيديو ST03")).toBeInTheDocument();
    expect(put).toHaveBeenCalledWith(`help/videos/${ST04.id}/watched`);
    fireEvent.click(screen.getByText("help.player.playNext"));
    await waitFor(() => expect(screen.getByTestId("help-video-element").getAttribute("src")).toContain(`/media/${ST03.id}/video`));
  });

  it("uses a portrait frame for phone videos and notes Arabic narration in English", async () => {
    language = "en";
    setRole("student");
    const portrait = hv({ code: "ST06", orientation: "portrait" });
    videos = [portrait];
    renderWith(<div />);
    act(() => useHelpPlayer.getState().open([{ video: portrait, start: 0 }]));
    await videoEl();
    expect(screen.getByTestId("help-video-box").style.aspectRatio).toBe("1080 / 2338");
    expect(screen.getByText("help.player.englishNote")).toBeInTheDocument();
  });

  it("the editors' preview asks the admin route and sets no watched mark", async () => {
    setRole("platform_staff");
    videos = [];
    renderWith(<div />);
    act(() => useHelpPlayer.getState().open([{ video: ST04, start: 5, preview: true }]));
    await videoEl();
    expect(mediaCalls()).toEqual([`admin/help-videos/${ST04.id}/media`]);
    expect(screen.queryByText("help.player.watched")).toBeNull();
    fireEvent.ended(screen.getByTestId("help-video-element"));
    await screen.findByText("help.player.replay");
    expect(put).not.toHaveBeenCalled();
  });

  it("signed out, a public video's links come from the public route", async () => {
    const PB01 = hv({ code: "PB01", audience: "public" });
    videos = [PB01];
    renderWith(<div />);
    act(() => useHelpPlayer.getState().open([{ video: PB01, start: 0 }]));
    await videoEl();
    expect(mediaCalls()).toEqual([`help/videos/public/${PB01.id}/media`]);
  });
});

describe("HelpVideosPage", () => {
  it("a student sees no tabs, her start-here, groups with videos only, and no video request", async () => {
    setRole("student");
    videos = [ST04, ST03];
    renderWith(<HelpVideosPage />);
    expect(await screen.findByTestId("help-start-ST04")).toBeInTheDocument();
    expect(screen.queryByRole("tablist")).toBeNull();
    expect(screen.getByText("help.groups.start")).toBeInTheDocument();
    expect(screen.queryByText("help.groups.series")).toBeNull();
    expect(screen.getByTestId("help-card-ST03").textContent).toContain("١:٢٨");
    expect(document.querySelector("video, iframe")).toBeNull();
    expect(mediaCalls()).toEqual([]);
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
