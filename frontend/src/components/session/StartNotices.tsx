// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-039 / AF-035: the lines a start may bring (see `lib/startNotices.ts`).

import { useTranslation } from "react-i18next";
import { Link } from "react-router-dom";
import { AlertTriangle, Info, Unplug } from "lucide-react";
import type { StartNotice } from "../../lib/startNotices";

/**
 * `reconnectInNewTab`: on the join page the Meet button must stay where it is,
 * so «أعيدي الربط» opens the profile in another tab there.
 */
export function StartNotices({
  notice,
  onClose,
  reconnectInNewTab = false,
}: {
  notice: StartNotice | null;
  onClose?: () => void;
  reconnectInNewTab?: boolean;
}) {
  const { t } = useTranslation();
  if (!notice) return null;
  const title = notice.endedPrevious?.title?.trim();
  return (
    <div className="w-full min-w-0 space-y-2 text-start" data-testid="start-notices">
      {notice.endedPrevious ? (
        <p
          className="flex items-start gap-2 rounded-lg border border-amber-200 bg-amber-50 px-4 py-3 text-sm text-amber-950"
          role="status"
          data-testid="start-notice-previous-ended"
        >
          <Info className="mt-0.5 size-4 shrink-0" aria-hidden />
          <span className="min-w-0 break-words">
            {title ? t("session.previousEnded", { title }) : t("session.previousEndedUntitled")}
          </span>
        </p>
      ) : null}
      {notice.meetOpenFailed ? (
        <p
          className="flex items-start gap-2 rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-900"
          role="alert"
          data-testid="start-notice-open-failed"
        >
          <AlertTriangle className="mt-0.5 size-4 shrink-0" aria-hidden />
          <span className="min-w-0 break-words">{t("meetLink.openFailed")}</span>
        </p>
      ) : null}
      {notice.meetOpenUnmanaged ? (
        <div
          className="flex items-start gap-2 rounded-lg border border-red-200 bg-red-50 px-4 py-3 text-sm text-red-900"
          role="alert"
          data-testid="start-notice-unmanaged"
        >
          <Unplug className="mt-0.5 size-4 shrink-0" aria-hidden />
          <div className="min-w-0 space-y-1">
            <p className="break-words">{t("meetLink.openUnmanaged")}</p>
            <Link
              to="/profile"
              className="inline-block font-medium underline"
              data-testid="start-notice-reconnect"
              {...(reconnectInNewTab ? { target: "_blank", rel: "noopener noreferrer" } : {})}
            >
              {t("googleConnection.reconnect")}
            </Link>
          </div>
        </div>
      ) : null}
      {onClose ? (
        <button type="button" className="text-xs font-medium underline" onClick={onClose} data-testid="start-notices-close">
          {t("common.close")}
        </button>
      ) : null}
    </div>
  );
}
