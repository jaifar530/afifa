// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 (build notes 1.6, 1.8 W2): the approval of an أميرة's series. The
// badge («بانتظار موافقة مشرفة الأميرات», «أُعيدت للتعديل» with its note,
// «معتمدة») shows only on a series that was ever under approval (`approval`
// not null). Approve / return («إعادة للتعديل» asks for a note, 1..500
// characters) for the admin, مشرفة المنصة and her مشرفة; used on the series
// card and on «حلقات الأميرات».

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Badge } from "../ui/Badge";
import { Button } from "../ui/Button";
import { cn } from "@/lib/utils";
import { APPROVAL_NOTE_MAX, courseErrorText, useSeriesApproval, type SeriesApproval } from "../../data/courses";

const BADGE_CLASS: Record<SeriesApproval, string> = {
  pending: "border-amber-200 bg-amber-50 text-amber-900",
  returned: "border-red-200 bg-red-50 text-red-800",
  approved: "border-[#1B5E20]/30 bg-[#E8F5E9] text-[#1B5E20]",
};

/** The approval badge; `overdue` (pending while teaching runs) is red. */
export function ApprovalBadge({ approval, overdue = false }: { approval: SeriesApproval | null | undefined; overdue?: boolean }) {
  const { t } = useTranslation();
  if (!approval) return null;
  return (
    <Badge
      variant="outline"
      className={cn(overdue ? "border-red-300 bg-red-50 text-red-800" : BADGE_CLASS[approval])}
      data-testid="approval-badge"
      data-approval={approval}
    >
      {t(`courses.approval.${approval}`)}
    </Badge>
  );
}

/** Approve / return a pending series. */
export function SeriesApprovalActions({ seriesId, onDone }: { seriesId: string; onDone?: (decision: "approve" | "return") => void }) {
  const { t } = useTranslation();
  const [returning, setReturning] = useState(false);
  const [note, setNote] = useState("");
  const [error, setError] = useState<string | null>(null);
  const decide = useSeriesApproval(
    (_s, decision) => {
      setError(null);
      setReturning(false);
      setNote("");
      onDone?.(decision);
    },
    (message, err) => setError(courseErrorText(t, err, message)),
  );

  function send(decision: "approve" | "return") {
    setError(null);
    if (decision === "return") {
      const text = note.trim();
      if (!text) {
        setError(t("courses.approval.noteRequired"));
        return;
      }
      if (text.length > APPROVAL_NOTE_MAX) {
        setError(t("courses.approval.noteTooLong", { max: APPROVAL_NOTE_MAX }));
        return;
      }
      decide.mutate({ id: seriesId, decision: "return", note: text });
      return;
    }
    decide.mutate({ id: seriesId, decision: "approve" });
  }

  return (
    <div className="mt-3 space-y-2" data-testid="approval-actions">
      {returning ? (
        <label className="block text-sm font-medium text-[var(--color-text)]">
          {t("courses.approval.returnNote")}
          <textarea
            className="mt-1 block min-h-16 w-full rounded-xl border border-gray-200 bg-white p-3 text-base md:text-sm"
            value={note}
            maxLength={APPROVAL_NOTE_MAX}
            onChange={(e) => setNote(e.target.value)}
          />
        </label>
      ) : null}
      {error ? (
        <p className="text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}
      <div className="flex flex-wrap gap-2">
        {returning ? (
          <>
            <Button type="button" size="sm" variant="outline" className="text-red-700" disabled={decide.isPending} onClick={() => send("return")}>
              {t("courses.approval.returnSend")}
            </Button>
            <Button
              type="button"
              size="sm"
              variant="ghost"
              onClick={() => {
                setReturning(false);
                setError(null);
              }}
            >
              {t("common.cancel")}
            </Button>
          </>
        ) : (
          <>
            <Button type="button" size="sm" disabled={decide.isPending} onClick={() => send("approve")}>
              {t("courses.approval.approve")}
            </Button>
            <Button type="button" size="sm" variant="outline" className="text-red-700" onClick={() => setReturning(true)}>
              {t("courses.approval.return")}
            </Button>
          </>
        )}
      </div>
    </div>
  );
}
