// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-065 phase 2: the switch at the top of a مشرفة المنصة's home, and its two
// other areas. «حلقاتي» is what an أميرة sees, for the groups she teaches
// herself; «أميراتي» is what a مشرفة الأميرات sees, for the أميرات assigned to
// her. The switch changes what she sees, not what she may do. Everything here
// asks for hers only: the plain lists are the whole platform's for her role.

import { useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { LayoutDashboard, UserRoundSearch, UsersRound, type LucideIcon } from "lucide-react";
import type { User } from "../../types";
import { useLiveSessions } from "../../contexts/LiveSessionsContext";
import { useTeachingReminders } from "../../data/attendance";
import { useSupervisedTeachers } from "../../data/supervision";
import { useStartHere } from "../../hooks/useStartHere";
import { myTeachersHref, readWorkArea, storeWorkArea, type WorkArea } from "../../lib/workAreas";
import { MyTeachersSection } from "../supervision/MyTeachersSection";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "../ui/tabs";
import { LiveNowDashboardCard } from "./LiveNowDashboardCard";
import { MyHalaqatSection } from "./MyHalaqatSection";
import { StartHereCard } from "./StartHereCard";

const AREAS: Record<WorkArea, { labelKey: string; icon: LucideIcon }> = {
  platform: { labelKey: "home.workAreas.platform", icon: LayoutDashboard },
  teaching: { labelKey: "home.workAreas.teaching", icon: UsersRound },
  supervising: { labelKey: "home.workAreas.supervising", icon: UserRoundSearch },
};

/**
 * The three areas as tabs; `platform` is the staff dashboard. A remembered
 * area she no longer has (her last group archived) falls back to it.
 */
export function StaffWorkAreas({
  user,
  areas,
  platform,
}: {
  user: User;
  areas: WorkArea[];
  platform: ReactNode;
}) {
  const { t, i18n } = useTranslation();
  const [chosen, setChosen] = useState<string | null>(() => readWorkArea(user.id));
  const area = areas.find((a) => a === chosen) ?? "platform";
  const teaches = areas.includes("teaching");
  // Attendance she has not confirmed waits in «حلقاتي»: its number is on the
  // tab, so it is seen from the other areas too.
  const open = useTeachingReminders(teaches).data?.open_attendance.length ?? 0;

  return (
    <Tabs
      value={area}
      dir={(i18n.language || "ar").startsWith("ar") ? "rtl" : "ltr"}
      onValueChange={(v) => {
        const next = v as WorkArea;
        setChosen(next);
        storeWorkArea(user.id, next);
      }}
    >
      <TabsList
        aria-label={t("home.workAreas.label")}
        data-testid="work-areas"
        className="h-auto gap-1 rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-1.5 shadow-sm"
      >
        {areas.map((a) => {
          const { labelKey, icon: Icon } = AREAS[a];
          return (
            <TabsTrigger
              key={a}
              value={a}
              className="min-h-11 min-w-0 flex-col gap-1 rounded-xl px-1.5 py-2 text-xs font-semibold data-[state=active]:bg-[var(--color-primary)] data-[state=active]:text-white sm:flex-row sm:gap-2 sm:px-3 sm:text-sm"
            >
              <Icon className="size-4 shrink-0" aria-hidden />
              <span className="flex max-w-full min-w-0 items-center gap-1.5">
                <span className="min-w-0 text-center leading-tight whitespace-normal">{t(labelKey)}</span>
                {a === "teaching" && open > 0 ? (
                  <span
                    className="inline-flex min-w-5 items-center justify-center rounded-full bg-[var(--color-gold)] px-1.5 text-xs font-bold text-[#1A1A1A]"
                    data-testid="work-area-open-attendance"
                  >
                    <span aria-hidden>{open}</span>
                    <span className="sr-only">{t("home.workAreas.openAttendance", { count: open })}</span>
                  </span>
                ) : null}
              </span>
            </TabsTrigger>
          );
        })}
      </TabsList>
      <TabsContent value="platform" className="space-y-8 pt-6">
        {platform}
      </TabsContent>
      {teaches ? (
        <TabsContent value="teaching" className="space-y-8 pt-6">
          <TeachingArea user={user} />
        </TabsContent>
      ) : null}
      {areas.includes("supervising") ? (
        <TabsContent value="supervising" className="space-y-8 pt-6">
          <SupervisingArea user={user} />
        </TabsContent>
      ) : null}
    </Tabs>
  );
}

/** «حلقاتي»: the أميرة's first steps for her own groups, her running حلقة, then her block. */
function TeachingArea({ user }: { user: User }) {
  const startHere = useStartHere("teaching");
  const { sessions } = useLiveSessions();
  return (
    <>
      <StartHereCard state={startHere} />
      <LiveNowDashboardCard sessions={sessions.filter((s) => s.teacher_id === user.id)} />
      <MyHalaqatSection user={user} />
    </>
  );
}

/** «أميراتي»: the running حلقات of her أميرات, their totals and a card each. */
function SupervisingArea({ user }: { user: User }) {
  const query = useSupervisedTeachers(user.id);
  const { sessions } = useLiveSessions();
  const hers = new Set((query.data?.teachers ?? []).map((c) => c.id));
  return (
    <>
      <LiveNowDashboardCard sessions={sessions.filter((s) => hers.has(s.teacher_id))} />
      <MyTeachersSection query={query} allHref={myTeachersHref(user.id)} />
    </>
  );
}
