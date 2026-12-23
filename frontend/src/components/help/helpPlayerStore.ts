// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042: which help video plays, opened from the videos page or from a
// screen's «شرح بالفيديو» button. One player for the whole app
// (`HelpVideoPlayerHost` in the root layout), so it opens over the page, a
// tab or a dialog without leaving it.

import { create } from "zustand";
import type { HelpVideo, ScreenMatch } from "../../data/helpVideos";

export interface HelpPlayerState {
  /** The videos offered (the first plays); several when a screen has several. */
  queue: ScreenMatch[];
  index: number;
  /** Opened from a screen (shows «كل فيديوهات الشرح» in a new tab). */
  fromScreen: boolean;
  /**
   * AF-066: opened from a direct link naming several videos (a batch):
   * «شاهدي التالي» goes to the next one in `queue`, and the list is headed
   * «فيديوهات هذه الدفعة». Otherwise the catalogue's next, as before.
   */
  batch: boolean;
  open: (queue: ScreenMatch[], options?: { index?: number; fromScreen?: boolean; batch?: boolean }) => void;
  play: (index: number) => void;
  /** Replace the current entry (next video, or «من البداية»). */
  replace: (video: HelpVideo, start: number) => void;
  close: () => void;
}

export const useHelpPlayer = create<HelpPlayerState>((set) => ({
  queue: [],
  index: 0,
  fromScreen: false,
  batch: false,
  open: (queue, options) =>
    set({ queue, index: options?.index ?? 0, fromScreen: Boolean(options?.fromScreen), batch: Boolean(options?.batch) }),
  play: (index) => set({ index }),
  replace: (video, start) =>
    set((s) => {
      const queue = [...s.queue];
      queue[s.index] = { video, start };
      return { queue };
    }),
  close: () => set({ queue: [], index: 0, fromScreen: false, batch: false }),
}));
