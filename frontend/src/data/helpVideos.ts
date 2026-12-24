// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042: help videos («فيديوهات الشرح»).
// `GET /api/help/videos`: the published videos at or below her role, each with
// `watched` and `screens` (the server never sends a row above her rank).
// `GET /api/help/videos/public` signed out. `PUT`/`DELETE
// /api/help/videos/{id}/watched`. The files are on our own server: the player
// asks `GET /api/help/videos/{id}/media` (or `/public/{id}/media`, or the
// editors' `/api/admin/help-videos/{id}/media`) for short-lived signed links
// when it opens. Admin: `/api/admin/help-videos` (list, create, update,
// delete) and `/api/admin/help-videos/import`.

import axios from "axios";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { helpVideoKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";
import { matchesQuery } from "../lib/arabicSearch";
import { useAuthStore } from "../stores/authStore";
import type { Role } from "../types";
import { AUDIENCE_RANK, audienceOfRole, type HelpAudience } from "./helpScreens";

export type { HelpAudience } from "./helpScreens";

/** The task groups, in page order (plan D6). */
export const HELP_GROUPS = [
  "start",
  "series",
  "live",
  "attendance",
  "changes",
  "progress",
  "people",
  "certificates",
  "supervision",
  "setup",
  "support",
] as const;

export type HelpGroup = (typeof HELP_GROUPS)[number];

export const HELP_AUDIENCES: readonly HelpAudience[] = ["public", "student", "teacher", "supervisor", "staff"];

export interface HelpVideoScreen {
  key: string;
  /** Start second (0 = the whole video). */
  start: number;
  order: number;
}

export interface HelpVideo {
  id: string;
  code: string;
  audience: HelpAudience;
  group_key: string;
  sort_order: number;
  start_here: boolean;
  title_ar: string;
  title_en: string | null;
  summary_ar: string | null;
  summary_en: string | null;
  keywords: string;
  orientation: "landscape" | "portrait";
  duration_seconds: number;
  watched: boolean;
  screens: HelpVideoScreen[];
}

export interface AdminHelpVideo extends Omit<HelpVideo, "watched"> {
  provider: "self";
  /** `<SERIES>/<name>`: `<name>.mp4` and `.vtt` in that folder on the server. */
  file_key: string | null;
  /** Whether the video file / its subtitles are on the server now. */
  file_present: boolean;
  captions_present: boolean;
  status: "published" | "hidden";
  staff_note: string | null;
  watched_count: number;
  created_at: string;
  updated_at: string;
  updated_by_name: string | null;
}

/** What the admin form and the import send. */
export interface HelpVideoInput {
  code: string;
  audience: HelpAudience;
  group_key: string;
  sort_order: number;
  start_here: boolean;
  title_ar: string;
  title_en: string | null;
  summary_ar: string | null;
  summary_en: string | null;
  keywords: string;
  file_key: string | null;
  orientation: "landscape" | "portrait";
  duration_seconds: number;
  status: "published" | "hidden";
  staff_note: string | null;
  screens: HelpVideoScreen[];
}

export interface ImportReport {
  created: string[];
  updated: string[];
  unchanged: string[];
  /** Imported hidden: no file key. */
  without_file: string[];
  /** A file key whose video file is not on the server. */
  file_missing: string[];
}

/** Signed links to a video's files, made when the player opens (two hours). */
export interface MediaLinks {
  video: string;
  captions: string | null;
  expires_at: string;
}

/** `<SERIES>/<name>` as the server checks it (no other "/", no dots). */
export const FILE_KEY_RE = /^[A-Z]{1,3}\/[A-Za-z0-9][A-Za-z0-9_-]{0,119}$/;

/** The file key an editor typed: trimmed, "\\" as "/", without ".mp4"; null if not valid. */
export function parseFileKey(raw: string): string | null {
  const s = raw.trim().replace(/\\/g, "/").replace(/\.mp4$/, "");
  return FILE_KEY_RE.test(s) ? s : null;
}

/** Where the player gets its links: hers, the public ones, or the editors' preview. */
export type MediaSource = "user" | "public" | "admin";

export async function fetchMediaLinks(id: string, source: MediaSource): Promise<MediaLinks> {
  const path =
    source === "admin"
      ? `admin/help-videos/${encodeURIComponent(id)}/media`
      : source === "public"
        ? `help/videos/public/${encodeURIComponent(id)}/media`
        : `help/videos/${encodeURIComponent(id)}/media`;
  const { data } = await api.get<MediaLinks>(path);
  if (!data || typeof data.video !== "string") throw new Error("no media links");
  return data;
}

const isArabic = (language: string | undefined) => (language ?? "ar").toLowerCase().startsWith("ar");

export function videoTitle(v: Pick<HelpVideo, "title_ar" | "title_en">, language: string | undefined): string {
  return isArabic(language) ? v.title_ar : v.title_en?.trim() || v.title_ar;
}

export function videoSummary(v: Pick<HelpVideo, "summary_ar" | "summary_en">, language: string | undefined): string {
  return (isArabic(language) ? v.summary_ar : v.summary_en?.trim() || v.summary_ar) ?? "";
}

/** `m:ss`, in Arabic-Indic digits in Arabic («١:٢٨»). */
export function formatDuration(seconds: number, language: string | undefined): string {
  const s = Math.max(0, Math.floor(seconds));
  const text = `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}`;
  return isArabic(language) ? text.replace(/[0-9]/g, (d) => String.fromCharCode(0x0660 + Number(d))) : text;
}

/** «m:ss» → seconds; null when it is not minutes:seconds or plain seconds. */
export function parseDuration(text: string): number | null {
  const t = text.trim().replace(/[٠-٩]/g, (d) => String(d.charCodeAt(0) - 0x0660));
  const m = /^(\d{1,3}):([0-5]\d)$/.exec(t);
  if (m) return Number(m[1]) * 60 + Number(m[2]);
  return /^\d{1,5}$/.test(t) ? Number(t) : null;
}

/** Series order: audience from her own down, then group order, order, code. */
export function compareVideos(a: Pick<HelpVideo, "audience" | "group_key" | "sort_order" | "code">, b: typeof a): number {
  const ga = HELP_GROUPS.indexOf(a.group_key as HelpGroup);
  const gb = HELP_GROUPS.indexOf(b.group_key as HelpGroup);
  return (
    AUDIENCE_RANK[b.audience] - AUDIENCE_RANK[a.audience] ||
    (ga < 0 ? 99 : ga) - (gb < 0 ? 99 : gb) ||
    a.sort_order - b.sort_order ||
    a.code.localeCompare(b.code)
  );
}

/** The audiences present in her list, her own first, then lower ranks. */
export function audienceTabs(videos: readonly Pick<HelpVideo, "audience">[]): HelpAudience[] {
  const present = new Set(videos.map((v) => v.audience));
  return [...HELP_AUDIENCES].reverse().filter((a) => present.has(a));
}

/** The groups of one audience, in page order; empty groups left out. */
export function groupVideos<T extends HelpVideo>(videos: readonly T[]): { group: string; items: T[] }[] {
  const keys = [...HELP_GROUPS, ...new Set(videos.map((v) => v.group_key).filter((g) => !HELP_GROUPS.includes(g as HelpGroup)))];
  return keys
    .map((group) => ({ group, items: videos.filter((v) => v.group_key === group).sort(compareVideos) }))
    .filter((g) => g.items.length > 0);
}

/** Title, keywords and summary, Arabic and English, against the query. */
export function searchVideos<T extends HelpVideo>(videos: readonly T[], query: string): T[] {
  if (!query.trim()) return [...videos];
  return videos
    .filter((v) =>
      matchesQuery([v.title_ar, v.title_en, v.keywords, v.summary_ar, v.summary_en, v.code].filter(Boolean).join(" "), query),
    )
    .sort(compareVideos);
}

/** The next video after this one: same group and audience, by order. */
export function nextVideo<T extends HelpVideo>(videos: readonly T[], current: T): T | null {
  const same = videos.filter((v) => v.group_key === current.group_key && v.audience === current.audience).sort(compareVideos);
  const i = same.findIndex((v) => v.id === current.id);
  return i >= 0 && i + 1 < same.length ? same[i + 1]! : null;
}

/** AF-066: at most this many codes in one link (`/help?v=…`). */
export const MAX_LINK_CODES = 60;

const LINK_CODE_RE = /^[A-Z]{1,3}\d{2,3}$/;

/**
 * AF-066: the codes of a direct link's `v` (`P16-P17-P18`), upper-cased, in
 * the order given. Blanks, repeats and malformed parts are dropped; at most
 * {@link MAX_LINK_CODES}. Nothing else of the address is kept.
 */
export function parseVideoLink(raw: string | null | undefined): string[] {
  if (!raw) return [];
  const out: string[] = [];
  for (const part of raw.split("-")) {
    if (out.length >= MAX_LINK_CODES) break;
    const code = part.trim().toUpperCase();
    if (LINK_CODE_RE.test(code) && !out.includes(code)) out.push(code);
  }
  return out;
}

/**
 * AF-066: the videos of a link she may see, in the link's order (her list
 * from the server holds nothing above her rank, nothing hidden), and
 * whether some code was not among them. Which case it was is not said.
 */
export function linkedVideos<T extends HelpVideo>(videos: readonly T[], codes: readonly string[]): { found: T[]; missing: boolean } {
  const found: T[] = [];
  for (const code of codes) {
    const v = videos.find((x) => x.code.toUpperCase() === code);
    if (v) found.push(v);
  }
  return { found, missing: found.length < codes.length };
}

/** AF-066: the direct link to these videos on this site, in this order. */
export function helpVideoLink(origin: string, codes: readonly string[]): string {
  return `${origin.replace(/\/+$/, "")}/help?v=${codes.join("-")}`;
}

/** AF-066: whether a link to this row works for anyone (published, its file on the server). */
export function isLinkable(v: Pick<AdminHelpVideo, "status" | "file_key" | "file_present">): boolean {
  return v.status === "published" && Boolean(v.file_key) && v.file_present;
}

export interface ScreenMatch<T extends HelpVideo = HelpVideo> {
  video: T;
  start: number;
  /** The editors' preview (hidden rows too). */
  preview?: boolean;
}

/**
 * The videos that explain `screenKey` for her (plan 2.4.3): her own role's
 * videos first, then the mapping's order, then the series order. Built only
 * from what the server sent her, so a video above her rank never appears.
 */
export function videosForScreen<T extends HelpVideo>(videos: readonly T[], screenKey: string, role: Role | null): ScreenMatch<T>[] {
  const own = role ? audienceOfRole(role) : null;
  const out: (ScreenMatch<T> & { order: number })[] = [];
  for (const video of videos) {
    const s = video.screens.find((x) => x.key === screenKey);
    if (s) out.push({ video, start: s.start, order: s.order });
  }
  return out
    .sort(
      (a, b) =>
        Number(b.video.audience === own) - Number(a.video.audience === own) ||
        a.order - b.order ||
        compareVideos(a.video, b.video),
    )
    .map(({ video, start }) => ({ video, start }));
}

/** A row the page can use (anything else in the answer is ignored). */
export function isHelpVideo(x: unknown): x is HelpVideo {
  const v = x as Partial<HelpVideo> | null;
  return (
    !!v &&
    typeof v.id === "string" &&
    typeof v.code === "string" &&
    typeof v.duration_seconds === "number" &&
    typeof v.title_ar === "string" &&
    Array.isArray(v.screens)
  );
}

/** Hers when signed in; the `public` ones when signed out. Fetched once and kept. */
export function useHelpVideos() {
  const signedIn = useAuthStore((s) => Boolean(s.user));
  return useQuery({
    queryKey: signedIn ? helpVideoKeys.mine() : helpVideoKeys.publicList(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<HelpVideo[]>(signedIn ? "help/videos" : "help/videos/public", { signal });
      return Array.isArray(data) ? data.filter(isHelpVideo) : [];
    },
    staleTime: 10 * 60_000,
    retry: 1,
  });
}

export function useSetWatched() {
  return useApiMutation<void, { id: string; watched: boolean }>({
    mutationFn: async ({ id, watched }) => {
      if (watched) await api.put(`help/videos/${encodeURIComponent(id)}/watched`);
      else await api.delete(`help/videos/${encodeURIComponent(id)}/watched`);
    },
    invalidates: [helpVideoKeys.mine()],
  });
}

export function useAdminHelpVideos() {
  return useQuery({
    queryKey: helpVideoKeys.admin(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<AdminHelpVideo[]>("admin/help-videos", { signal });
      return Array.isArray(data) ? data : [];
    },
  });
}

/** AF-066: a video of «من شاهدت ماذا» (published, its file on the server). */
export interface WatchVideo {
  id: string;
  code: string;
  audience: HelpAudience;
  group_key: string;
  sort_order: number;
  title_ar: string;
  title_en: string | null;
  /** Its audience's rank (`public` 0 … `staff` 4). */
  rank: number;
}

/** AF-066: one person: she may see the videos of `rank` and below; `watched` holds only those. */
export interface Watcher {
  id: string;
  name: string;
  role: Role;
  rank: number;
  watched: { video_id: string; watched_at: string }[];
}

export interface Watchers {
  videos: WatchVideo[];
  people: Watcher[];
}

/** AF-066: `GET /api/admin/help-videos/watchers`; fetched when the tab opens. */
export function useHelpVideoWatchers() {
  return useQuery({
    queryKey: helpVideoKeys.watchers(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<Watchers>("admin/help-videos/watchers", { signal });
      return {
        videos: Array.isArray(data?.videos) ? data.videos : [],
        people: Array.isArray(data?.people) ? data.people : [],
      } satisfies Watchers;
    },
  });
}

type Callbacks<T> = {
  onSuccess?: (value: T) => void;
  onError?: (message: string, err: unknown) => void;
};

export function useSaveHelpVideo({ onSuccess, onError }: Callbacks<AdminHelpVideo> = {}) {
  return useApiMutation<AdminHelpVideo, { id: string | null; input: HelpVideoInput }>({
    mutationFn: async ({ id, input }) => {
      const { data } = id
        ? await api.put<AdminHelpVideo>(`admin/help-videos/${encodeURIComponent(id)}`, input)
        : await api.post<AdminHelpVideo>("admin/help-videos", input);
      return data;
    },
    invalidates: [helpVideoKeys.all],
    onSuccess: (row) => onSuccess?.(row),
    onError: (message, err) => onError?.(message, err),
  });
}

export function useDeleteHelpVideo({ onSuccess, onError }: Callbacks<string> = {}) {
  return useApiMutation<string, string>({
    mutationFn: async (id) => {
      await api.delete(`admin/help-videos/${encodeURIComponent(id)}`);
      return id;
    },
    invalidates: [helpVideoKeys.all],
    onSuccess: (id) => onSuccess?.(id),
    onError: (message, err) => onError?.(message, err),
  });
}

export function useImportHelpVideos({ onSuccess, onError }: Callbacks<ImportReport> = {}) {
  return useApiMutation<ImportReport, unknown>({
    mutationFn: async (body) => {
      const { data } = await api.post<ImportReport>("admin/help-videos/import", body);
      return data;
    },
    invalidates: [helpVideoKeys.all],
    onSuccess: (r) => onSuccess?.(r),
    onError: (message, err) => onError?.(message, err),
  });
}

const ERROR_CODES = new Set([
  "invalid_code",
  "invalid_audience",
  "invalid_group",
  "invalid_title",
  "invalid_text",
  "invalid_file_key",
  "invalid_orientation",
  "invalid_duration",
  "invalid_status",
  "invalid_order",
  "invalid_screen",
  "invalid_start",
  "duplicate_screen",
  "too_many_screens",
  "published_requires_file",
  "duplicate_code",
  "public_requires_admin",
  "invalid_import",
]);

/** `{key, code}` for an admin API error: `help.admin.errors.<code>` and, for the import, the refused entry. */
export function helpVideoError(err: unknown): { key: string; entry: string | null } | null {
  if (!axios.isAxiosError(err)) return null;
  const data = err.response?.data as { error?: unknown; code?: unknown } | undefined;
  const code = data?.error;
  if (typeof code === "string" && ERROR_CODES.has(code)) {
    return { key: `help.admin.errors.${code}`, entry: typeof data?.code === "string" ? data.code : null };
  }
  if (err.response?.status === 404) return { key: "help.admin.errors.not_found", entry: null };
  return null;
}
