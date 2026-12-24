// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-047: «تسليم» (plan 3.2). A held certificate exists, has its number and
// can be printed and checked, but the student sees nothing of it until it is
// handed over. Handing over is for a selection, a whole series or (platform
// team) a whole مقرر; every student gets an in-app notice, and an e-mail when
// the box is ticked. At most 40 certificate e-mails may wait at once (plan
// 3.4): beyond that the box is off and locked.

import { useEffect, useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Modal } from "../ui/Modal";
import { Button } from "../ui/Button";
import { releaseCertificates } from "../../data/certificates";
import { certificateErrorMessage } from "../../lib/certificateErrors";
import { certificateKeys } from "../../lib/queryKeys";
import { CERTIFICATE_EMAIL_LIMIT, type ReleaseBody } from "../../lib/certificates";

/** What is handed over: chosen rows, every held certificate of a series, or of a مقرر. */
export type ReleaseRequest =
  | { kind: "ids"; ids: string[] }
  | { kind: "room"; roomId: string; name: string; count: number }
  | { kind: "course"; courseId: string; name: string; count: number };

function countOf(r: ReleaseRequest): number {
  return r.kind === "ids" ? r.ids.length : r.count;
}

function bodyOf(r: ReleaseRequest, sendEmail: boolean): ReleaseBody {
  switch (r.kind) {
    case "ids":
      return { ids: r.ids, send_email: sendEmail };
    case "room":
      return { room_id: r.roomId, send_email: sendEmail };
    case "course":
      return { course_id: r.courseId, send_email: sendEmail };
  }
}

/** True when this many more e-mails would pass the limit. */
export function overEmailLimit(count: number, waiting: number | undefined, limit = CERTIFICATE_EMAIL_LIMIT): boolean {
  return count + (waiting ?? 0) > limit;
}

export function ReleaseCertificatesDialog({
  request,
  emailsWaiting,
  emailLimit = CERTIFICATE_EMAIL_LIMIT,
  onClose,
  onDone,
}: {
  request: ReleaseRequest | null;
  /** Certificate e-mails queued and not sent yet (the list answer's `certificate_emails_waiting`). */
  emailsWaiting?: number;
  emailLimit?: number;
  onClose: () => void;
  onDone: (message: string) => void;
}) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const count = request ? countOf(request) : 0;
  const tooMany = overEmailLimit(count, emailsWaiting, emailLimit);
  const [sendEmail, setSendEmail] = useState(!tooMany);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  // A new request starts with the box ticked when the e-mails fit.
  useEffect(() => {
    setSendEmail(!tooMany);
    setError(null);
  }, [request, tooMany]);

  function close() {
    setError(null);
    onClose();
  }

  async function submit() {
    if (!request || count === 0) return;
    setBusy(true);
    setError(null);
    try {
      const r = await releaseCertificates(bodyOf(request, sendEmail && !tooMany));
      await qc.invalidateQueries({ queryKey: certificateKeys.all });
      const done = t("certificates.release.done", { count: r.released });
      onDone(r.skipped > 0 ? `${done} ${t("certificates.release.skipped", { count: r.skipped })}` : done);
      close();
    } catch (err) {
      setError(certificateErrorMessage(t, err));
    } finally {
      setBusy(false);
    }
  }

  const intro =
    request?.kind === "room"
      ? t("certificates.release.bodyRoom", { count, name: request.name })
      : request?.kind === "course"
        ? t("certificates.release.bodyCourse", { count, name: request.name })
        : t("certificates.release.body", { count });

  return (
    <Modal open={!!request} title={t("certificates.release.title")} onClose={close}>
      {request ? (
        <div className="space-y-4" data-testid="release-dialog">
          <p className="text-sm font-medium leading-relaxed text-[var(--color-text)]" data-testid="release-count">
            {intro}
          </p>
          <p className="text-sm leading-relaxed text-[var(--color-text-muted)]">{t("certificates.release.what")}</p>
          <p className="text-xs leading-relaxed text-[var(--color-text-muted)]">{t("certificates.release.noTakeBack")}</p>
          <label className="flex items-start gap-2 text-sm">
            <input
              type="checkbox"
              className="mt-0.5 size-4 accent-[var(--color-primary)]"
              checked={sendEmail && !tooMany}
              disabled={tooMany || busy}
              onChange={(e) => setSendEmail(e.target.checked)}
              data-testid="release-email"
            />
            <span>
              {t("certificates.release.email")}
              {/* AF-069: the box starts ticked, so the window says that e-mails go out, and how many. */}
              {!tooMany && count > 0 ? (
                <span className="mt-0.5 block text-xs text-[var(--color-text-muted)]" aria-live="polite" data-testid="release-email-count">
                  {t("certificates.issue.emailCount", { count: sendEmail ? count : 0 })}
                </span>
              ) : null}
            </span>
          </label>
          {tooMany ? (
            <p
              className="rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs text-amber-900"
              role="note"
              data-testid="release-email-limit"
            >
              {t("certificates.release.emailLimit")}
            </p>
          ) : null}
          {error ? (
            <p className="text-sm text-red-600" role="alert">
              {error}
            </p>
          ) : null}
          <div className="flex flex-wrap justify-end gap-2">
            <Button type="button" variant="outline" onClick={close}>
              {t("common.cancel")}
            </Button>
            <Button
              type="button"
              loading={busy}
              disabled={count === 0}
              onClick={() => void submit()}
              data-testid="release-confirm"
            >
              {t("certificates.release.confirm")}
            </Button>
          </div>
        </div>
      ) : null}
    </Modal>
  );
}
