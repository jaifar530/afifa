// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 4, on its own since AF-065 phase 2: the totals over a مشرفة's
// أميرات and a card per أميرة (those that need a look first). On the home of a
// مشرفة الأميرات, and in «أميراتي» on the home of a مشرفة المنصة.

import { useMemo } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { UserRoundSearch } from "lucide-react";
import { EmptyState } from "../ui/EmptyState";
import { sortForHome, type useSupervisedTeachers } from "../../data/supervision";
import { SupervisionTotals } from "./SupervisionTotals";
import { TeacherCardView } from "./TeacherCardView";

export function MyTeachersSection({
  query,
  allHref = "/supervision/teachers",
  hideEmpty = false,
}: {
  query: ReturnType<typeof useSupervisedTeachers>;
  /** Where «كل أميراتي» leads. */
  allHref?: string;
  /** AF-050: no zero totals and no empty state while «ابدئي من هنا» says the same. */
  hideEmpty?: boolean;
}) {
  const { t } = useTranslation();
  const cards = useMemo(() => sortForHome(query.data?.teachers ?? []), [query.data]);

  if (query.isPending)
    return (
      <div className="flex justify-center py-8">
        <div className="h-8 w-8 animate-spin rounded-full border-4 border-[var(--color-primary)] border-t-transparent" />
      </div>
    );
  if (query.isError || !query.data)
    return (
      <p className="text-sm text-red-600" role="alert">
        {t("supervision.home.loadError")}
      </p>
    );
  return (
    <>
      {hideEmpty && query.data.totals.teachers === 0 ? null : (
        <section>
          <h2 className="mb-3 text-lg font-semibold text-[var(--color-text)]">{t("supervision.home.totalsTitle")}</h2>
          <SupervisionTotals totals={query.data.totals} />
        </section>
      )}

      {hideEmpty && cards.length === 0 ? null : (
        <section>
          <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
            <h2 className="text-lg font-semibold text-[var(--color-text)]">{t("supervision.home.myTeachers")}</h2>
            {cards.length > 0 ? (
              <Link
                to={allHref}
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
  );
}
