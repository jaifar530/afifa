// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-008: «مساحة التسجيلات» on the admin settings page: how much of the
// recordings limit is used (finished recordings plus an estimate for running
// ones, as the server counts it before it allows a new recording).

import { useTranslation } from "react-i18next";
import { PageCard } from "../layout/PageCard";
import { useRecordingUsage, type RecordingUsage } from "@/data/recordings";
import { formatBytes } from "@/lib/recordingFormat";
import { cn } from "@/lib/utils";

function isUsage(v: unknown): v is RecordingUsage {
  const u = v as Partial<RecordingUsage> | null;
  return (
    !!u &&
    typeof u.used_bytes === "number" &&
    typeof u.limit_bytes === "number" &&
    typeof u.count === "number" &&
    typeof u.running === "number"
  );
}

export function RecordingUsageCard() {
  const { t, i18n } = useTranslation();
  const lang = i18n.language || "ar";
  const query = useRecordingUsage();
  const usage = isUsage(query.data) ? query.data : null;
  const pct = usage && usage.limit_bytes > 0 ? Math.min(100, (usage.used_bytes / usage.limit_bytes) * 100) : 100;

  return (
    <PageCard className="mt-4" data-testid="recording-usage-card">
      <h2 className="text-base font-semibold text-[var(--color-text)]">{t("recording.usageTitle")}</h2>
      {query.isError ? (
        <p className="mt-2 text-sm text-red-600" role="alert">
          {t("recording.usageError")}
        </p>
      ) : usage ? (
        <>
          <p className="mt-2 text-sm text-[var(--color-text)]" data-testid="recording-usage-line">
            {t("recording.usageLine", {
              used: formatBytes(usage.used_bytes, lang),
              limit: formatBytes(usage.limit_bytes, lang),
            })}
          </p>
          <div
            className="mt-2 h-2 w-full overflow-hidden rounded-full bg-gray-100"
            role="progressbar"
            aria-label={t("recording.usageTitle")}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={Math.round(pct)}
          >
            <div
              className={cn("h-full rounded-full", pct >= 90 ? "bg-red-600" : "bg-[var(--color-primary)]")}
              style={{ width: `${pct}%` }}
            />
          </div>
          <p className="mt-2 text-sm text-[var(--color-text-muted)]">
            {t("recording.usageCounts", { count: usage.count, running: usage.running })}
          </p>
          <p className="mt-1 text-xs text-[var(--color-text-muted)]">{t("recording.usageHelp")}</p>
        </>
      ) : null}
    </PageCard>
  );
}
