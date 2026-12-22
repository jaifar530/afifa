// SPDX-License-Identifier: AGPL-3.0-or-later

// «أميراتها» on the page of a مشرفة الأميرات, and since AF-065 phase 2 of a
// مشرفة المنصة: who is assigned to her, each with a link, and the way to
// «الإشراف», where أميرات are assigned.

import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { useSupervisedTeachers } from "../../data/supervision";
import { PageCard } from "../layout/PageCard";

export function AssignedTeachersCard({ supervisorId }: { supervisorId: string }) {
  const { t } = useTranslation();
  const query = useSupervisedTeachers(supervisorId);
  const teachers = query.data?.teachers ?? [];
  return (
    <PageCard data-testid="assigned-teachers">
      <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
        <h2 className="text-lg font-semibold text-[var(--color-text)]">
          {t("users.supervisor.teachersLink")}
          {query.data ? ` (${teachers.length})` : null}
        </h2>
        <Link to="/admin/supervision" className="text-sm text-[var(--color-primary)] underline-offset-4 hover:underline">
          {t("users.supervisor.assignLink")}
        </Link>
      </div>
      {query.isError ? (
        <p className="text-sm text-red-600" role="alert">
          {t("supervision.board.loadError")}
        </p>
      ) : query.isPending ? null : teachers.length === 0 ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("supervision.board.emptyColumn")}</p>
      ) : (
        <ul className="flex flex-wrap gap-2">
          {teachers.map((teacher) => (
            <li key={teacher.id}>
              <Link
                to={`/supervision/teachers/${teacher.id}`}
                className="inline-flex rounded-full border border-gray-200 bg-[var(--color-bg)] px-3 py-1 text-sm text-[var(--color-text)] hover:border-[var(--color-primary)]"
              >
                {teacher.name}
              </Link>
            </li>
          ))}
        </ul>
      )}
    </PageCard>
  );
}
