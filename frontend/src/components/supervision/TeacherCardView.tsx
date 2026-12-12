// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 4: one of her teachers with the figures of study 6.2, and a
// warning mark when the teacher needs a look (no session in 14 days, or join
// requests waiting).

import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { TriangleAlert } from "lucide-react";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { QUIET_DAYS, teacherNeedsAttention, type TeacherCard } from "../../data/supervision";

function Figure({ label, value }: { label: string; value: string | number }) {
  return (
    <div className="min-w-0">
      <dt className="truncate text-xs text-[var(--color-text-muted)]">{label}</dt>
      <dd className="text-sm font-semibold text-[var(--color-text)]">{value}</dd>
    </div>
  );
}

export function TeacherCardView({ card, now }: { card: TeacherCard; now?: Date }) {
  const { t } = useTranslation();
  const { medium } = useLocaleDate();
  const look = teacherNeedsAttention(card, now);
  const none = t("supervision.card.none");
  const reasons: string[] = [];
  if (look.quiet) {
    reasons.push(
      card.last_session_at ? t("supervision.card.quiet", { days: QUIET_DAYS }) : t("supervision.card.neverHeld"),
    );
  }
  if (look.pending) reasons.push(t("supervision.card.pending", { count: card.pending_count }));

  return (
    <article
      className="flex min-w-0 flex-col gap-3 rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-4 shadow-sm"
      data-testid={`teacher-card-${card.id}`}
    >
      <div className="flex items-start justify-between gap-2">
        <div className="min-w-0">
          <h3 className="truncate text-base font-semibold text-[var(--color-text)]">{card.full_name || card.name}</h3>
          <p className="truncate text-xs text-[var(--color-text-muted)]" dir="ltr">
            {card.email}
          </p>
        </div>
        {reasons.length > 0 ? (
          <span
            className="inline-flex shrink-0 items-center gap-1 rounded-full bg-amber-100 px-2 py-0.5 text-xs font-medium text-amber-900"
            role="img"
            aria-label={t("supervision.card.needsLook")}
            title={reasons.join(" · ")}
            data-testid="teacher-needs-look"
          >
            <TriangleAlert className="h-3.5 w-3.5" aria-hidden />
          </span>
        ) : null}
      </div>
      {reasons.length > 0 ? (
        <ul className="space-y-0.5 text-xs text-amber-900">
          {reasons.map((r) => (
            <li key={r}>{r}</li>
          ))}
        </ul>
      ) : null}
      <dl className="grid grid-cols-2 gap-x-3 gap-y-2 sm:grid-cols-3">
        <Figure label={t("supervision.card.rooms")} value={card.rooms_count} />
        <Figure label={t("supervision.card.students")} value={card.students_count} />
        <Figure label={t("supervision.totals.pending")} value={card.pending_count} />
        <Figure label={t("supervision.card.sessionsHeld")} value={card.sessions_held_30d} />
        <Figure label={t("supervision.card.sessionsCancelled")} value={card.sessions_cancelled_30d} />
        <Figure
          label={t("supervision.card.attendance")}
          value={card.attendance_rate_30d == null ? none : `${Math.round(card.attendance_rate_30d)}%`}
        />
        <Figure label={t("supervision.card.lastSession")} value={card.last_session_at ? medium(card.last_session_at) : none} />
        <Figure label={t("supervision.card.nextSession")} value={card.next_session_at ? medium(card.next_session_at) : none} />
      </dl>
      <Link
        to={`/supervision/teachers/${card.id}`}
        className="mt-auto self-start text-sm font-medium text-[var(--color-primary)] underline-offset-4 hover:underline"
        aria-label={t("supervision.card.openAria", { name: card.full_name || card.name })}
      >
        {t("supervision.card.open")}
      </Link>
    </article>
  );
}
