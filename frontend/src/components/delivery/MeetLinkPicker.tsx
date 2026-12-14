// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-035 (plan 5.5): under the Google Meet card of «طريقة الحلقة», the heading
// «رابط الاجتماع» and two sources for the link, equal and permanent:
//   A «تنشئه عفيفة في حسابكِ على Google» (a room Afifa makes through the Meet API),
//   B «ألصق رابطي» (AF-030's pasted link, unchanged).
// For one حلقة a third row, «رابط السلسلة», keeps AF-030's "empty = the
// series' link". Only the chosen row is expanded; «حفظ» is disabled until a
// row is picked. Nothing that leads to a Google screen is preselected for an
// أميرة who has not connected, and Google's popup opens only from her press.
//
// Whose Google account: `GET /api/google/status` answers for the signed-in
// user, so the connect button is only ever shown to the room's own أميرة.
// Staff (مشرفة, admin) editing her series see row A only when the room already
// has a Google-made link or when they choose it and the server accepts the
// creation (it uses the أميرة's stored permission); on `teacher_not_connected`
// or `meet_auto_off` row A is withdrawn and row B selected.

import { useEffect, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, CheckCircle2, Copy, ImageIcon, RefreshCw } from "lucide-react";
import { cn } from "@/lib/utils";
import { Button } from "../ui/Button";
import { Modal } from "../ui/Modal";
import { MeetLinkField } from "./MeetLinkField";
import { apiErrorCode } from "../../data/join";
import { connectGoogle, type GoogleStatus } from "../../data/google";
import { meetLinkErrorMessage, useCreateMeetSpace } from "../../data/venue";
import { CalendarCodeError, preloadGooglePopup, requestMeetCode } from "../../lib/googleAuth";
import { normalizeMeetLink } from "../../lib/meetLink";
import { googleKeys } from "../../lib/queryKeys";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { useAuthStore } from "../../stores/authStore";
import type { MeetLinkSource, MeetSpaceAnswer, MeetSpaceInfo } from "../../types";

export type MeetRow = "series" | "auto" | "paste";

/** What row A looks like for the viewer (plan 5.5, "her situation"). */
export interface MeetAutoAvailability {
  /** Row A is shown at all (false: AF-030's field only, no radio rows). */
  shown: boolean;
  /** The viewer is the room's أميرة (her own Google account is the one used). */
  isOwner: boolean;
  /** Her account holds the Meet permission. Staff: unknown (the server decides). */
  connected: boolean;
  /** The guard is reached and she has no grant: row A disabled. */
  paused: boolean;
  /** A new room may be asked for (the switch lets her). */
  canCreate: boolean;
  status: GoogleStatus | null;
}

/** Plan 5.5 / 5.7: who sees row A, from the viewer's `GET /api/google/status`. */
export function meetAutoAvailability(args: {
  status: GoogleStatus | null | undefined;
  viewerId: string | null | undefined;
  teacherId: string | null | undefined;
  source: MeetLinkSource | null | undefined;
}): MeetAutoAvailability {
  const status = args.status && typeof args.status.meet_offered === "boolean" ? args.status : null;
  const isOwner = !!args.viewerId && !!args.teacherId && args.viewerId === args.teacherId;
  const googleMade = args.source === "google";
  if (isOwner) {
    const offered = status?.meet_offered === true;
    const connected = status?.meet === true;
    return {
      shown: googleMade || offered,
      isOwner,
      connected,
      paused: offered && status?.meet_paused === true && !connected,
      canCreate: offered,
      status,
    };
  }
  // Staff: only with a known أميرة; her connection is checked by the server.
  const staffKnown = !!args.viewerId && !!args.teacherId;
  return { shown: googleMade || staffKnown, isOwner, connected: false, paused: false, canCreate: staffKnown, status };
}

/** The row to preselect (plan 5.5, "what is preselected"). */
export function preselectRow(args: {
  source: MeetLinkSource | null | undefined;
  link: string | null | undefined;
  seriesLink?: string | null;
  availability: MeetAutoAvailability;
}): MeetRow | null {
  if (args.link) return args.source === "google" ? "auto" : "paste";
  if (args.seriesLink) return "series";
  const a = args.availability;
  if (a.shown && a.isOwner && a.connected && a.canCreate) return "auto";
  return null;
}

export interface MeetLinkPickerProps {
  scope: "room" | "session";
  roomId: string;
  sessionId?: string;
  /** This level's own link (the series', or this حلقة's own), its source and room. */
  link: string | null;
  source: MeetLinkSource | null | undefined;
  space: MeetSpaceInfo | null | undefined;
  /** One حلقة: the series' link («رابط السلسلة»). */
  seriesLink?: string | null;
  availability: MeetAutoAvailability;
  /** The stored mode of this level is Google Meet already. */
  venueIsMeet: boolean;
  /** This level's own mode/link changed since it was stored (the session card's other choices). */
  forceDirty?: boolean;
  disabled?: boolean;
  /** PUT the venue as Google Meet; `meet_link` absent keeps the stored link. */
  onSave: (input: { meet_link?: string | null }) => Promise<unknown>;
  /** Staff only: the server refused row A (`teacher_not_connected` / `meet_auto_off`). */
  onAutoWithdrawn?: () => void;
}

type Step = null | "explain" | "unverified";

export function MeetLinkPicker({
  scope,
  roomId,
  sessionId,
  link,
  source,
  space,
  seriesLink,
  availability,
  venueIsMeet,
  forceDirty = false,
  disabled = false,
  onSave,
  onAutoWithdrawn,
}: MeetLinkPickerProps) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const dates = useLocaleDate();
  const email = useAuthStore((s) => s.user?.email ?? null);
  const googleMade = source === "google" && !!link;
  const [withdrawn, setWithdrawn] = useState(false);
  const autoShown = availability.shown && !withdrawn;
  const [chosen, setRow] = useState<MeetRow | null>(() => preselectRow({ source, link, seriesLink, availability }));
  const [draft, setDraft] = useState(source === "google" ? "" : link ?? "");
  const [step, setStep] = useState<Step>(null);
  const [working, setWorking] = useState(false);
  const [notice, setNotice] = useState<MeetSpaceAnswer["notice"]>(null);
  const [message, setMessage] = useState<{ kind: "ok" | "error" | "warn"; text: string } | null>(null);
  const [copied, setCopied] = useState(false);

  // A new answer from the server (saved, created, replaced): start from it.
  useEffect(() => {
    setRow(preselectRow({ source, link, seriesLink, availability }));
    setDraft(source === "google" ? "" : link ?? "");
    // eslint-disable-next-line react-hooks/exhaustive-deps -- only when the stored link changes
  }, [link, source, seriesLink]);

  // Status arrived after the first render: preselect row A for a connected أميرة.
  useEffect(() => {
    setRow((current) => current ?? preselectRow({ source, link, seriesLink, availability }));
    // eslint-disable-next-line react-hooks/exhaustive-deps -- only when the connection changes
  }, [availability.connected, availability.shown]);

  const rowsShown = autoShown || !!seriesLink;
  // Without radio rows (row A withdrawn) the field is the only source.
  const row: MeetRow | null = rowsShown ? chosen : "paste";

  const needsConnect = autoShown && availability.isOwner && !availability.connected && !googleMade;
  // Load Google's script early, so the popup opens inside her press.
  useEffect(() => {
    if (needsConnect && row === "auto") preloadGooglePopup();
  }, [needsConnect, row]);

  const create = useCreateMeetSpace(roomId, sessionId);
  const busy = disabled || working || create.isPending;

  const normalized = normalizeMeetLink(draft);
  const draftEmpty = draft.trim() === "";

  const dirty = useMemo(() => {
    if (row === null) return false;
    if (row === "series") return forceDirty || !venueIsMeet || !!link;
    if (row === "paste") {
      if (normalized === null) return false;
      return forceDirty || !venueIsMeet || source === "google" || normalized !== (link ?? "");
    }
    // auto
    if (googleMade) return forceDirty || !venueIsMeet;
    return true;
  }, [row, forceDirty, venueIsMeet, link, normalized, source, googleMade]);

  const showSave = !(row === "auto" && needsConnect);
  const canSave = dirty && !busy && !(row === "auto" && availability.paused && !googleMade);

  function chooseRow(next: MeetRow) {
    setMessage(null);
    setNotice(null);
    setRow(next);
  }

  function withdrawAuto(code: string | null) {
    if (availability.isOwner) return;
    if (code === "teacher_not_connected" || code === "meet_auto_off") {
      setWithdrawn(true);
      setRow("paste");
      onAutoWithdrawn?.();
    }
  }

  /** Make (or replace) the room, then make sure this level is held on Meet. */
  async function createRoom(): Promise<boolean> {
    const target = scope === "room" ? { kind: "room" as const, id: roomId } : { kind: "session" as const, id: sessionId ?? "" };
    try {
      const answer = await create.mutateAsync(target);
      setNotice(answer.notice);
      if (!venueIsMeet || forceDirty) await onSave({});
      return true;
    } catch (err) {
      const code = apiErrorCode(err);
      if (code === "teacher_not_connected" && !availability.isOwner) {
        setMessage({ kind: "warn", text: t("meetLink.teacherNotConnected") });
      } else {
        setMessage({ kind: "error", text: meetLinkErrorMessage(err) });
      }
      withdrawAuto(code);
      return false;
    }
  }

  async function save() {
    if (!canSave || row === null) return;
    setMessage(null);
    setNotice(null);
    setWorking(true);
    try {
      if (row === "series") {
        await onSave({ meet_link: null });
      } else if (row === "paste") {
        if (googleMade && !window.confirm(t("meetLink.toPaste"))) return;
        await onSave({ meet_link: normalized });
      } else if (googleMade) {
        await onSave({});
      } else {
        if (link && !window.confirm(t("meetLink.toAuto"))) return;
        if (await createRoom()) setMessage({ kind: "ok", text: t("meetLink.created") });
      }
    } catch {
      // The parent's mutation shows its own error.
    } finally {
      setWorking(false);
    }
  }

  async function replaceRoom() {
    if (busy || !window.confirm(t("meetLink.newConfirm"))) return;
    setMessage(null);
    setNotice(null);
    setWorking(true);
    try {
      if (await createRoom()) setMessage({ kind: "ok", text: t("meetLink.created") });
    } finally {
      setWorking(false);
    }
  }

  /** «اربطي Google وأنشئي الرابط»: a pasted link is replaced only after she agrees. */
  function startConnect() {
    if (busy) return;
    if (link && source !== "google" && !window.confirm(t("meetLink.toAuto"))) return;
    setMessage(null);
    setStep("explain");
  }

  function denied() {
    setStep(null);
    setRow("paste");
    setMessage({ kind: "warn", text: t("meetLink.denied") });
  }

  /** Google's popup (inside her press), then connect with `purpose: "meet"`, then the room. */
  async function goToGoogle() {
    setStep(null);
    setWorking(true);
    try {
      let code: string;
      try {
        code = await requestMeetCode(email ?? undefined);
      } catch (err) {
        if (err instanceof CalendarCodeError && (err.reason === "closed" || err.reason === "denied")) denied();
        else setMessage({ kind: "error", text: t("meetLink.errors.google_error") });
        return;
      }
      let next: GoogleStatus;
      try {
        next = await connectGoogle(code, "meet");
      } catch (err) {
        if (apiErrorCode(err) === "scope_missing") denied();
        else setMessage({ kind: "error", text: meetLinkErrorMessage(err) });
        return;
      }
      qc.setQueryData(googleKeys.status(), next);
      void qc.invalidateQueries({ queryKey: googleKeys.all });
      if (!next.meet) {
        denied();
        return;
      }
      if (await createRoom()) setMessage({ kind: "ok", text: t("meetLink.created") });
    } finally {
      setWorking(false);
    }
  }

  function continueFromExplain() {
    if (availability.status?.google_verified === true) void goToGoogle();
    else setStep("unverified");
  }

  async function copyLink() {
    if (!link) return;
    try {
      await navigator.clipboard.writeText(link);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 2000);
    } catch {
      setCopied(false);
    }
  }

  const noticeLines: string[] = [];
  if (notice === "not_open") noticeLines.push(t("meetLink.notOpen"));
  if (notice === "not_closed" || (googleMade && space && space.rest_closed === false)) noticeLines.push(t("meetLink.notClosed"));
  const unmanaged = googleMade && space?.state === "unmanaged";
  const mayReplace = availability.isOwner ? availability.canCreate && availability.connected : availability.canCreate;

  const autoLabel = availability.isOwner ? t("meetLink.auto") : t("meetLink.autoForTeacher");
  const autoHint = availability.isOwner ? t("meetLink.autoHint") : t("meetLink.autoForTeacherHint");

  return (
    <div className="mt-4 min-w-0 space-y-3" data-testid="meet-link-picker">
      <h3 className="text-sm font-semibold text-[var(--color-text)]">{t("meetLink.heading")}</h3>

      <div role={rowsShown ? "radiogroup" : undefined} aria-label={t("meetLink.heading")} className="space-y-2">
        {seriesLink ? (
          <SourceRow
            value="series"
            label={t("meetLink.useSeries")}
            hint={t("meetLink.useSeriesHint")}
            selected={row === "series"}
            disabled={busy}
            onSelect={() => chooseRow("series")}
          >
            <bdi dir="ltr" className="block break-all font-mono text-xs text-[var(--color-text-muted)]">
              {seriesLink}
            </bdi>
          </SourceRow>
        ) : null}

        {autoShown ? (
          <SourceRow
            value="auto"
            label={autoLabel}
            hint={autoHint}
            selected={row === "auto"}
            disabled={busy || (availability.paused && !googleMade)}
            onSelect={() => chooseRow("auto")}
          >
            {availability.paused && !googleMade ? (
              <p className="text-xs text-[var(--color-gold-text)]" data-testid="meet-auto-paused">
                {t("meetLink.paused")}
              </p>
            ) : googleMade ? (
              <div className="space-y-2" data-testid="meet-auto-ready">
                <p className="flex items-center gap-1.5 text-sm font-semibold text-[var(--color-primary)]">
                  <CheckCircle2 className="size-4 shrink-0" aria-hidden />
                  {t("meetLink.ready")}
                </p>
                <div className="flex min-w-0 flex-wrap items-center gap-2">
                  <bdi dir="ltr" className="min-w-0 break-all font-mono text-xs text-[var(--color-text)]" data-testid="meet-auto-address">
                    {link}
                  </bdi>
                  <Button type="button" variant="outline" size="xs" onClick={() => void copyLink()} data-testid="meet-auto-copy">
                    <Copy aria-hidden />
                    {copied ? t("meetLink.copied") : t("meetLink.copy")}
                  </Button>
                  {mayReplace ? (
                    <Button
                      type="button"
                      variant="outline"
                      size="xs"
                      disabled={busy}
                      onClick={() => void replaceRoom()}
                      data-testid="meet-auto-new"
                    >
                      <RefreshCw aria-hidden />
                      {t("meetLink.new")}
                    </Button>
                  ) : null}
                </div>
                {space?.checked_at ? (
                  <p className="text-xs text-[var(--color-text-muted)]" data-testid="meet-auto-checked">
                    {t("meetLink.lastCheck", { time: dates.mediumTime(space.checked_at) })}
                  </p>
                ) : null}
                {unmanaged ? (
                  <div className="space-y-2">
                    <p className="flex items-start gap-1.5 text-xs text-red-700" role="alert" data-testid="meet-auto-broken">
                      <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                      <span>{t("meetLink.broken")}</span>
                    </p>
                    {availability.isOwner && !availability.connected && availability.canCreate ? (
                      <Button type="button" size="sm" disabled={busy} onClick={startConnect} data-testid="meet-auto-connect">
                        {t("meetLink.connectAndCreate")}
                      </Button>
                    ) : null}
                  </div>
                ) : null}
              </div>
            ) : needsConnect ? (
              <Button type="button" size="sm" disabled={busy} loading={working} onClick={startConnect} data-testid="meet-auto-connect">
                {t("meetLink.connectAndCreate")}
              </Button>
            ) : null}
            {noticeLines.map((line) => (
              <p key={line} className="flex items-start gap-1.5 text-xs text-[var(--color-gold-text)]" data-testid="meet-auto-notice">
                <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
                <span>{line}</span>
              </p>
            ))}
          </SourceRow>
        ) : null}

        {rowsShown ? (
          <SourceRow
            value="paste"
            label={t("meetLink.paste")}
            hint={t("meetLink.pasteHint")}
            selected={row === "paste"}
            disabled={busy}
            onSelect={() => chooseRow("paste")}
          >
            <PasteContent draft={draft} setDraft={setDraft} disabled={busy} />
          </SourceRow>
        ) : (
          // Row A withdrawn (staff) or not offered: AF-030's field only.
          <PasteContent draft={draft} setDraft={setDraft} disabled={busy} />
        )}
      </div>

      {row === null && rowsShown ? (
        <p className="text-xs text-[var(--color-text-muted)]" data-testid="meet-pick-source">
          {t("meetLink.pickSource")}
        </p>
      ) : null}

      <p className="flex items-start gap-2 text-xs text-[var(--color-gold-text)]" data-testid="meet-sixty-minutes">
        <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
        <span>{t("meetLink.sixtyMinutes")}</span>
      </p>

      {showSave ? (
        <Button
          type="button"
          size="sm"
          disabled={!canSave || (row === "paste" && draftEmpty)}
          loading={working || create.isPending}
          onClick={() => void save()}
          data-testid="meet-picker-save"
        >
          {t("delivery.save")}
        </Button>
      ) : null}

      {message ? (
        <p
          className={cn(
            "text-sm",
            message.kind === "ok" ? "text-[var(--color-primary)]" : message.kind === "warn" ? "text-[var(--color-gold-text)]" : "text-red-600",
          )}
          role={message.kind === "ok" ? "status" : "alert"}
          data-testid="meet-picker-message"
        >
          {message.text}
        </p>
      ) : null}

      <Modal open={step === "explain"} title={t("meetLink.explainTitle")} onClose={() => setStep(null)}>
        <div className="space-y-3 text-sm leading-relaxed text-[var(--color-text)]" data-testid="meet-explain">
          <p>{t("meetLink.explainBody")}</p>
          <p className="text-[var(--color-text-muted)]">{t("meetLink.explainDisconnect")}</p>
        </div>
        <div className="mt-6 flex flex-wrap justify-end gap-2">
          <Button type="button" variant="outline" onClick={() => setStep(null)}>
            {t("common.cancel")}
          </Button>
          <Button type="button" onClick={continueFromExplain} data-testid="meet-explain-continue">
            {availability.status?.google_verified === true ? t("meetLink.goToGoogle") : t("meetLink.continue")}
          </Button>
        </div>
      </Modal>

      <Modal open={step === "unverified"} title={t("meetLink.unverifiedTitle")} onClose={() => setStep(null)}>
        <div className="space-y-3 text-sm leading-relaxed text-[var(--color-text)]" data-testid="meet-unverified">
          <p>{t("meetLink.unverifiedBody")}</p>
          {/* The picture of Google's warning page is taken in live test T2 (plan 5.5). */}
          <figure
            className="flex min-h-32 flex-col items-center justify-center gap-2 rounded-xl border border-dashed border-gray-300 bg-gray-50 p-4 text-center"
            data-testid="meet-unverified-screenshot"
          >
            <ImageIcon className="size-8 text-[var(--color-text-muted)]" aria-hidden />
            <figcaption className="text-xs text-[var(--color-text-muted)]">{t("meetLink.screenshotPlaceholder")}</figcaption>
          </figure>
          <button
            type="button"
            className="text-sm font-medium text-[var(--color-primary)] underline-offset-2 hover:underline"
            onClick={() => {
              setStep(null);
              setRow("paste");
            }}
            data-testid="meet-prefer-paste"
          >
            {t("meetLink.preferPaste")}
          </button>
        </div>
        <div className="mt-6 flex flex-wrap justify-end gap-2">
          <Button type="button" variant="outline" onClick={() => setStep(null)}>
            {t("common.cancel")}
          </Button>
          <Button type="button" onClick={() => void goToGoogle()} data-testid="meet-unverified-continue">
            {t("meetLink.goToGoogle")}
          </Button>
        </div>
      </Modal>
    </div>
  );
}

function PasteContent({ draft, setDraft, disabled }: { draft: string; setDraft: (v: string) => void; disabled: boolean }) {
  const { t } = useTranslation();
  return (
    <div className="space-y-2" data-testid="meet-paste-content">
      <MeetLinkField value={draft} onChange={setDraft} disabled={disabled} showLimit={false} />
      <p className="text-xs text-[var(--color-text-muted)]">{t("meetLink.pasteOpenAccess")}</p>
      <p className="text-xs text-[var(--color-text-muted)]">{t("meetLink.pasteAttendance")}</p>
    </div>
  );
}

function SourceRow({
  value,
  label,
  hint,
  selected,
  disabled,
  onSelect,
  children,
}: {
  value: MeetRow;
  label: string;
  hint: string;
  selected: boolean;
  disabled: boolean;
  onSelect: () => void;
  children?: React.ReactNode;
}) {
  return (
    <div
      className={cn(
        "min-w-0 rounded-xl border transition-colors",
        selected ? "border-[var(--color-primary)] bg-[var(--color-primary-tint)]" : "border-gray-200",
      )}
      data-testid={`meet-row-${value}`}
    >
      <button
        type="button"
        role="radio"
        aria-checked={selected}
        disabled={disabled}
        onClick={onSelect}
        data-testid={`meet-row-${value}-radio`}
        className={cn(
          "flex w-full min-w-0 items-start gap-3 px-4 py-3 text-start",
          disabled && !selected && "cursor-not-allowed opacity-60",
        )}
      >
        <span
          aria-hidden
          className={cn(
            "mt-1 flex size-4 shrink-0 items-center justify-center rounded-full border",
            selected ? "border-[var(--color-primary)]" : "border-gray-300",
          )}
        >
          {selected ? <span className="size-2 rounded-full bg-[var(--color-primary)]" /> : null}
        </span>
        <span className="flex min-w-0 flex-col gap-0.5">
          <span className="text-sm font-semibold text-[var(--color-text)]">{label}</span>
          <span className="text-xs text-[var(--color-text-muted)]">{hint}</span>
        </span>
      </button>
      {selected && children ? <div className="min-w-0 space-y-2 px-4 pb-4">{children}</div> : null}
    </div>
  );
}
