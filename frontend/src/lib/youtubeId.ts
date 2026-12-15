// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042: YouTube video IDs and the embedded player's address.
// The same link rules as the server (`help_videos::parse_video_id`).

const ID = /^[A-Za-z0-9_-]{11}$/;

export function isVideoId(s: string): boolean {
  return ID.test(s);
}

/**
 * The 11-character video ID from what an editor pastes: a bare ID, or a
 * watch, share (youtu.be), Shorts, embed or live link. `null` otherwise.
 */
export function parseVideoId(raw: string): string | null {
  const s = raw.trim();
  if (isVideoId(s)) return s;
  let url: URL;
  try {
    url = new URL(/^https?:\/\//i.test(s) ? s : `https://${s}`);
  } catch {
    return null;
  }
  const host = url.hostname.toLowerCase().replace(/^(www|m)\./, "");
  let candidate: string | null | undefined = null;
  if (host === "youtu.be") {
    candidate = url.pathname.split("/")[1];
  } else if (host === "youtube.com" || host === "youtube-nocookie.com" || host === "music.youtube.com") {
    if (url.pathname === "/watch" || url.pathname === "/watch/") {
      candidate = url.searchParams.get("v");
    } else {
      const m = /^\/(shorts|embed|live|v)\/([^/]+)/.exec(url.pathname);
      candidate = m?.[2];
    }
  }
  return candidate && isVideoId(candidate) ? candidate : null;
}

export interface EmbedOptions {
  videoId: string;
  /** Start second (0 = from the beginning). */
  start?: number;
  /** Page language: the player's own buttons (`hl`). */
  language: string;
  /** The running page's origin (`window.location.origin`), for the player API. */
  origin: string;
}

/**
 * The player frame (plan 4.2): YouTube's privacy-enhanced host, Arabic
 * subtitles on from the start, related videos from the same channel only,
 * inline on iPhone, the player API on (end and error events), autoplay (the
 * frame only exists after she pressed play).
 */
export function embedUrl({ videoId, start = 0, language, origin }: EmbedOptions): string {
  const params = new URLSearchParams({
    cc_load_policy: "1",
    cc_lang_pref: "ar",
    hl: (language || "ar").split("-")[0] || "ar",
    rel: "0",
    playsinline: "1",
    enablejsapi: "1",
    origin,
    autoplay: "1",
  });
  if (start > 0) params.set("start", String(Math.floor(start)));
  return `https://www.youtube-nocookie.com/embed/${encodeURIComponent(videoId)}?${params.toString()}`;
}

/** The `watch?v=` page (also for Shorts, so a swipe does not bring other videos). */
export function watchUrl(videoId: string, start = 0): string {
  const t = start > 0 ? `&t=${Math.floor(start)}s` : "";
  return `https://www.youtube.com/watch?v=${encodeURIComponent(videoId)}${t}`;
}
