// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042: the YouTube player API, loaded once, on the first play only (plan
// D8: nothing is requested from YouTube before she presses play).

export interface YtPlayer {
  destroy(): void;
}

export interface YtPlayerEvents {
  onReady?: () => void;
  onStateChange?: (e: { data: number }) => void;
  onError?: (e: { data: number }) => void;
}

interface YtNamespace {
  Player: new (el: HTMLIFrameElement, opts: { events: Record<string, (e: { data: number }) => void> }) => YtPlayer;
}

declare global {
  interface Window {
    YT?: YtNamespace;
    onYouTubeIframeAPIReady?: () => void;
  }
}

/** `PlayerState.ENDED`. */
export const YT_ENDED = 0;

/** Error codes meaning the video is removed, private or not embeddable. */
export const YT_UNAVAILABLE = new Set([100, 101, 150, 153]);

let loading: Promise<YtNamespace> | null = null;

export function loadYoutubeApi(): Promise<YtNamespace> {
  if (window.YT?.Player) return Promise.resolve(window.YT);
  if (loading) return loading;
  loading = new Promise<YtNamespace>((resolve, reject) => {
    const previous = window.onYouTubeIframeAPIReady;
    window.onYouTubeIframeAPIReady = () => {
      previous?.();
      if (window.YT?.Player) resolve(window.YT);
    };
    const script = document.createElement("script");
    script.src = "https://www.youtube.com/iframe_api";
    script.async = true;
    script.onerror = () => {
      loading = null;
      script.remove();
      reject(new Error("youtube api blocked"));
    };
    document.head.appendChild(script);
  });
  return loading;
}

/** Attach the API to a frame that has `enablejsapi=1`. */
export async function attachPlayer(frame: HTMLIFrameElement, events: YtPlayerEvents): Promise<YtPlayer> {
  const YT = await loadYoutubeApi();
  return new YT.Player(frame, {
    events: {
      onReady: () => events.onReady?.(),
      onStateChange: (e) => events.onStateChange?.(e),
      onError: (e) => events.onError?.(e),
    },
  });
}
