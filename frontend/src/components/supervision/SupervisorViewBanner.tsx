// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 4: «تعرضين حلقة الأميرة …». A supervisor on a page of one of
// her teachers' halaqat; the page's actions follow the halaqah's
// `capabilities` (phase 5: organising while the admin's `supervisor_manage`
// switch is on; never grading). Phase 5 also marks her teachers' records as
// view only on the recitations and progress pages.

import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Eye } from "lucide-react";
import { useAuthStore } from "../../stores/authStore";
import { can } from "../../lib/permissions";

interface SupervisorViewBannerProps {
  teacherId: string | null | undefined;
  /** The room page knows it; the session page does not. */
  teacherName?: string | null;
  kind: "room" | "session";
}

/** Shown to a supervisor (not the admin) on a halaqah that is not her own. */
export function SupervisorViewBanner({ teacherId, teacherName, kind }: SupervisorViewBannerProps) {
  const { t } = useTranslation();
  const user = useAuthStore((s) => s.user);
  if (!user || !teacherId || teacherId === user.id) return null;
  if (!can(user, "supervision_view") || can(user, "scope_all")) return null;
  return (
    <div
      className="flex flex-wrap items-center justify-between gap-2 rounded-2xl border border-[#5B5FC7]/30 bg-[#5B5FC7]/10 px-4 py-3 text-sm text-[var(--color-text)]"
      role="status"
      data-testid="supervisor-view-banner"
    >
      <span className="inline-flex min-w-0 items-center gap-2">
        <Eye className="h-4 w-4 shrink-0" aria-hidden />
        {kind === "room"
          ? t("supervision.banner.room", { name: teacherName ?? "" })
          : t("supervision.banner.session")}
      </span>
      <Link
        to={`/supervision/teachers/${teacherId}`}
        className="font-medium text-[var(--color-primary)] underline-offset-4 hover:underline"
      >
        {t("supervision.banner.teacherPage")}
      </Link>
    </div>
  );
}

/**
 * AF-019 phase 5: on the recitations and progress pages, a supervisor (not
 * the admin) who sees records graded by her teachers: view only.
 */
export function SupervisorRecordsBanner({
  kind,
  graderIds,
}: {
  kind: "recitations" | "progress";
  /** Who graded the records on the page. */
  graderIds: readonly (string | null | undefined)[];
}) {
  const { t } = useTranslation();
  const user = useAuthStore((s) => s.user);
  if (!user || !can(user, "supervision_view") || can(user, "scope_all")) return null;
  if (!graderIds.some((g) => !!g && g !== user.id)) return null;
  return (
    <div
      className="flex items-center gap-2 rounded-2xl border border-[#5B5FC7]/30 bg-[#5B5FC7]/10 px-4 py-3 text-sm text-[var(--color-text)]"
      role="status"
      data-testid="supervisor-records-banner"
    >
      <Eye className="h-4 w-4 shrink-0" aria-hidden />
      {t(`supervision.banner.${kind}`)}
    </div>
  );
}
