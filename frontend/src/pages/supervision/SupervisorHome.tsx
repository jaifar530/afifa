// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 4: the supervisor's home (`/` for a supervisor). Totals over
// her teachers, a card per teacher (those that need a look first), and her
// own halaqat if she teaches. Phase 5: a "live now" card first, with
// «استماع» on her teachers' sessions and «انضم» on her own.

import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { PageShell } from "../../components/layout/PageShell";
import { WhatsNewStrip } from "../../components/home/WhatsNewStrip";
import { TeachingRemindersBanner } from "../../components/attendance/TeachingRemindersBanner";
import { LiveNowDashboardCard } from "../../components/home/LiveNowDashboardCard";
import { MyTeachersSection } from "../../components/supervision/MyTeachersSection";
import { useSupervisedTeachers } from "../../data/supervision";
import { useRoomsList } from "../../data/rooms";
import type { Room, User } from "../../types";
import { StartHereCard } from "../../components/home/StartHereCard";
import { useStartHere } from "../../hooks/useStartHere";

export function SupervisorHome({ user, homeGreeting }: { user: User; homeGreeting: string }) {
  const { t } = useTranslation();
  const query = useSupervisedTeachers();
  const ownRooms = useRoomsList(
    `supervisor-own-${user.id}`,
    { active: true, limit: 100 },
    { select: (items: Room[]) => items.filter((r) => r.teacher_id === user.id) },
  );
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

      <MyTeachersSection query={query} hideEmpty={startHere.shown} />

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
