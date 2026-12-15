// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042: help videos for tests. Video IDs are synthetic, never a real video's.

import type { AdminHelpVideo, HelpVideo } from "../data/helpVideos";

export function hv(over: Partial<HelpVideo> & Pick<HelpVideo, "code">): HelpVideo {
  const n = over.code.replace(/\D/g, "").padStart(4, "0");
  return {
    id: `id-${over.code}`,
    audience: "student",
    group_key: "start",
    sort_order: 10,
    start_here: false,
    title_ar: `فيديو ${over.code}`,
    title_en: `Video ${over.code}`,
    summary_ar: null,
    summary_en: null,
    keywords: "",
    provider: "youtube",
    youtube_id: `TESTvid${n}`,
    orientation: "landscape",
    duration_seconds: 88,
    watched: false,
    screens: [],
    ...over,
  };
}

export function adminHv(over: Partial<AdminHelpVideo> & Pick<AdminHelpVideo, "code">): AdminHelpVideo {
  const { watched: _w, ...base } = hv({ code: over.code });
  void _w;
  return {
    ...base,
    status: "published",
    staff_note: null,
    watched_count: 0,
    created_at: "2026-12-15T00:00:00Z",
    updated_at: "2026-12-15T00:00:00Z",
    updated_by_name: null,
    ...over,
  };
}
