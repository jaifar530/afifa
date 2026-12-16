// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042 (plan 2.4.5): the coverage check of the «شرح بالفيديو» buttons.
// Pure, so it is tested from a fixture.

import { AUDIENCE_RANK, type HelpScreen, type ReachAudience } from "../../data/helpScreens";
import type { AdminHelpVideo } from "../../data/helpVideos";

/** A video that reaches users: published with a video ID. */
export function isLive(v: Pick<AdminHelpVideo, "status" | "file_key" | "file_present">): boolean {
  return v.status === "published" && Boolean(v.file_key) && v.file_present;
}

export interface BareScreen {
  screen: HelpScreen;
  /** The roles that reach it and get no button there. */
  roles: ReachAudience[];
  /** Codes of videos mapped to it that are not live yet (hidden, no file, or the file not on the server). */
  pending: string[];
}

export interface OrphanMapping {
  key: string;
  videos: { id: string; code: string; start: number }[];
}

export interface Coverage {
  bare: BareScreen[];
  orphans: OrphanMapping[];
  /** Videos mapped to no screen. */
  unmapped: AdminHelpVideo[];
  /** Videos mapped to screens that show nothing because the video is hidden or has no ID. */
  notShown: AdminHelpVideo[];
}

/**
 * - Screens with no video, per role that reaches the screen: a role is
 *   covered when a live video at or below her rank explains it.
 * - Mappings to a key that is not in the screens list any more.
 * - Videos mapped to no screen; mapped videos that are not live.
 */
export function coverage(screens: readonly HelpScreen[], videos: readonly AdminHelpVideo[]): Coverage {
  const known = new Set(screens.map((s) => s.key));
  const bare: BareScreen[] = [];
  for (const screen of screens) {
    const mapped = videos.filter((v) => v.screens.some((s) => s.key === screen.key));
    const live = mapped.filter(isLive);
    const roles = screen.roles.filter((role) => !live.some((v) => AUDIENCE_RANK[v.audience] <= AUDIENCE_RANK[role]));
    if (roles.length > 0) {
      bare.push({ screen, roles, pending: mapped.filter((v) => !isLive(v)).map((v) => v.code) });
    }
  }
  const orphanMap = new Map<string, OrphanMapping>();
  for (const v of videos) {
    for (const s of v.screens) {
      if (known.has(s.key)) continue;
      const entry = orphanMap.get(s.key) ?? { key: s.key, videos: [] };
      entry.videos.push({ id: v.id, code: v.code, start: s.start });
      orphanMap.set(s.key, entry);
    }
  }
  return {
    bare,
    orphans: [...orphanMap.values()].sort((a, b) => a.key.localeCompare(b.key)),
    unmapped: videos.filter((v) => v.screens.length === 0),
    notShown: videos.filter((v) => v.screens.length > 0 && !isLive(v)),
  };
}
