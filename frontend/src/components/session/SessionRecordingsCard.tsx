// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-007: «التسجيلات» on the session page. Everyone with access plays a
// recording through a short-lived signed link (a new one is fetched when it
// expires or fails); the room's teacher and admins also download, keep and
// delete. The server decides who sees what (`can_manage` per recording).

import { useCallback, useEffect, useRef, useState } from "react";
import axios from "axios";
import { useTranslation } from "react-i18next";
import { Download, Loader2, Play, Trash2, X } from "lucide-react";
import { PageCard } from "../layout/PageCard";
import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";
import { cn } from "@/lib/utils";
import { intlLocaleForAppLanguage } from "@/lib/intlLocale";
import { formatBytes, formatDuration } from "@/lib/recordingFormat";
import {
  fetchRecordingLink,
  isUnfinished,
  recordingErrorMessage,
  useDeleteRecording,
  useSessionRecordings,
  useSetRecordingKeep,
  type RecordingLink,
  type RecordingView,
} from "@/data/recordings";

export interface SessionRecordingsCardProps {
  sessionId: string;
  /** Show the card even without recordings (teacher or admin, recording on). */
  showWhenEmpty?: boolean;
}

function formatDateTime(iso: string, language: string): string {
  try {
    return new Intl.DateTimeFormat(intlLocaleForAppLanguage(language), {
      dateStyle: "medium",
      timeStyle: "short",
    }).format(new Date(iso));
  } catch {
    return iso;
  }
}

function formatDate(iso: string, language: string): string {
  try {
    return new Intl.DateTimeFormat(intlLocaleForAppLanguage(language), { dateStyle: "long" }).format(
      new Date(iso),
    );
  } catch {
    return iso;
  }
}

export function SessionRecordingsCard({ sessionId, showWhenEmpty = false }: SessionRecordingsCardProps) {
  const { t } = useTranslation();
  const query = useSessionRecordings(sessionId);
  const [message, setMessage] = useState<string | null>(null);
  const onError = (err: unknown) => setMessage(recordingErrorMessage(err, t));
  const keep = useSetRecordingKeep(sessionId, onError);
  const remove = useDeleteRecording(sessionId, onError);
  const [playingId, setPlayingId] = useState<string | null>(null);
  const [confirmDelete, setConfirmDelete] = useState<RecordingView | null>(null);

  // No access (404) or not signed in: no card at all.
  if (query.isError) {
    const status = axios.isAxiosError(query.error) ? query.error.response?.status : undefined;
    if (status === 404 || status === 401 || status === 403 || !showWhenEmpty) return null;
  }
  const rows = query.data ?? [];
  if (!query.isError && (query.isPending || (rows.length === 0 && !showWhenEmpty))) return null;

  return (
    <PageCard data-testid="session-recordings-card">
      <h2 className="text-lg font-semibold text-[var(--color-text)]">{t("recording.title")}</h2>
      {query.isError ? (
        <p className="mt-3 text-sm text-red-600" role="alert">
          {t("recording.loadError")}
        </p>
      ) : rows.length === 0 ? (
        <p className="mt-3 text-sm text-[var(--color-text-muted)]">{t("recording.empty")}</p>
      ) : (
        <ul className="mt-4 flex flex-col gap-3">
          {rows.map((r) => (
            <RecordingItem
              key={r.id}
              recording={r}
              playing={playingId === r.id}
              onTogglePlay={() => setPlayingId((cur) => (cur === r.id ? null : r.id))}
              keepPending={keep.isPending && keep.variables?.id === r.id}
              onToggleKeep={() => {
                setMessage(null);
                keep.mutate({ id: r.id, keep: !r.keep });
              }}
              onDelete={() => {
                setMessage(null);
                setConfirmDelete(r);
              }}
              onError={setMessage}
            />
          ))}
        </ul>
      )}
      {message ? (
        <p className="mt-3 text-sm text-red-600" role="alert">
          {message}
        </p>
      ) : null}

      <Modal open={confirmDelete != null} title={t("recording.delete")} onClose={() => setConfirmDelete(null)}>
        <p className="mb-6 text-sm text-[var(--color-text-muted)]">{t("recording.deleteConfirmBody")}</p>
        <div className="flex justify-end gap-2">
          <Button type="button" variant="outline" onClick={() => setConfirmDelete(null)}>
            {t("common.cancel")}
          </Button>
          <Button
            type="button"
            variant="danger"
            data-testid="recording-delete-confirm"
            loading={remove.isPending}
            onClick={() => {
              const target = confirmDelete;
              if (!target) return;
              remove.mutate(target.id, {
                onSuccess: () => {
                  if (playingId === target.id) setPlayingId(null);
                  setConfirmDelete(null);
                },
                onError: () => setConfirmDelete(null),
              });
            }}
          >
            {t("recording.delete")}
          </Button>
        </div>
      </Modal>
    </PageCard>
  );
}

function RecordingItem({
  recording: r,
  playing,
  onTogglePlay,
  keepPending,
  onToggleKeep,
  onDelete,
  onError,
}: {
  recording: RecordingView;
  playing: boolean;
  onTogglePlay: () => void;
  keepPending: boolean;
  onToggleKeep: () => void;
  onDelete: () => void;
  onError: (message: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const lang = i18n.language || "ar";
  const ready = r.status === "ready";
  const [downloading, setDownloading] = useState(false);

  async function download() {
    setDownloading(true);
    try {
      const link = await fetchRecordingLink(r.id, true);
      // The link answers with "attachment": the browser saves the file and stays here.
      const a = document.createElement("a");
      a.href = link.url;
      a.rel = "noopener";
      document.body.appendChild(a);
      a.click();
      a.remove();
    } catch (err) {
      onError(recordingErrorMessage(err, t));
    } finally {
      setDownloading(false);
    }
  }

  const facts = [
    r.duration_ms != null ? formatDuration(r.duration_ms) : null,
    r.bytes > 0 ? formatBytes(r.bytes, lang) : null,
    r.mode === "audio" ? t("recording.audioOnly") : null,
  ].filter(Boolean);

  return (
    <li
      className="rounded-xl border border-gray-100 bg-[var(--color-surface)] p-3"
      data-testid="recording-item"
      data-recording-id={r.id}
    >
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div className="min-w-0">
          <p className="font-medium text-[var(--color-text)]">{formatDateTime(r.started_at, lang)}</p>
          <p className="mt-0.5 text-sm text-[var(--color-text-muted)]">
            {facts.length > 0 ? <span dir="auto">{facts.join(" · ")}</span> : null}
            {r.started_by_name ? (
              <span className={cn(facts.length > 0 && "before:mx-1.5 before:content-['·']")}>
                {t("recording.by", { name: r.started_by_name })}
              </span>
            ) : null}
          </p>
          {!ready ? (
            <p
              className={cn(
                "mt-1 inline-flex items-center gap-1.5 text-xs font-medium",
                r.status === "failed" ? "text-red-700" : "text-[var(--color-gold-text,#8A6200)]",
              )}
              data-testid="recording-status"
            >
              {isUnfinished(r.status) ? <Loader2 className="size-3 animate-spin" aria-hidden /> : null}
              {t(`recording.status.${r.status}`)}
            </p>
          ) : null}
          {ready || r.status === "failed" ? (
            <p className="mt-1 text-xs text-[var(--color-text-muted)]" data-testid="recording-retention">
              {r.keep || !r.delete_after
                ? t("recording.kept")
                : t("recording.deleteAfter", { date: formatDate(r.delete_after, lang) })}
            </p>
          ) : null}
        </div>

        <div className="flex flex-wrap items-center gap-2">
          {ready ? (
            <Button type="button" size="sm" variant="primary" onClick={onTogglePlay} aria-expanded={playing}>
              {playing ? <X aria-hidden /> : <Play aria-hidden />}
              {playing ? t("recording.hide") : t("recording.play")}
            </Button>
          ) : null}
          {r.can_manage && ready ? (
            <Button
              type="button"
              size="sm"
              variant="outline"
              loading={downloading}
              onClick={() => void download()}
              data-testid="recording-download"
            >
              <Download aria-hidden />
              {t("recording.download")}
            </Button>
          ) : null}
          {r.can_manage && ready ? (
            <button
              type="button"
              role="switch"
              aria-checked={r.keep}
              disabled={keepPending}
              onClick={onToggleKeep}
              title={t("recording.keepHelp")}
              data-testid="recording-keep"
              className={cn(
                "inline-flex h-9 items-center gap-2 rounded-lg border px-3 text-sm font-medium transition disabled:opacity-60",
                r.keep
                  ? "border-[var(--color-primary)] bg-[var(--color-primary)] text-white"
                  : "border-gray-200 bg-white text-[var(--color-text)]",
              )}
            >
              <span aria-hidden className={cn("h-2.5 w-2.5 rounded-full", r.keep ? "bg-white" : "bg-gray-300")} />
              {t("recording.keep")}
            </button>
          ) : null}
          {r.can_manage && !isUnfinished(r.status) ? (
            <Button
              type="button"
              size="sm"
              variant="ghost"
              className="text-red-700 hover:text-red-800"
              onClick={onDelete}
              data-testid="recording-delete"
            >
              <Trash2 aria-hidden />
              {t("recording.delete")}
            </Button>
          ) : null}
        </div>
      </div>
      {playing && ready ? <RecordingPlayer recording={r} /> : null}
    </li>
  );
}

/** At most this many new links in a row when playback keeps failing. */
const MAX_LINK_RETRIES = 3;

function RecordingPlayer({ recording }: { recording: RecordingView }) {
  const { t } = useTranslation();
  const [link, setLink] = useState<RecordingLink | null>(null);
  const [error, setError] = useState<string | null>(null);
  const mediaRef = useRef<HTMLMediaElement | null>(null);
  const resumeAtRef = useRef(0);
  const resumePlayRef = useRef(false);
  const retriesRef = useRef(0);
  // `t` may change identity between renders; the link must not be fetched again for that.
  const tRef = useRef(t);
  tRef.current = t;

  const loadLink = useCallback(async () => {
    try {
      const next = await fetchRecordingLink(recording.id);
      setLink(next);
      setError(null);
    } catch (err) {
      setError(recordingErrorMessage(err, tRef.current));
    }
  }, [recording.id]);

  useEffect(() => {
    void loadLink();
  }, [loadLink]);

  /** Remember where the player is, then fetch a new link. */
  const renewLink = useCallback(() => {
    const el = mediaRef.current;
    if (el) {
      resumeAtRef.current = el.currentTime || resumeAtRef.current;
      resumePlayRef.current = !el.paused;
    }
    void loadLink();
  }, [loadLink]);

  // A paused player gets a fresh link when the old one expires; a playing one
  // renews it through the error path if the browser needs a new request.
  useEffect(() => {
    if (!link) return;
    const ms = Date.parse(link.expires_at) - Date.now();
    if (!Number.isFinite(ms)) return;
    const timer = window.setTimeout(() => {
      if (mediaRef.current?.paused !== false) renewLink();
    }, Math.max(ms, 1000));
    return () => window.clearTimeout(timer);
  }, [link, renewLink]);

  const onMediaError = () => {
    if (retriesRef.current >= MAX_LINK_RETRIES) {
      setError(t("recording.playError"));
      return;
    }
    retriesRef.current += 1;
    renewLink();
  };

  const onLoadedMetadata = () => {
    const el = mediaRef.current;
    if (!el) return;
    if (resumeAtRef.current > 0) {
      el.currentTime = resumeAtRef.current;
      resumeAtRef.current = 0;
    }
    if (resumePlayRef.current) {
      resumePlayRef.current = false;
      void el.play().catch(() => undefined);
    }
  };

  const common = {
    src: link?.url,
    controls: true,
    preload: "metadata" as const,
    onError: onMediaError,
    onLoadedMetadata,
    onPlaying: () => {
      retriesRef.current = 0;
    },
  };

  return (
    <div className="mt-3" data-testid="recording-player">
      {error ? (
        <p className="text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : !link ? (
        <Loader2 className="size-5 animate-spin text-[var(--color-text-muted)]" aria-hidden />
      ) : recording.mode === "audio" ? (
        <audio
          ref={(el) => {
            mediaRef.current = el;
          }}
          className="w-full"
          {...common}
        />
      ) : (
        <video
          ref={(el) => {
            mediaRef.current = el;
          }}
          playsInline
          className="aspect-video w-full rounded-lg bg-black"
          {...common}
        />
      )}
    </div>
  );
}
