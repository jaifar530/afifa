// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042 (plan 3.2): `/admin/help-videos`, the catalogue of help videos
// (`operations_settings`: مدير النظام and مشرفة المنصة). Two tabs:
// «الفيديوهات» (list, form, import, preview) and «تغطية الصفحات». The videos
// are files on our own server, named by a file key (`ST/AF-033-ST05-join`).
// A video without a key («بلا ملف») or whose file is not on the server
// («الملف غير موجود») is hidden from users.
// Setting a video `public` is the super admin's (`app_settings`).
// AF-066: «نسخ الرابط» on each row and tick boxes for one link to several
// (`/help?v=P16-P17`, in the order ticked, numbered); only a published
// video whose file is on the server can be linked. A third tab,
// «من شاهدت ماذا».

import { useMemo, useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";
import { Pencil, Play, Plus, Trash2, Upload, X } from "lucide-react";
import { PageShell } from "../../components/layout/PageShell";
import { Button } from "../../components/ui/Button";
import { Modal } from "../../components/ui/Modal";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "../../components/ui/tabs";
import { useHelpPlayer } from "../../components/help/helpPlayerStore";
import { HELP_SCREENS, helpScreenName } from "../../data/helpScreens";
import {
  formatDuration,
  HELP_AUDIENCES,
  HELP_GROUPS,
  helpVideoError,
  helpVideoLink,
  isLinkable,
  MAX_LINK_CODES,
  parseDuration,
  parseFileKey,
  useAdminHelpVideos,
  useDeleteHelpVideo,
  useImportHelpVideos,
  useSaveHelpVideo,
  videoTitle,
  type AdminHelpVideo,
  type HelpAudience,
  type HelpVideoInput,
  type ImportReport,
} from "../../data/helpVideos";
import { can } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";
import { HelpCoverageTab } from "./HelpCoverageTab";
import { CopyLinkButton } from "./CopyLinkButton";
import { WhoWatchedTab } from "./WhoWatchedTab";

const field =
  "h-11 w-full rounded-lg border border-[var(--input)] bg-[var(--color-surface)] px-3 text-sm outline-none focus-visible:ring-2 focus-visible:ring-[var(--ring)]";

interface ScreenRow {
  key: string;
  start: string;
  order: string;
}

interface FormState {
  code: string;
  title_ar: string;
  title_en: string;
  summary_ar: string;
  summary_en: string;
  fileKey: string;
  audience: HelpAudience;
  group_key: string;
  sort_order: string;
  start_here: boolean;
  orientation: "landscape" | "portrait";
  duration: string;
  keywords: string;
  status: "published" | "hidden";
  staff_note: string;
  screens: ScreenRow[];
}

function toForm(v: AdminHelpVideo | null): FormState {
  return {
    code: v?.code ?? "",
    title_ar: v?.title_ar ?? "",
    title_en: v?.title_en ?? "",
    summary_ar: v?.summary_ar ?? "",
    summary_en: v?.summary_en ?? "",
    fileKey: v?.file_key ?? "",
    audience: v?.audience ?? "student",
    group_key: v?.group_key ?? "start",
    sort_order: String(v?.sort_order ?? 10),
    start_here: v?.start_here ?? false,
    orientation: v?.orientation ?? "landscape",
    duration: v ? formatDuration(v.duration_seconds, "en") : "",
    keywords: v?.keywords ?? "",
    status: v?.status ?? "hidden",
    staff_note: v?.staff_note ?? "",
    screens: (v?.screens ?? []).map((s) => ({ key: s.key, start: formatDuration(s.start, "en"), order: String(s.order) })),
  };
}

/** The form's values as the API takes them, or the `help.admin.form.*` error key of the first bad field. */
export function formToInput(f: FormState): { input: HelpVideoInput } | { error: string } {
  const duration = parseDuration(f.duration);
  if (!/^[A-Z]{1,3}\d{2,3}$/.test(f.code.trim())) return { error: "help.admin.errors.invalid_code" };
  if (f.title_ar.trim().length < 2) return { error: "help.admin.errors.invalid_title" };
  if (!duration || duration < 1) return { error: "help.admin.errors.invalid_duration" };
  const fileKey = f.fileKey.trim() ? parseFileKey(f.fileKey) : null;
  if (f.fileKey.trim() && !fileKey) return { error: "help.admin.errors.invalid_file_key" };
  if (f.status === "published" && !fileKey) return { error: "help.admin.errors.published_requires_file" };
  const screens = [];
  const seen = new Set<string>();
  for (const [i, row] of f.screens.entries()) {
    if (!row.key) return { error: "help.admin.errors.invalid_screen" };
    if (seen.has(row.key)) return { error: "help.admin.errors.duplicate_screen" };
    seen.add(row.key);
    const start = row.start.trim() ? parseDuration(row.start) : 0;
    if (start === null || start < 0 || start >= duration) return { error: "help.admin.errors.invalid_start" };
    const order = row.order.trim() ? Number(row.order) : (i + 1) * 10;
    if (!Number.isInteger(order)) return { error: "help.admin.errors.invalid_order" };
    screens.push({ key: row.key, start, order });
  }
  const order = Number(f.sort_order || "0");
  if (!Number.isInteger(order)) return { error: "help.admin.errors.invalid_order" };
  const opt = (s: string) => (s.trim() ? s.trim() : null);
  return {
    input: {
      code: f.code.trim(),
      audience: f.audience,
      group_key: f.group_key,
      sort_order: order,
      start_here: f.start_here,
      title_ar: f.title_ar.trim(),
      title_en: opt(f.title_en),
      summary_ar: opt(f.summary_ar),
      summary_en: opt(f.summary_en),
      keywords: f.keywords.trim(),
      file_key: fileKey,
      orientation: f.orientation,
      duration_seconds: duration,
      status: f.status,
      staff_note: opt(f.staff_note),
      screens,
    },
  };
}

function StatusBadge({ v }: { v: Pick<AdminHelpVideo, "status" | "file_key" | "file_present"> }) {
  const { t } = useTranslation();
  if (!v.file_key) {
    return <span className="rounded-full bg-amber-50 px-2 py-0.5 text-xs font-medium text-amber-800">{t("help.admin.status.noFile")}</span>;
  }
  if (!v.file_present) {
    return <span className="rounded-full bg-red-50 px-2 py-0.5 text-xs font-medium text-red-800">{t("help.admin.status.fileMissing")}</span>;
  }
  if (v.status === "hidden") {
    return <span className="rounded-full bg-gray-100 px-2 py-0.5 text-xs font-medium text-gray-700">{t("help.admin.status.hidden")}</span>;
  }
  return <span className="rounded-full bg-[#E8F5E9] px-2 py-0.5 text-xs font-medium text-[#1B5E20]">{t("help.admin.status.published")}</span>;
}

function VideoForm({ video, onClose }: { video: AdminHelpVideo | null; onClose: () => void }) {
  const { t, i18n } = useTranslation();
  const user = useAuthStore((s) => s.user);
  const superAdmin = can(user, "app_settings");
  const [f, setF] = useState<FormState>(() => toForm(video));
  const [error, setError] = useState<string | null>(null);
  const openPlayer = useHelpPlayer((s) => s.open);
  const save = useSaveHelpVideo({
    onSuccess: () => onClose(),
    onError: (message, err) => {
      const e = helpVideoError(err);
      setError(e ? t(e.key) : message);
    },
  });
  const del = useDeleteHelpVideo({
    onSuccess: () => onClose(),
    onError: (message, err) => {
      const e = helpVideoError(err);
      setError(e ? t(e.key) : message);
    },
  });
  const set = <K extends keyof FormState>(k: K, v: FormState[K]) => setF((s) => ({ ...s, [k]: v }));
  const setRow = (i: number, patch: Partial<ScreenRow>) =>
    setF((s) => ({ ...s, screens: s.screens.map((r, j) => (j === i ? { ...r, ...patch } : r)) }));
  // A stored key no longer in the list stays selectable (shown as an orphan).
  const screenOptions = useMemo(() => {
    const keys = HELP_SCREENS.map((s) => s.key);
    for (const r of f.screens) if (r.key && !keys.includes(r.key)) keys.push(r.key);
    return keys;
  }, [f.screens]);
  const publicLocked = !superAdmin && (video?.audience === "public" || f.audience === "public");

  // The file the server has for the saved row (hidden ones too).
  function preview(start: number) {
    if (!video?.file_present || parseFileKey(f.fileKey) !== video.file_key) {
      setError(t("help.admin.errors.preview_needs_file"));
      return;
    }
    openPlayer([
      {
        start,
        preview: true,
        video: {
          id: video.id,
          code: f.code,
          audience: f.audience,
          group_key: f.group_key,
          sort_order: 0,
          start_here: false,
          title_ar: f.title_ar,
          title_en: f.title_en || null,
          summary_ar: f.summary_ar || null,
          summary_en: f.summary_en || null,
          keywords: "",
          orientation: f.orientation,
          duration_seconds: parseDuration(f.duration) ?? 1,
          watched: false,
          screens: [],
        },
      },
    ]);
  }

  function submit(e: FormEvent) {
    e.preventDefault();
    setError(null);
    const r = formToInput(f);
    if ("error" in r) {
      setError(t(r.error));
      return;
    }
    save.mutate({ id: video?.id ?? null, input: r.input });
  }

  const label = "mb-1 block text-sm font-medium text-[var(--color-text)]";
  return (
    <form onSubmit={submit} className="space-y-4" noValidate>
      {publicLocked ? (
        <p className="rounded-lg bg-amber-50 p-3 text-sm text-amber-900">{t("help.admin.errors.public_requires_admin")}</p>
      ) : null}
      <div className="grid gap-3 sm:grid-cols-3">
        <label className="block">
          <span className={label}>{t("help.admin.form.code")}</span>
          <input className={field} dir="ltr" value={f.code} onChange={(e) => set("code", e.target.value.toUpperCase())} required />
        </label>
        <label className="block">
          <span className={label}>{t("help.admin.form.audience")}</span>
          <select className={field} value={f.audience} onChange={(e) => set("audience", e.target.value as HelpAudience)}>
            {HELP_AUDIENCES.map((a) => (
              <option key={a} value={a} disabled={a === "public" && !superAdmin}>
                {t(`help.audience.${a}`)}
              </option>
            ))}
          </select>
        </label>
        <label className="block">
          <span className={label}>{t("help.admin.form.group")}</span>
          <select className={field} value={f.group_key} onChange={(e) => set("group_key", e.target.value)}>
            {HELP_GROUPS.map((g) => (
              <option key={g} value={g}>
                {t(`help.groups.${g}`)}
              </option>
            ))}
          </select>
        </label>
      </div>
      <label className="block">
        <span className={label}>{t("help.admin.form.titleAr")}</span>
        <input className={field} dir="rtl" value={f.title_ar} onChange={(e) => set("title_ar", e.target.value)} required />
      </label>
      <label className="block">
        <span className={label}>{t("help.admin.form.titleEn")}</span>
        <input className={field} dir="ltr" value={f.title_en} onChange={(e) => set("title_en", e.target.value)} />
      </label>
      <label className="block">
        <span className={label}>{t("help.admin.form.summaryAr")}</span>
        <textarea className={`${field} h-20 py-2`} dir="rtl" value={f.summary_ar} onChange={(e) => set("summary_ar", e.target.value)} />
      </label>
      <label className="block">
        <span className={label}>{t("help.admin.form.summaryEn")}</span>
        <textarea className={`${field} h-20 py-2`} dir="ltr" value={f.summary_en} onChange={(e) => set("summary_en", e.target.value)} />
      </label>
      <label className="block">
        <span className={label}>{t("help.admin.form.fileKey")}</span>
        <div className="flex gap-2">
          <input className={field} dir="ltr" value={f.fileKey} onChange={(e) => set("fileKey", e.target.value)} placeholder="ST/AF-033-ST05-join" />
          <Button type="button" variant="outline" onClick={() => preview(0)}>
            <Play className="h-4 w-4" aria-hidden />
            {t("help.admin.form.preview")}
          </Button>
        </div>
        <span className="mt-1 block text-xs text-[var(--color-text-muted)]">{t("help.admin.form.fileKeyHint")}</span>
        {video?.file_key ? (
          <span className={`mt-1 block text-xs ${video.file_present ? "text-[#2E7D32]" : "text-red-700"}`} data-testid="help-file-state">
            {video.file_present
              ? video.captions_present
                ? t("help.admin.form.fileOnServer")
                : t("help.admin.form.fileOnServerNoCaptions")
              : t("help.admin.form.fileNotOnServer")}
          </span>
        ) : null}
      </label>
      <div className="grid gap-3 sm:grid-cols-4">
        <label className="block">
          <span className={label}>{t("help.admin.form.order")}</span>
          <input className={field} dir="ltr" inputMode="numeric" value={f.sort_order} onChange={(e) => set("sort_order", e.target.value)} />
        </label>
        <label className="block">
          <span className={label}>{t("help.admin.form.duration")}</span>
          <input className={field} dir="ltr" value={f.duration} onChange={(e) => set("duration", e.target.value)} placeholder="1:28" />
        </label>
        <label className="block">
          <span className={label}>{t("help.admin.form.orientation")}</span>
          <select className={field} value={f.orientation} onChange={(e) => set("orientation", e.target.value as FormState["orientation"])}>
            <option value="landscape">{t("help.admin.form.landscape")}</option>
            <option value="portrait">{t("help.admin.form.portrait")}</option>
          </select>
        </label>
        <label className="block">
          <span className={label}>{t("help.admin.form.status")}</span>
          <select className={field} value={f.status} onChange={(e) => set("status", e.target.value as FormState["status"])}>
            <option value="published">{t("help.admin.status.published")}</option>
            <option value="hidden">{t("help.admin.status.hidden")}</option>
          </select>
        </label>
      </div>
      <label className="inline-flex min-h-11 items-center gap-2 text-sm">
        <input type="checkbox" className="h-4 w-4" checked={f.start_here} onChange={(e) => set("start_here", e.target.checked)} />
        {t("help.admin.form.startHere")}
      </label>
      <label className="block">
        <span className={label}>{t("help.admin.form.keywords")}</span>
        <input className={field} value={f.keywords} onChange={(e) => set("keywords", e.target.value)} />
      </label>

      <fieldset className="space-y-2 rounded-xl border border-[var(--border)] p-3">
        <legend className="px-1 text-sm font-semibold">{t("help.admin.form.screens")}</legend>
        {f.screens.map((row, i) => {
          const orphan = row.key !== "" && !HELP_SCREENS.some((s) => s.key === row.key);
          return (
            <div key={i} className="grid grid-cols-[1fr_5rem_4rem_auto_auto] items-center gap-2">
              <select
                className={`${field} ${orphan ? "border-red-400 text-red-700" : ""}`}
                value={row.key}
                onChange={(e) => setRow(i, { key: e.target.value })}
                aria-label={t("help.admin.form.screen")}
              >
                <option value="">—</option>
                {screenOptions.map((k) => (
                  <option key={k} value={k}>
                    {helpScreenName(k, i18n.language)}
                    {HELP_SCREENS.some((s) => s.key === k) ? "" : ` (${t("help.admin.coverage.orphanTag")})`}
                  </option>
                ))}
              </select>
              <input className={field} dir="ltr" value={row.start} onChange={(e) => setRow(i, { start: e.target.value })} aria-label={t("help.admin.form.start")} placeholder="0:00" />
              <input className={field} dir="ltr" inputMode="numeric" value={row.order} onChange={(e) => setRow(i, { order: e.target.value })} aria-label={t("help.admin.form.order")} />
              <Button type="button" variant="ghost" size="icon-sm" aria-label={t("help.admin.form.preview")} onClick={() => preview(parseDuration(row.start) ?? 0)}>
                <Play className="h-4 w-4" aria-hidden />
              </Button>
              <Button
                type="button"
                variant="ghost"
                size="icon-sm"
                aria-label={t("help.admin.form.removeScreen")}
                onClick={() => setF((s) => ({ ...s, screens: s.screens.filter((_, j) => j !== i) }))}
              >
                <Trash2 className="h-4 w-4" aria-hidden />
              </Button>
            </div>
          );
        })}
        <Button
          type="button"
          variant="outline"
          size="sm"
          onClick={() => setF((s) => ({ ...s, screens: [...s.screens, { key: "", start: "0:00", order: String((s.screens.length + 1) * 10) }] }))}
        >
          <Plus className="h-4 w-4" aria-hidden />
          {t("help.admin.form.addScreen")}
        </Button>
      </fieldset>

      <label className="block">
        <span className={label}>{t("help.admin.form.staffNote")}</span>
        <input className={field} value={f.staff_note} onChange={(e) => set("staff_note", e.target.value)} />
      </label>

      {error ? (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      ) : null}
      <div className="flex flex-wrap items-center gap-2">
        <Button type="submit" disabled={save.isPending || publicLocked}>
          {t("common.save")}
        </Button>
        <Button type="button" variant="outline" onClick={onClose}>
          {t("common.cancel")}
        </Button>
        {video ? (
          <Button
            type="button"
            variant="destructive"
            className="ms-auto"
            disabled={del.isPending || publicLocked}
            onClick={() => {
              if (window.confirm(t("help.admin.confirmDelete", { code: video.code }))) del.mutate(video.id);
            }}
          >
            <Trash2 className="h-4 w-4" aria-hidden />
            {t("common.delete")}
          </Button>
        ) : null}
      </div>
    </form>
  );
}

function ImportForm({ onClose }: { onClose: () => void }) {
  const { t } = useTranslation();
  const [text, setText] = useState("");
  const [error, setError] = useState<string | null>(null);
  const [report, setReport] = useState<ImportReport | null>(null);
  const imp = useImportHelpVideos({
    onSuccess: setReport,
    onError: (message, err) => {
      const e = helpVideoError(err);
      setError(e ? `${t(e.key)}${e.entry ? ` (${e.entry})` : ""}` : message);
    },
  });
  function run() {
    setError(null);
    setReport(null);
    let body: unknown;
    try {
      body = JSON.parse(text);
    } catch {
      setError(t("help.admin.import.badJson"));
      return;
    }
    imp.mutate(body);
  }
  return (
    <div className="space-y-3">
      <p className="text-sm text-[var(--color-text-muted)]">{t("help.admin.import.hint")}</p>
      <input
        type="file"
        accept="application/json,.json"
        className="block text-sm"
        onChange={async (e) => {
          const file = e.target.files?.[0];
          if (file) setText(await file.text());
        }}
      />
      <textarea className={`${field} h-48 py-2 font-mono text-xs`} dir="ltr" value={text} onChange={(e) => setText(e.target.value)} aria-label={t("help.admin.import.paste")} />
      {error ? (
        <p role="alert" className="text-sm text-red-700">
          {error}
        </p>
      ) : null}
      {report ? (
        <div className="space-y-1 rounded-lg bg-[var(--color-primary-tint)] p-3 text-sm" role="status">
          {t("help.admin.import.done", {
            created: report.created.length,
            updated: report.updated.length,
            unchanged: report.unchanged.length,
            noFile: report.without_file.length,
            missing: report.file_missing.length,
          })}
          {report.file_missing.length > 0 ? (
            <p className="text-xs text-red-800" dir="ltr">
              {report.file_missing.join(" · ")}
            </p>
          ) : null}
        </div>
      ) : null}
      <div className="flex gap-2">
        <Button type="button" onClick={run} disabled={imp.isPending || !text.trim()}>
          <Upload className="h-4 w-4" aria-hidden />
          {t("help.admin.import.run")}
        </Button>
        <Button type="button" variant="outline" onClick={onClose}>
          {t("common.close")}
        </Button>
      </div>
    </div>
  );
}

export function HelpVideosAdminPage() {
  const { t, i18n } = useTranslation();
  const lang = i18n.language;
  const { data: videos = [], isLoading } = useAdminHelpVideos();
  const [editing, setEditing] = useState<AdminHelpVideo | "new" | null>(null);
  const [importing, setImporting] = useState(false);
  const noFile = videos.filter((v) => !v.file_key).length;
  const missing = videos.filter((v) => v.file_key && !v.file_present).length;
  const published = videos.filter((v) => v.status === "published" && v.file_key && v.file_present).length;
  // AF-066: the ticked rows, in the order she ticked them.
  const [picked, setPicked] = useState<string[]>([]);
  const pickedVideos = useMemo(
    () => picked.map((id) => videos.find((v) => v.id === id)).filter((v): v is AdminHelpVideo => Boolean(v && isLinkable(v))),
    [picked, videos],
  );
  const origin = window.location.origin;
  const full = pickedVideos.length >= MAX_LINK_CODES;
  function toggle(id: string) {
    setPicked((p) => (p.includes(id) ? p.filter((x) => x !== id) : [...p, id]));
  }

  return (
    <PageShell
      title={t("help.admin.title")}
      description={t("help.admin.description")}
      helpScreen="admin-help-videos"
      actions={
        <>
          <Button type="button" variant="outline" onClick={() => setImporting(true)}>
            <Upload className="h-4 w-4" aria-hidden />
            {t("help.admin.import.open")}
          </Button>
          <Button type="button" onClick={() => setEditing("new")}>
            <Plus className="h-4 w-4" aria-hidden />
            {t("help.admin.add")}
          </Button>
        </>
      }
    >
      <p className="text-sm text-[var(--color-text-muted)]">
        {t("help.admin.counts", { total: videos.length, published, missing, noFile })}
      </p>
      <Tabs defaultValue="videos">
        <TabsList>
          <TabsTrigger value="videos">{t("help.admin.tabs.videos")}</TabsTrigger>
          <TabsTrigger value="coverage">{t("help.admin.tabs.coverage")}</TabsTrigger>
          <TabsTrigger value="watchers">{t("help.admin.tabs.watchers")}</TabsTrigger>
        </TabsList>
        <TabsContent value="videos" className="mt-4">
          {isLoading ? (
            <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
          ) : videos.length === 0 ? (
            <p className="text-sm text-[var(--color-text-muted)]">{t("help.admin.emptyList")}</p>
          ) : (
            <>
              {pickedVideos.length > 0 ? (
                // Fixed at the bottom (the app's <main> scrolls nothing, so `sticky` would not
                // hold): always in reach while she ticks; on a computer beside the menu, not over it.
                <div
                  className="fixed bottom-3 end-3 start-3 z-30 flex flex-wrap items-center gap-2 rounded-xl border border-[var(--color-primary-light)] bg-[var(--color-surface)] px-3 py-2 text-sm shadow-lg md:start-auto md:end-6 md:w-[min(44rem,calc(100vw-19rem))]"
                  data-testid="help-admin-picked"
                >
                  <span className="min-w-0 flex-1 basis-48">
                    <span className="block font-medium">{t("help.admin.links.picked", { count: pickedVideos.length })}</span>
                    <span className="block text-xs text-[var(--color-text-muted)]">
                      {full ? t("help.admin.links.full", { max: MAX_LINK_CODES }) : t("help.admin.links.order")}{" "}
                      <span dir="ltr" className="font-mono">
                        {pickedVideos.map((v) => v.code).join("-")}
                      </span>
                    </span>
                  </span>
                  <CopyLinkButton
                    link={helpVideoLink(origin, pickedVideos.map((v) => v.code))}
                    label={t("help.admin.links.copyPicked", { count: pickedVideos.length })}
                    variant="primary"
                    testId="help-copy-picked"
                  />
                  <Button type="button" size="xs" variant="ghost" onClick={() => setPicked([])}>
                    <X aria-hidden />
                    {t("help.admin.links.clear")}
                  </Button>
                </div>
              ) : null}
              <ul
                className={cn(
                  "divide-y divide-[var(--border)] rounded-xl border border-[var(--border)] bg-[var(--color-surface)]",
                  pickedVideos.length > 0 && "mb-28",
                )}
                data-testid="help-admin-list"
              >
                {videos.map((v) => {
                  const linkable = isLinkable(v);
                  const order = pickedVideos.findIndex((p) => p.id === v.id) + 1;
                  return (
                    <li key={v.id} className="flex flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2.5 text-sm">
                      <label
                        className="relative inline-flex h-9 w-9 shrink-0 cursor-pointer items-center justify-center has-[:disabled]:cursor-not-allowed"
                        title={linkable ? undefined : t("help.admin.links.notLinkable")}
                      >
                        <input
                          type="checkbox"
                          className="h-4 w-4 accent-[var(--color-primary)] disabled:opacity-40"
                          checked={order > 0}
                          disabled={!linkable || (order === 0 && full)}
                          onChange={() => toggle(v.id)}
                          aria-label={t("help.admin.links.pick", { code: v.code })}
                          data-testid={`help-pick-${v.code}`}
                        />
                        {order > 0 ? (
                          <span
                            className="pointer-events-none absolute -end-1 -top-1 inline-flex h-4 min-w-4 items-center justify-center rounded-full bg-[var(--color-primary)] px-1 text-[10px] font-bold leading-none text-white tabular-nums"
                            data-testid={`help-pick-order-${v.code}`}
                          >
                            {order}
                          </span>
                        ) : null}
                      </label>
                      <code className="w-12 shrink-0 font-semibold" dir="ltr">
                        {v.code}
                      </code>
                      <span className="min-w-0 flex-1 basis-48">
                        <span className="block font-medium">{videoTitle(v, lang)}</span>
                        <span className="block text-xs text-[var(--color-text-muted)]">
                          {t(`help.audience.${v.audience}`)} · {i18n.exists(`help.groups.${v.group_key}`) ? t(`help.groups.${v.group_key}`) : v.group_key} ·{" "}
                          {formatDuration(v.duration_seconds, lang)} · {t("help.admin.screensCount", { count: v.screens.length })} ·{" "}
                          {t("help.admin.watchedCount", { count: v.watched_count })}
                        </span>
                        <span className="block text-xs text-[var(--color-text-muted)]">
                          {t("help.admin.changed", {
                            date: new Date(v.updated_at).toLocaleDateString(lang.startsWith("ar") ? "ar-OM" : "en-GB"),
                            name: v.updated_by_name ?? "—",
                          })}
                        </span>
                      </span>
                      <StatusBadge v={v} />
                      {linkable ? (
                        <CopyLinkButton
                          link={helpVideoLink(origin, [v.code])}
                          label={t("help.admin.links.copy")}
                          ariaLabel={t("help.admin.links.copyOne", { code: v.code })}
                          variant="ghost"
                          testId={`help-copy-${v.code}`}
                        />
                      ) : null}
                      <Button type="button" variant="ghost" size="icon-sm" aria-label={t("help.admin.edit", { code: v.code })} onClick={() => setEditing(v)}>
                        <Pencil className="h-4 w-4" aria-hidden />
                      </Button>
                    </li>
                  );
                })}
              </ul>
            </>
          )}
        </TabsContent>
        <TabsContent value="coverage" className="mt-4">
          <HelpCoverageTab videos={videos} onEdit={(v) => setEditing(v)} />
        </TabsContent>
        <TabsContent value="watchers" className="mt-4">
          <WhoWatchedTab />
        </TabsContent>
      </Tabs>

      <Modal
        open={editing !== null}
        title={editing === "new" ? t("help.admin.add") : editing ? t("help.admin.edit", { code: editing.code }) : ""}
        onClose={() => setEditing(null)}
        contentClassName="max-w-2xl sm:max-w-2xl"
      >
        {editing !== null ? (
          <VideoForm key={editing === "new" ? "new" : editing.id} video={editing === "new" ? null : editing} onClose={() => setEditing(null)} />
        ) : null}
      </Modal>
      <Modal open={importing} title={t("help.admin.import.title")} onClose={() => setImporting(false)} contentClassName="max-w-2xl sm:max-w-2xl">
        {importing ? <ImportForm onClose={() => setImporting(false)} /> : null}
      </Modal>
    </PageShell>
  );
}
