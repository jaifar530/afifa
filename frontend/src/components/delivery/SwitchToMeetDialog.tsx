// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030 (plan 4.3): «التحويل إلى Google Meet» during a حلقة. The series'
// saved link or a pasted one, «للحلقات القادمة أيضًا» (off: the switch is for
// this حلقة only), then `PUT /api/sessions/{id}/venue`. The server tells
// everyone in the room (`venue-changed`) and closes the room a minute later.

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { Video } from "lucide-react";
import { Modal } from "../ui/Modal";
import { Button } from "../ui/Button";
import { useSessionVenue, useSetSessionVenue } from "../../data/venue";
import { normalizeMeetLink } from "../../lib/meetLink";
import type { SessionVenueSettings } from "../../types";
import { MeetLinkField } from "./MeetLinkField";

export interface SwitchToMeetDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  sessionId: string;
  roomId: string | undefined;
  /** After the switch: the join code (the notice sends people through the link). */
  onSwitched: (result: SessionVenueSettings) => void;
}

export function SwitchToMeetDialog({ open, onOpenChange, sessionId, roomId, onSwitched }: SwitchToMeetDialogProps) {
  const { t } = useTranslation();
  const venue = useSessionVenue(sessionId, open);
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

/** Full-screen notice for everyone in the room after a switch to Meet. */
export function VenueChangedNotice({ onGo, busy = false }: { onGo: () => void; busy?: boolean }) {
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
        <Button type="button" size="xl" fullWidth className="mt-5" loading={busy} onClick={onGo} data-testid="venue-changed-go">
          {t("switch.goNow")}
        </Button>
      </div>
    </div>
  );
}
