// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 4: the supervisor's home (`/` for a supervisor). Totals over
// her teachers, a card per teacher (those that need a look first), and her
// own halaqat if she teaches. Phase 5: a "live now" card first, with
// «استماع» on her teachers' sessions and «انضم» on her own.

import { useMemo } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { UserRoundSearch } from "lucide-react";
import { PageShell } from "../../components/layout/PageShell";
import { EmptyState } from "../../components/ui/EmptyState";
import { WhatsNewStrip } from "../../components/home/WhatsNewStrip";
import { TeachingRemindersBanner } from "../../components/attendance/TeachingRemindersBanner";
import { LiveNowDashboardCard } from "../../components/home/LiveNowDashboardCard";
import { SupervisionTotals } from "../../components/supervision/SupervisionTotals";
import { TeacherCardView } from "../../components/supervision/TeacherCardView";
import { teacherNeedsAttention, useSupervisedTeachers, type TeacherCard } from "../../data/supervision";
import { useRoomsList } from "../../data/rooms";
import type { Room, User } from "../../types";
import { StartHereCard } from "../../components/home/StartHereCard";
import { useStartHere } from "../../hooks/useStartHere";

/** Teachers that need a look first, then by name. */
export function sortForHome(cards: TeacherCard[], now: Date = new Date()): TeacherCard[] {
  const weight = (c: TeacherCard) => {
    const look = teacherNeedsAttention(c, now);
    return look.quiet || look.pending ? 0 : 1;
  };
  return [...cards].sort((a, b) => weight(a) - weight(b) || a.name.localeCompare(b.name));
}

export function SupervisorHome({ user, homeGreeting }: { user: User; homeGreeting: string }) {
  const { t } = useTranslation();
  const query = useSupervisedTeachers();
  const ownRooms = useRoomsList(
    `supervisor-own-${user.id}`,
    { active: true, limit: 100 },
    { select: (items: Room[]) => items.filter((r) => r.teacher_id === user.id) },
  );
  const cards = useMemo(() => sortForHome(query.data?.teachers ?? []), [query.data]);
  // AF-050 (plan 4.4): «ابدئي من هنا» after the banner; while it is shown, no
  // zero totals and no «أميراتي» empty state (step 2 says the same).
  const startHere = useStartHere();

  return (
    <PageShell
      helpScreen="home"
      title={t("common.appName")}
      description={homeGreeting}
      meta={t("supervision.home.subtitle")}
      contentClassName="space-y-8"
    >
      {/* AF-024 phase D: a مشرفة who teaches gets her own banners too. */}
      <TeachingRemindersBanner role={user.role} />
      <StartHereCard state={startHere} />
      <WhatsNewStrip role="supervisor" />
      <LiveNowDashboardCard />

      {query.isPending ? (
        <div className="flex justify-center py-8">
          <div className="h-8 w-8 animate-spin rounded-full border-4 border-[var(--color-primary)] border-t-transparent" />
        </div>
      ) : query.isError || !query.data ? (
        <p className="text-sm text-red-600" role="alert">
          {t("supervision.home.loadError")}
        </p>
      ) : (
        <>
          {startHere.shown && query.data.totals.teachers === 0 ? null : (
            <section>
              <h2 className="mb-3 text-lg font-semibold text-[var(--color-text)]">{t("supervision.home.totalsTitle")}</h2>
              <SupervisionTotals totals={query.data.totals} />
            </section>
          )}

          {startHere.shown && cards.length === 0 ? null : (
          <section>
            <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
              <h2 className="text-lg font-semibold text-[var(--color-text)]">{t("supervision.home.myTeachers")}</h2>
              {cards.length > 0 ? (
                <Link
                  to="/supervision/teachers"
                  className="text-sm font-medium text-[var(--color-primary)] underline-offset-4 hover:underline"
                >
                  {t("supervision.home.allTeachers")}
                </Link>
              ) : null}
            </div>
            {cards.length === 0 ? (
              <EmptyState
                icon={<UserRoundSearch className="h-8 w-8" aria-hidden />}
                title={t("supervision.home.myTeachers")}
                description={t("supervision.home.noTeachers")}
              />
            ) : (
              <div className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
                {cards.map((c) => (
                  <TeacherCardView key={c.id} card={c} />
                ))}
              </div>
            )}
          </section>
          )}
        </>
      )}

      {(ownRooms.data?.length ?? 0) > 0 ? (
        <section data-testid="supervisor-own-rooms">
          <h2 className="mb-3 text-lg font-semibold text-[var(--color-text)]">{t("supervision.home.ownRooms")}</h2>
          <ul className="grid gap-3 sm:grid-cols-2">
            {ownRooms.data?.map((r) => (
              <li key={r.id}>
                <Link
                  to={`/rooms/${r.id}`}
                  className="flex min-w-0 items-center justify-between gap-2 rounded-2xl border border-gray-100 bg-[var(--color-surface)] px-4 py-3 shadow-sm hover:border-[var(--color-primary)]"
                >
                  <span className="truncate font-medium text-[var(--color-text)]">{r.name}</span>
                  <span className="shrink-0 text-xs text-[var(--color-text-muted)]">
                    {t("supervision.board.students", { count: r.enrolled_count })}
                  </span>
                </Link>
              </li>
            ))}
          </ul>
        </section>
      ) : null}
    </PageShell>
  );
}
