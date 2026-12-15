// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030 (plan 4.3): «التحويل إلى Google Meet» during a حلقة. The series'
// saved link or a pasted one, «للحلقات القادمة أيضًا» (off: the switch is for
// this حلقة only), then `PUT /api/sessions/{id}/venue`. The server tells
// everyone in the room (`venue-changed`) and closes the room a minute later.
// AF-035 (plan 5.5, "during a حلقة"): with no link, «أنشئي رابطًا الآن» beside
// the paste field when she is connected (one call to make the room, then the
// switch); not connected, the paste field only with a line. Google's
// permission window is never opened here.

import { useEffect, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { roomKeys, sessionKeys } from "../../lib/queryKeys";
import { useTranslation } from "react-i18next";
import { Video, Wand2 } from "lucide-react";
import { Modal } from "../ui/Modal";
import { Button } from "../ui/Button";
import { createRoomMeetSpace, createSessionMeetSpace, meetLinkErrorMessage, useSessionVenue, useSetSessionVenue } from "../../data/venue";
import { apiErrorCode } from "../../data/join";
import { useGoogleStatus } from "../../data/google";
import { useAuthStore } from "../../stores/authStore";
import { normalizeMeetLink } from "../../lib/meetLink";
import type { SessionVenueSettings } from "../../types";
import { MeetLinkField } from "./MeetLinkField";
import { StartNotices } from "../session/StartNotices";
import type { StartNotice } from "../../lib/startNotices";

export interface SwitchToMeetDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  sessionId: string;
  roomId: string | undefined;
  /** After the switch: the join code (the notice sends people through the link). */
  onSwitched: (result: SessionVenueSettings) => void;
  /** AF-035: the حلقة's أميرة (whose Google account makes the room). */
  teacherId?: string | null;
}

export function SwitchToMeetDialog({ open, onOpenChange, sessionId, roomId, onSwitched, teacherId }: SwitchToMeetDialogProps) {
  const { t } = useTranslation();
  const venue = useSessionVenue(sessionId, open);
  const viewerId = useAuthStore((s) => s.user?.id ?? null);
  const status = useGoogleStatus(open);
  const qc = useQueryClient();
  const [creating, setCreating] = useState(false);
  const [createRefused, setCreateRefused] = useState(false);
  const saved = venue.data?.meet_link ?? venue.data?.room_meet_link ?? null;
  const [useSaved, setUseSaved] = useState(true);
  const [draft, setDraft] = useState("");
  const [alsoNext, setAlsoNext] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    setUseSaved(true);
    setDraft("");
    setAlsoNext(false);
    setError(null);
    setCreateRefused(false);
  }, [open]);

  const save = useSetSessionVenue(
    sessionId,
    roomId,
    (result) => {
      onOpenChange(false);
      onSwitched(result);
    },
    (message) => setError(message),
  );

  const pasting = !saved || !useSaved;
  const normalized = normalizeMeetLink(draft);
  const ready = pasting ? normalized !== null : true;

  // AF-035: who may make a room now. Her own status for the أميرة; staff try
  // and the server answers with her connection (`teacher_not_connected`).
  const isOwner = !!viewerId && !!teacherId && viewerId === teacherId;
  const st = status.data;
  const ownerConnected = isOwner && st?.meet === true && st.meet_offered === true;
  // Staff: the venue GET's `meet_create_offered` when the server sends it (B2);
  // an older server: offered with a known أميرة, the server answers (W1 D1).
  const staffFlag = venue.data?.meet_create_offered;
  const staffMay = typeof staffFlag === "boolean" ? staffFlag : !!teacherId && !!viewerId;
  const offerCreate = !saved && !createRefused && (ownerConnected || (!isOwner && staffMay));
  const notConnectedLine = !saved && isOwner && !!st && st.meet_offered === true && st.meet !== true;

  async function createAndSwitch() {
    if (creating || save.isPending) return;
    setError(null);
    setCreating(true);
    try {
      if (alsoNext && roomId) await createRoomMeetSpace(roomId);
      else await createSessionMeetSpace(sessionId);
    } catch (err) {
      const code = apiErrorCode(err);
      if (code === "teacher_not_connected" || code === "meet_auto_off") setCreateRefused(true);
      setError(meetLinkErrorMessage(err));
      setCreating(false);
      return;
    }
    setCreating(false);
    // The room exists now: a failed switch below must not make another one on
    // the next press (the dialog then offers the saved link).
    void qc.invalidateQueries({ queryKey: sessionKeys.venue(sessionId) });
    if (roomId) void qc.invalidateQueries({ queryKey: roomKeys.venue(roomId) });
    // The new link is stored: switch without sending one.
    save.mutate({ venue: "google_meet", apply_to_series: alsoNext });
  }

  return (
    <Modal open={open} title={t("switch.toMeet")} onClose={() => onOpenChange(false)}>
      <form
        className="space-y-4"
        data-testid="switch-to-meet-dialog"
        onSubmit={(e) => {
          e.preventDefault();
          if (!ready || save.isPending) return;
          setError(null);
          save.mutate({
            venue: "google_meet",
            ...(pasting && normalized ? { meet_link: normalized } : {}),
            apply_to_series: alsoNext,
          });
        }}
      >
        <p className="text-sm text-[var(--color-text)]">{t("switch.confirm")}</p>

        {venue.isPending ? (
          <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
        ) : saved ? (
          <fieldset className="space-y-2">
            <legend className="sr-only">{t("delivery.meetLink")}</legend>
            <label className="flex items-start gap-2 text-sm">
              <input
                type="radio"
                name="meet-link-source"
                checked={useSaved}
                onChange={() => setUseSaved(true)}
                className="mt-1"
                data-testid="switch-use-saved"
              />
              <span className="min-w-0">
                <span className="block font-medium text-[var(--color-text)]">{t("switch.useSaved")}</span>
                <bdi dir="ltr" className="block break-all font-mono text-xs text-[var(--color-text-muted)]">
                  {saved}
                </bdi>
              </span>
            </label>
            <label className="flex items-center gap-2 text-sm">
              <input
                type="radio"
                name="meet-link-source"
                checked={!useSaved}
                onChange={() => setUseSaved(false)}
                data-testid="switch-paste-other"
              />
              <span className="font-medium text-[var(--color-text)]">{t("switch.pasteOther")}</span>
            </label>
          </fieldset>
        ) : null}

        {pasting && !venue.isPending ? (
          <MeetLinkField value={draft} onChange={setDraft} label={t("switch.pasteLabel")} guide={false} optional />
        ) : null}

        {offerCreate && !venue.isPending ? (
          <Button
            type="button"
            variant="outline"
            loading={creating}
            disabled={save.isPending}
            onClick={() => void createAndSwitch()}
            data-testid="switch-create-now"
          >
            <Wand2 aria-hidden />
            {t("meetLink.createNow")}
          </Button>
        ) : null}
        {notConnectedLine && !venue.isPending ? (
          <p className="text-xs text-[var(--color-text-muted)]" data-testid="switch-not-connected">
            {t("meetLink.notConnectedLive")}
          </p>
        ) : null}

        <label className="flex items-center gap-2 text-sm text-[var(--color-text)]">
          <input
            type="checkbox"
            checked={alsoNext}
            onChange={(e) => setAlsoNext(e.target.checked)}
            data-testid="switch-also-next"
          />
          {t("switch.alsoNext")}
        </label>

        {error ? (
          <p className="text-sm text-red-600" role="alert">
            {error}
          </p>
        ) : null}

        <div className="flex flex-wrap justify-end gap-2">
          <Button type="button" variant="secondary" onClick={() => onOpenChange(false)}>
            {t("common.cancel")}
          </Button>
          <Button type="submit" disabled={!ready || venue.isPending} loading={save.isPending} data-testid="switch-confirm">
            <Video aria-hidden />
            {t("switch.confirmButton")}
          </Button>
        </div>
      </form>
    </Modal>
  );
}

/**
 * Full-screen notice for everyone in the room after a switch to Meet.
 * W4: for the one who switched, `notice` carries the answer's `meet_open`
 * lines (the room could not be opened, or Afifa no longer manages it);
 * «أعيدي الربط» opens in another tab so «انتقلي الآن» stays.
 */
export function VenueChangedNotice({
  onGo,
  busy = false,
  notice = null,
}: {
  onGo: () => void;
  busy?: boolean;
  notice?: StartNotice | null;
}) {
  const { t } = useTranslation();
  return (
    <div
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="venue-changed-title"
      data-testid="venue-changed-notice"
      className="fixed inset-0 z-[200] flex items-center justify-center bg-black/60 px-4"
    >
      <div className="w-full max-w-sm rounded-2xl bg-[var(--color-surface)] p-6 text-center shadow-xl">
        <Video className="mx-auto size-12 text-[var(--color-primary)]" aria-hidden />
        <h2 id="venue-changed-title" className="mt-3 text-xl font-bold text-[var(--color-text)]">
          {t("switch.notice")}
        </h2>
        <p className="mt-2 text-sm text-[var(--color-text-muted)]">{t("switch.noticeHint")}</p>
        {notice ? (
          <div className="mt-4">
            <StartNotices notice={notice} reconnectInNewTab />
          </div>
        ) : null}
        <Button type="button" size="xl" fullWidth className="mt-5" loading={busy} onClick={onGo} data-testid="venue-changed-go">
          {t("switch.goNow")}
        </Button>
      </div>
    </div>
  );
}
