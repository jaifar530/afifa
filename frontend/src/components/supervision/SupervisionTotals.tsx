// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 4: her teachers taken together (the supervisor's home).

import { useTranslation } from "react-i18next";
import type { TeachersTotals } from "../../data/supervision";

export function SupervisionTotals({ totals }: { totals: TeachersTotals }) {
  const { t } = useTranslation();
  const items = [
    { key: "teachers", label: t("supervision.totals.teachers"), value: totals.teachers },
    { key: "rooms", label: t("supervision.totals.rooms"), value: totals.rooms },
    { key: "students", label: t("supervision.totals.students"), value: totals.students },
    { key: "sessions_week", label: t("supervision.totals.sessionsWeek"), value: totals.sessions_week },
  ];
  return (
    <dl className="grid grid-cols-2 gap-3 lg:grid-cols-4" data-testid="supervision-totals">
      {items.map((s) => (
        <div key={s.key} className="min-w-0 rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-4 shadow-sm">
          <dt className="text-sm text-[var(--color-text-muted)]">{s.label}</dt>
          <dd className="mt-1 text-2xl font-bold" style={{ color: "var(--color-gold-text)" }} data-testid={`total-${s.key}`}>
            {s.value}
          </dd>
        </div>
      ))}
    </dl>
  );
}
