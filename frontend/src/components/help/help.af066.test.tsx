// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-066: direct links to help videos (`/help?v=P06`, `/help?v=P16-P17-P18`),
// the batch player, «نسخ الرابط» with ticked rows, and «من شاهدت ماذا».

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { MemoryRouter, Route, Routes, useLocation, useNavigate } from "react-router-dom";
import { TooltipProvider } from "@/components/ui/tooltip";
import type { AdminHelpVideo, HelpVideo, Watchers } from "../../data/helpVideos";
import { adminHv, hv } from "../../test/helpVideosFixture";

let videos: HelpVideo[] = [];
let adminVideos: AdminHelpVideo[] = [];
let watchers: Watchers | "fail" = { videos: [], people: [] };
const get = vi.fn(async (url: string) => {
  if (url.endsWith("/media")) {
    const id = url.split("/").at(-2);
    return { data: { video: `/api/help/media/${id}/video?u=u1&e=9&s=sig`, captions: null, expires_at: "2030-01-01T00:00:00Z" } };
  }
  if (url === "admin/help-videos/watchers") {
    if (watchers === "fail") throw new Error("down");
    return { data: watchers };
  }
  if (url === "admin/help-videos") return { data: adminVideos };
  if (url.startsWith("help/videos")) return { data: videos };
  return { data: [] };
});
const put = vi.fn(async () => ({ data: null }));

vi.mock("../../lib/api", () => ({
  api: {
    get: (url: string) => get(url),
    put: () => put(),
    delete: vi.fn(async () => ({ data: null })),
    post: vi.fn(),
  },
  userFacingApiError: () => "generic error",
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    t: (key: string, opts?: Record<string, unknown>) => (opts ? `${key}|${JSON.stringify(opts)}` : key),
    i18n: { language: "ar", exists: () => true },
  }),
}));
// The sign-in page without Google's script: the button's success is played
// below the way `GoogleSignInButton` does it (`finishAuthNavigation`).
vi.mock("../auth/GoogleSignInButton", () => ({ GoogleSignInButton: () => null }));
vi.mock("../auth/GoogleAuthSection", () => ({
  GoogleAuthSection: ({ children }: { children: React.ReactNode }) => <>{children}</>,
  GoogleUnavailableNotice: () => null,
}));
vi.mock("../ui/LanguageSwitcher", () => ({ LanguageSwitcher: () => null }));
vi.mock("../auth/AuthBrandHeader", () => ({ AuthBrandHeader: () => null }));

import { useAuthStore } from "../../stores/authStore";
import { HelpVideoPlayerHost } from "./HelpVideoPlayer";
import { useHelpPlayer } from "./helpPlayerStore";
import { HelpVideosPage } from "../../pages/help/HelpVideosPage";
import { HelpVideosAdminPage } from "../../pages/admin/HelpVideosAdminPage";
import { ProtectedRoute } from "../ui/ProtectedRoute";
import { LoginPage } from "../../pages/auth/LoginPage";
import { finishAuthNavigation, SHARE_NEXT_KEY } from "../../lib/safeNext";
import { helpVideoLink, linkedVideos, MAX_LINK_CODES, parseVideoLink } from "../../data/helpVideos";
import { summarizeWatcher, watchSets } from "../../pages/admin/helpWatchers";

type Role = "student" | "teacher" | "supervisor" | "platform_staff" | "admin";

function signIn(role: Role) {
  useAuthStore.setState({
    token: "t",
    isLoading: false,
    user: { id: "u1", role, permissions: role === "admin" || role === "platform_staff" ? ["operations_settings"] : [] } as never,
  });
}

function LocationProbe() {
  const l = useLocation();
  return <p data-testid="location">{`${l.pathname}${l.search}`}</p>;
}

function renderAt(path: string, ui: React.ReactNode = <HelpVideosPage />) {
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(
    <QueryClientProvider client={qc}>
      <TooltipProvider>
        <MemoryRouter initialEntries={[path]}>
          <Routes>
            <Route
              path="*"
              element={
                <>
                  {ui}
                  <LocationProbe />
                </>
              }
            />
          </Routes>
          <HelpVideoPlayerHost />
        </MemoryRouter>
      </TooltipProvider>
    </QueryClientProvider>,
  );
}

// Her catalogue (a مشرفة المنصة): P16-P19 in one group, so the catalogue's
// next of P16 is P17; T05 and ST01 lower down.
const P16 = hv({ code: "P16", audience: "staff", group_key: "people", sort_order: 10 });
const P17 = hv({ code: "P17", audience: "staff", group_key: "people", sort_order: 20 });
const P18 = hv({ code: "P18", audience: "staff", group_key: "people", sort_order: 30 });
const P19 = hv({ code: "P19", audience: "staff", group_key: "people", sort_order: 40 });
const T05 = hv({ code: "T05", audience: "teacher", group_key: "start" });
const ST01 = hv({ code: "ST01", audience: "student", group_key: "start" });

const playerTitle = () => within(screen.getByTestId("help-video-player")).getByRole("heading").textContent;
const videoEl = async () => (await screen.findByTestId("help-video-element")) as HTMLVideoElement;

beforeEach(() => {
  videos = [P16, P17, P18, P19, T05, ST01];
  adminVideos = [];
  watchers = { videos: [], people: [] };
  get.mockClear();
  put.mockClear();
  useHelpPlayer.getState().close();
  sessionStorage.clear();
  vi.spyOn(HTMLMediaElement.prototype, "play").mockImplementation(() => Promise.resolve());
  vi.spyOn(HTMLMediaElement.prototype, "pause").mockImplementation(() => undefined);
});
afterEach(() => {
  useAuthStore.setState({ user: null, token: null });
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

describe("parseVideoLink", () => {
  it("keeps codes in order, upper-cased, without blanks, repeats or malformed parts", () => {
    expect(parseVideoLink("P16-P17-P18-P19")).toEqual(["P16", "P17", "P18", "P19"]);
    expect(parseVideoLink(" p06 ")).toEqual(["P06"]);
    expect(parseVideoLink("p16--P16-st01-<b>x</b>-P1-PPPP12-P1234-T05-")).toEqual(["P16", "ST01", "T05"]);
    expect(parseVideoLink("")).toEqual([]);
    expect(parseVideoLink(null)).toEqual([]);
  });

  it("stops at 60 codes", () => {
    const many = Array.from({ length: 80 }, (_, i) => `T${String(i + 10).padStart(2, "0")}`).join("-");
    const codes = parseVideoLink(many);
    expect(codes).toHaveLength(MAX_LINK_CODES);
    expect(codes[0]).toBe("T10");
    expect(codes.at(-1)).toBe("T69");
  });

  it("links the videos she has, in the link's order, and says when some are missing", () => {
    expect(linkedVideos(videos, ["P18", "P16"])).toEqual({ found: [P18, P16], missing: false });
    expect(linkedVideos(videos, ["P18", "S99"])).toEqual({ found: [P18], missing: true });
    expect(helpVideoLink("https://example.test/", ["P16", "P17"])).toBe("https://example.test/help?v=P16-P17");
  });
});

describe("a direct link on the videos page", () => {
  it("one code opens that video alone, then leaves the address", async () => {
    signIn("platform_staff");
    renderAt("/help?v=P18");
    await waitFor(() => expect(screen.getByTestId("help-video-player")).toBeInTheDocument());
    expect(playerTitle()).toBe("فيديو P18");
    expect(screen.queryByText("help.player.batchList")).toBeNull();
    expect(screen.queryByText("help.player.moreForScreen")).toBeNull();
    await waitFor(() => expect(screen.getByTestId("location")).toHaveTextContent(/^\/help$/));
    expect(screen.queryByTestId("help-link-notice")).toBeNull();
  });

  it("a single-video link keeps the catalogue's next at the end", async () => {
    signIn("platform_staff");
    renderAt("/help?v=P16");
    fireEvent.ended(await videoEl());
    expect(await screen.findByText("help.player.next")).toBeInTheDocument();
    expect(screen.getByText("فيديو P17", { selector: "p" })).toBeInTheDocument();
  });

  it("several codes play as a batch in the link's order, headed «فيديوهات هذه الدفعة»", async () => {
    signIn("platform_staff");
    renderAt("/help?v=P19-P16-P18");
    await waitFor(() => expect(playerTitle()).toBe("فيديو P19"));
    const list = screen.getByText("help.player.batchList").parentElement!;
    expect(within(list).getAllByRole("button").map((b) => b.textContent?.replace(/[٠-٩:]/g, ""))).toEqual(["فيديو P19", "فيديو P16", "فيديو P18"]);
    await waitFor(() => expect(screen.getByTestId("location")).toHaveTextContent(/^\/help$/));
  });

  it("«شاهدي التالي» goes to the next one in the list, not the catalogue's next", async () => {
    signIn("platform_staff");
    renderAt("/help?v=P16-P19-T05");
    fireEvent.ended(await videoEl());
    expect(await screen.findByText("help.player.next")).toBeInTheDocument();
    // The catalogue's next of P16 would be P17.
    expect(screen.getByText("فيديو P19", { selector: "p" })).toBeInTheDocument();
    expect(screen.queryByText("فيديو P17", { selector: "p" })).toBeNull();
    fireEvent.click(screen.getByText("help.player.playNext"));
    await waitFor(() => expect(playerTitle()).toBe("فيديو P19"));
    await waitFor(() => expect(screen.getByTestId("help-video-element").getAttribute("src")).toContain(`/media/${P19.id}/video`));
    // It was marked watched at its end.
    expect(put).toHaveBeenCalledTimes(1);
  });

  it("the last one in the list offers no next", async () => {
    signIn("platform_staff");
    renderAt("/help?v=P17-P16");
    await waitFor(() => expect(playerTitle()).toBe("فيديو P17"));
    act(() => useHelpPlayer.getState().play(1));
    await waitFor(() => expect(playerTitle()).toBe("فيديو P16"));
    fireEvent.ended(await videoEl());
    expect(await screen.findByText("help.player.replay")).toBeInTheDocument();
    expect(screen.queryByText("help.player.playNext")).toBeNull();
    expect(screen.queryByText("help.player.next")).toBeNull();
  });

  it("an unknown code: the rest play, with one calm line", async () => {
    signIn("platform_staff");
    renderAt("/help?v=P16-P99-P17");
    await waitFor(() => expect(playerTitle()).toBe("فيديو P16"));
    expect(screen.getByTestId("help-link-notice")).toHaveTextContent("help.link.some");
    const list = screen.getByText("help.player.batchList").parentElement!;
    expect(within(list).getAllByRole("button")).toHaveLength(2);
  });

  it("a hidden video (the server never sends it): the page opens with «not available»", async () => {
    signIn("platform_staff");
    // P20 is hidden in the catalogue, so it is not in her list.
    renderAt("/help?v=P20");
    expect(await screen.findByTestId("help-link-notice")).toHaveTextContent("help.link.none");
    expect(screen.queryByTestId("help-video-player")).toBeNull();
    expect(screen.getByTestId("help-card-P16")).toBeInTheDocument();
    await waitFor(() => expect(screen.getByTestId("location")).toHaveTextContent(/^\/help$/));
  });

  it("mixed (above her rank, unknown, repeats, junk): her videos in order, the same line, no raw text", async () => {
    signIn("teacher");
    videos = [T05, ST01];
    renderAt("/help?v=P16-st01-ZZ01-ST01-<img src=x>-T05");
    await waitFor(() => expect(playerTitle()).toBe("فيديو ST01"));
    expect(screen.getByTestId("help-link-notice")).toHaveTextContent("help.link.some");
    const list = screen.getByText("help.player.batchList").parentElement!;
    expect(within(list).getAllByRole("button").map((b) => b.textContent?.replace(/[٠-٩:]/g, ""))).toEqual(["فيديو ST01", "فيديو T05"]);
    // (The test's own address probe shows `v` until it is removed.)
    await waitFor(() => expect(screen.getByTestId("location")).toHaveTextContent(/^\/help$/));
    expect(document.body.textContent).not.toMatch(/ZZ01|img|P16/);
    expect(document.querySelector("img")).toBeNull();
  });

  it("lower case codes work", async () => {
    signIn("platform_staff");
    renderAt("/help?v=p17-p18");
    await waitFor(() => expect(playerTitle()).toBe("فيديو P17"));
    expect(screen.getByText("help.player.batchList")).toBeInTheDocument();
    expect(screen.queryByTestId("help-link-notice")).toBeNull();
  });

  it("only junk: «not available», and nothing of it on the page", async () => {
    signIn("platform_staff");
    renderAt("/help?v=%3Cscript%3Ealert(1)%3C%2Fscript%3E");
    expect(await screen.findByTestId("help-link-notice")).toHaveTextContent("help.link.none");
    await waitFor(() => expect(screen.getByTestId("location")).toHaveTextContent(/^\/help$/));
    expect(document.body.textContent).not.toMatch(/<script|alert/);
  });

  it("keeps the other query parameters and opens nothing again after a refresh", async () => {
    signIn("platform_staff");
    renderAt("/help?x=1&v=P16&y=2");
    await waitFor(() => expect(screen.getByTestId("location")).toHaveTextContent("/help?x=1&y=2"));
    act(() => useHelpPlayer.getState().close());
    await waitFor(() => expect(screen.queryByTestId("help-video-player")).toBeNull());
    // The address no longer has `v`: nothing to open again.
    expect(useHelpPlayer.getState().queue).toEqual([]);
  });

  it("waits for the list before reading the link", async () => {
    signIn("platform_staff");
    let release: () => void = () => undefined;
    get.mockImplementationOnce((url: string) => {
      expect(url).toBe("help/videos");
      return new Promise((resolve) => {
        release = () => resolve({ data: videos });
      });
    });
    renderAt("/help?v=P16");
    expect(screen.getByTestId("location")).toHaveTextContent("/help?v=P16");
    expect(screen.queryByTestId("help-video-player")).toBeNull();
    await act(async () => release());
    await waitFor(() => expect(playerTitle()).toBe("فيديو P16"));
  });
});

describe("a signed-out visitor keeps the link through the sign-in", () => {
  function SignInWithGoogle() {
    const navigate = useNavigate();
    return (
      <button
        type="button"
        onClick={() => {
          // What `GoogleSignInButton` does once Google answers.
          signIn("platform_staff");
          finishAuthNavigation(navigate, useAuthStore.getState().user!);
        }}
      >
        google-ok
      </button>
    );
  }

  it("goes to /login with `v` in next, stores it, and comes back to the batch", async () => {
    useAuthStore.setState({ user: null, token: null, isLoading: false });
    const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={qc}>
        <TooltipProvider>
          <MemoryRouter initialEntries={["/help?v=P16-P17-P18"]}>
            <Routes>
              <Route
                path="/login"
                element={
                  <>
                    <LoginPage />
                    <SignInWithGoogle />
                  </>
                }
              />
              <Route
                path="/help"
                element={
                  <ProtectedRoute>
                    <HelpVideosPage />
                  </ProtectedRoute>
                }
              />
            </Routes>
            <LocationProbe />
            <HelpVideoPlayerHost />
          </MemoryRouter>
        </TooltipProvider>
      </QueryClientProvider>,
    );
    // ProtectedRoute: the address rides along as `next`, whole.
    const at = screen.getByTestId("location").textContent!;
    expect(at).toBe("/login?next=/help%3Fv%3DP16-P17-P18");
    expect(new URLSearchParams(at.slice("/login".length)).get("next")).toBe("/help?v=P16-P17-P18");
    // The sign-in page stores it for the Google path (`safeNext`).
    await waitFor(() => expect(sessionStorage.getItem(SHARE_NEXT_KEY)).toBe("/help?v=P16-P17-P18"));
    fireEvent.click(screen.getByText("google-ok"));
    // Back on the same address, `v` intact; the batch opens, then `v` goes.
    await waitFor(() => expect(playerTitle()).toBe("فيديو P16"));
    expect(screen.getByText("help.player.batchList")).toBeInTheDocument();
    await waitFor(() => expect(screen.getByTestId("location")).toHaveTextContent(/^\/help$/));
    expect(sessionStorage.getItem(SHARE_NEXT_KEY)).toBeNull();
  });
});

describe("«إدارة فيديوهات الشرح»: links", () => {
  let writeText: ReturnType<typeof vi.fn>;
  beforeEach(() => {
    writeText = vi.fn(async () => undefined);
    vi.stubGlobal("navigator", { ...navigator, clipboard: { writeText } });
    adminVideos = [
      adminHv({ code: "P16" }),
      adminHv({ code: "P17" }),
      adminHv({ code: "P18" }),
      adminHv({ code: "P20", status: "hidden" }),
      adminHv({ code: "P21", file_key: null, status: "hidden" }),
      adminHv({ code: "P22", file_present: false }),
    ];
  });

  it("copies one video's link from the site's own origin and says so", async () => {
    signIn("platform_staff");
    renderAt("/admin/help-videos", <HelpVideosAdminPage />);
    fireEvent.click(await screen.findByTestId("help-copy-P17"));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith(`${window.location.origin}/help?v=P17`));
    expect(await screen.findAllByText("help.admin.links.copied")).not.toHaveLength(0);
  });

  it("only a published video with its file can be ticked or copied", async () => {
    signIn("platform_staff");
    renderAt("/admin/help-videos", <HelpVideosAdminPage />);
    await screen.findByTestId("help-pick-P16");
    for (const code of ["P20", "P21", "P22"]) {
      expect(screen.getByTestId(`help-pick-${code}`)).toBeDisabled();
      expect(screen.queryByTestId(`help-copy-${code}`)).toBeNull();
    }
    expect(screen.getByTestId("help-pick-P16")).not.toBeDisabled();
  });

  it("copies the ticked rows in the order ticked, numbered", async () => {
    signIn("platform_staff");
    renderAt("/admin/help-videos", <HelpVideosAdminPage />);
    fireEvent.click(await screen.findByTestId("help-pick-P18"));
    fireEvent.click(screen.getByTestId("help-pick-P16"));
    fireEvent.click(screen.getByTestId("help-pick-P17"));
    expect(screen.getByTestId("help-pick-order-P18")).toHaveTextContent("1");
    expect(screen.getByTestId("help-pick-order-P16")).toHaveTextContent("2");
    expect(screen.getByTestId("help-pick-order-P17")).toHaveTextContent("3");
    expect(screen.getByTestId("help-admin-picked")).toHaveTextContent("P18-P16-P17");
    fireEvent.click(screen.getByTestId("help-copy-picked"));
    await waitFor(() => expect(writeText).toHaveBeenCalledWith(`${window.location.origin}/help?v=P18-P16-P17`));
    // Untick the second: the others close up.
    fireEvent.click(screen.getByTestId("help-pick-P16"));
    expect(screen.getByTestId("help-pick-order-P17")).toHaveTextContent("2");
    expect(screen.queryByTestId("help-pick-order-P16")).toBeNull();
    fireEvent.click(screen.getByTestId("help-copy-picked"));
    await waitFor(() => expect(writeText).toHaveBeenLastCalledWith(`${window.location.origin}/help?v=P18-P17`));
  });

  it("offers the link to copy by hand when the clipboard is refused", async () => {
    writeText.mockRejectedValue(new Error("denied"));
    document.execCommand = vi.fn(() => false);
    signIn("platform_staff");
    renderAt("/admin/help-videos", <HelpVideosAdminPage />);
    fireEvent.click(await screen.findByTestId("help-copy-P16"));
    const field = (await screen.findByTestId("help-copy-P16-manual")) as HTMLInputElement;
    expect(field.value).toBe(`${window.location.origin}/help?v=P16`);
    expect(screen.getByText("help.admin.links.copyFailed")).toBeInTheDocument();
  });
});

describe("«من شاهدت ماذا»", () => {
  const wv = (code: string, audience: "staff" | "supervisor" | "teacher" | "student", rank: number, sort = 10) => ({
    id: `id-${code}`,
    code,
    audience,
    group_key: "start",
    sort_order: sort,
    title_ar: `فيديو ${code}`,
    title_en: `Video ${code}`,
    rank,
  });
  const data: Watchers = {
    videos: [wv("P01", "staff", 4), wv("P02", "staff", 4, 20), wv("S01", "supervisor", 3), wv("T01", "teacher", 2), wv("ST01", "student", 1)],
    people: [
      {
        id: "a1",
        name: "منى الحارثية",
        role: "teacher",
        rank: 2,
        watched: [
          { video_id: "id-T01", watched_at: "2026-12-20T08:00:00Z" },
          { video_id: "id-ST01", watched_at: "2026-12-21T09:30:00.5Z" },
        ],
      },
      { id: "a2", name: "سلمى الكندية", role: "platform_staff", rank: 4, watched: [{ video_id: "id-P02", watched_at: "2026-12-19T10:00:00Z" }] },
      { id: "a3", name: "ريم البلوشية", role: "supervisor", rank: 3, watched: [] },
    ],
  };

  it("counts per set only what she may see, the total and her last date", () => {
    const sets = watchSets(data.videos);
    expect(sets).toEqual(["staff", "supervisor", "teacher", "student"]);
    const t = summarizeWatcher(data.videos, data.people[0]!, sets);
    expect(t.sets).toEqual([
      { audience: "staff", hers: false, watched: 0, total: 0 },
      { audience: "supervisor", hers: false, watched: 0, total: 0 },
      { audience: "teacher", hers: true, watched: 1, total: 1 },
      { audience: "student", hers: true, watched: 1, total: 1 },
    ]);
    expect([t.watched, t.total, t.last]).toEqual([2, 2, "2026-12-21T09:30:00.5Z"]);
    const s = summarizeWatcher(data.videos, data.people[1]!, sets);
    expect([s.watched, s.total, s.sets[0]]).toEqual([1, 5, { audience: "staff", hers: true, watched: 1, total: 2 }]);
    expect(s.items.map((i) => i.video.code)).toEqual(["P01", "P02", "S01", "T01", "ST01"]);
    const r = summarizeWatcher(data.videos, data.people[2]!, sets);
    expect([r.watched, r.total, r.last]).toEqual([0, 3, null]);
  });

  async function openTab() {
    renderAt("/admin/help-videos", <HelpVideosAdminPage />);
    await screen.findByText("help.admin.emptyList");
    fireEvent.mouseDown(screen.getByRole("tab", { name: "help.admin.tabs.watchers" }));
  }

  it("is fetched only when the tab opens; one row per person; a row opens her list", async () => {
    watchers = data;
    signIn("platform_staff");
    renderAt("/admin/help-videos", <HelpVideosAdminPage />);
    await screen.findByText("help.admin.emptyList");
    expect(get.mock.calls.map((c) => c[0])).not.toContain("admin/help-videos/watchers");
    fireEvent.mouseDown(screen.getByRole("tab", { name: "help.admin.tabs.watchers" }));
    expect(await screen.findByTestId("help-watchers")).toBeInTheDocument();
    expect(get.mock.calls.filter((c) => c[0] === "admin/help-videos/watchers")).toHaveLength(1);
    expect(screen.getByText("help.admin.watchers.hint")).toBeInTheDocument();
    const mona = screen.getByTestId("help-watcher-a1");
    expect(mona).toHaveTextContent("منى الحارثية");
    expect(mona).toHaveTextContent("auth.teacher");
    expect(mona).toHaveTextContent('help.admin.watchers.totalOf|{"watched":2,"total":2}');
    expect(screen.getByTestId("help-watcher-a3")).toHaveTextContent("help.admin.watchers.never");
    expect(screen.getByTestId("help-watcher-a2")).toHaveTextContent('help.admin.watchers.totalOf|{"watched":1,"total":5}');

    fireEvent.click(screen.getByTestId("help-watcher-a2"));
    const list = await screen.findByTestId("help-watcher-list");
    const rows = within(list).getAllByRole("listitem");
    expect(rows.map((r) => r.querySelector("code")?.textContent)).toEqual(["P01", "P02", "S01", "T01", "ST01"]);
    expect(rows[1]).toHaveTextContent("help.admin.watchers.watchedOn");
    expect(rows[0]).toHaveTextContent("help.admin.watchers.notYet");
  });

  it("says when there is no one, and offers a retry on an error", async () => {
    signIn("admin");
    await openTab();
    expect(await screen.findByTestId("help-watchers-empty")).toBeInTheDocument();
  });

  it("shows an error with a retry", async () => {
    watchers = "fail";
    signIn("admin");
    await openTab();
    expect(await screen.findByText("help.admin.watchers.loadError")).toBeInTheDocument();
    watchers = data;
    fireEvent.click(screen.getByText("help.player.retry"));
    expect(await screen.findByTestId("help-watchers")).toBeInTheDocument();
  });
});
