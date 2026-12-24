// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-066: «من شاهدت ماذا». The server sends the videos (published, file on
// the server) and, per person, her rank and her marks on the videos she may
// see. The counts are made here and only here: per set (the audiences, as on
// the videos page), the total "x من y" and the date of her last video.

import { compareVideos, HELP_AUDIENCES, type HelpAudience, type Watcher, type WatchVideo } from "../../data/helpVideos";

export interface SetCount {
  audience: HelpAudience;
  /** False when the set is above her rank: not hers to see, not counted. */
  hers: boolean;
  watched: number;
  total: number;
}

export interface WatcherItem {
  video: WatchVideo;
  /** When she watched it; null when not yet. */
  watchedAt: string | null;
}

export interface WatcherSummary {
  sets: SetCount[];
  watched: number;
  total: number;
  /** The latest `watched_at`, or null. */
  last: string | null;
  /** Every video she may see, in the videos page's order, by set. */
  items: WatcherItem[];
}

/** The sets present in the catalogue, highest first (staff, supervisor, teacher, student, public). */
export function watchSets(videos: readonly Pick<WatchVideo, "audience">[]): HelpAudience[] {
  const present = new Set(videos.map((v) => v.audience));
  return [...HELP_AUDIENCES].reverse().filter((a) => present.has(a));
}

export function summarizeWatcher(videos: readonly WatchVideo[], person: Watcher, sets = watchSets(videos)): WatcherSummary {
  const when = new Map(person.watched.map((m) => [m.video_id, m.watched_at]));
  const mine = videos.filter((v) => v.rank <= person.rank);
  const items = [...mine].sort(compareVideos).map((video) => ({ video, watchedAt: when.get(video.id) ?? null }));
  const counts = sets.map((audience) => {
    const inSet = items.filter((i) => i.video.audience === audience);
    return {
      audience,
      hers: videos.some((v) => v.audience === audience && v.rank <= person.rank),
      watched: inSet.filter((i) => i.watchedAt).length,
      total: inSet.length,
    };
  });
  let last: string | null = null;
  for (const i of items) if (i.watchedAt && (!last || Date.parse(i.watchedAt) > Date.parse(last))) last = i.watchedAt;
  return {
    sets: counts,
    watched: items.filter((i) => i.watchedAt).length,
    total: items.length,
    last,
    items,
  };
}
