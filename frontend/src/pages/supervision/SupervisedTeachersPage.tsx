// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 4: «أميراتي» (`/supervision/teachers`). A supervisor sees the
// teachers assigned to her; the admin sees every teacher, or one supervisor's
// with `?supervisor_id=`. AF-065 phase 2: with her own id it is «أميراتي» of a
// مشرفة المنصة.

import { useMemo } from "react";
import { useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { UserRoundSearch } from "lucide-react";
import { PageShell } from "../../components/layout/PageShell";
import { EmptyState } from "../../components/ui/EmptyState";
import { TeacherCardView } from "../../components/supervision/TeacherCardView";
import { sortForHome, useSupervisedTeachers } from "../../data/supervision";
import { can } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";

export function SupervisedTeachersPage() {
  const { t } = useTranslation();
  const user = useAuthStore((s) => s.user);
  const [params] = useSearchParams();
  const isAdmin = can(user, "scope_all");
  const supervisorId = isAdmin ? params.get("supervisor_id") ?? undefined : undefined;
  const query = useSupervisedTeachers(supervisorId);
  const cards = useMemo(() => sortForHome(query.data?.teachers ?? []), [query.data]);
  const hers = !isAdmin || (!!supervisorId && supervisorId === user?.id);
  const title = hers ? t("supervision.teachers.title") : t("supervision.teachers.adminTitle");

  return (
    <PageShell
      helpScreen="supervision-teachers"
      breadcrumb={[{ label: t("nav.home"), to: "/" }, { label: title }]}
      title={title}
      description={t("supervision.teachers.subtitle")}
      contentClassName="space-y-6"
    >
      {query.isPending ? (
        <div className="flex justify-center py-8">
          <div className="h-8 w-8 animate-spin rounded-full border-4 border-[var(--color-primary)] border-t-transparent" />
        </div>
      ) : query.isError ? (
        <p className="text-sm text-red-600" role="alert">
          {t("supervision.home.loadError")}
        </p>
      ) : cards.length === 0 ? (
        <EmptyState
          icon={<UserRoundSearch className="h-8 w-8" aria-hidden />}
          title={title}
          description={t("supervision.home.noTeachers")}
        />
      ) : (
        <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
          {cards.map((c) => (
            <TeacherCardView key={c.id} card={c} />
          ))}
        </div>
      )}
    </PageShell>
  );
}
