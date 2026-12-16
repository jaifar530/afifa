// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: «عناوين الحلقات» (study R6, D7). One row per حلقة of the
// series: its number, date and time, a title box (empty shows «الحلقة N»)
// and, for a حضوري series, the place of that حلقة. Rows stack on a phone.
// Saving titles sends only the rows that changed. A place change for all
// future حلقات or for one حلقة e-mails the students.

import { useEffect, useMemo, useState } from "react";
import { useLocation, useParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { Badge } from "../../components/ui/Badge";
import { Button } from "../../components/ui/Button";
import {
  courseErrorKey,
  useChangePlace,
  usePlaces,
  useSaveTitles,
  useSeriesSessions,
  type SeriesSession,
} from "../../data/courses";
import { formatSessionTime } from "../../lib/sessionTime";
import { can } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";
import { VideoGuideButton } from "../../components/help/VideoGuideButton";

const inputClass =
  "h-10 w-full min-w-0 rounded-xl border border-gray-200 bg-white px-3 text-base text-[var(--color-text)] md:text-sm";

/** Back to the page that opened it (her series, the course, the teacher page). */
function backTo(state: unknown, admin: boolean, t: (k: string) => string) {
  const from = (state as { from?: unknown } | null)?.from;
  if (typeof from === "string" && from.startsWith("/")) return { to: from, label: t("common.back") };
  return admin
    ? { to: "/admin/courses", label: t("courses.nav.courses") }
    : { to: "/my-series", label: t("courses.nav.mySeries") };
}

export function SeriesTitlesPage() {
  const { id = "" } = useParams<{ id: string }>();
  const { t, i18n } = useTranslation();
  const location = useLocation();
  const user = useAuthStore((s) => s.user);
  const query = useSeriesSessions(id);
  const data = query.data;
  const [titles, setTitles] = useState<Record<string, string>>({});
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const [allPlace, setAllPlace] = useState("");

  useEffect(() => {
    if (!data) return;
    setTitles(Object.fromEntries(data.sessions.map((s) => [s.id, s.title ?? ""])));
  }, [data]);

  const inPerson = data?.delivery_mode === "in_person";
  const places = usePlaces(data?.institution_code ?? null, Boolean(inPerson && data?.can_change_place));
  const placeOptions = useMemo(
    () =>
      (places.data?.places ?? []).filter(
        (p) => p.enabled && (!data?.institution_code || p.institution_code === data.institution_code),
      ),
    [places.data, data?.institution_code],
  );

  const onError = (m: string, err: unknown) => {
    const key = courseErrorKey(err);
    setMessage({ kind: "error", text: key ? t(key) : m });
  };
  const save = useSaveTitles(id, () => setMessage({ kind: "ok", text: t("courses.titles.saved") }), onError);
  const changePlace = useChangePlace(
    id,
    (notified) => setMessage({ kind: "ok", text: t("courses.titles.placeChanged", { n: notified }) }),
    onError,
  );

  const changed = (data?.sessions ?? []).filter((s) => (titles[s.id] ?? "") !== (s.title ?? ""));
  const now = Date.now();

  function onSave() {
    setMessage(null);
    if (changed.length === 0) return;
    save.mutate(changed.map((s) => ({ session_id: s.id, title: (titles[s.id] ?? "").trim() || null })));
  }

  function rowPlace(s: SeriesSession) {
    if (!data?.can_change_place || new Date(s.scheduled_at).getTime() <= now || s.status === "cancelled") {
      return <span className="text-sm text-[var(--color-text)]">{s.place_name ?? "—"}</span>;
    }
    return (
      <select
        className={inputClass}
        aria-label={t("courses.titles.placeOf", { n: s.sequence_no ?? "" })}
        value={s.place_id ?? data.place_id ?? ""}
        disabled={changePlace.isPending}
        onChange={(e) => {
          setMessage(null);
          // The series' own place clears the حلقة's override.
          const v = e.target.value;
          changePlace.mutate({ sessionId: s.id, place_id: v === data.place_id ? null : v });
        }}
      >
        {placeOptions.map((p) => (
          <option key={p.id} value={p.id}>
            {p.name_ar}
          </option>
        ))}
      </select>
    );
  }

  return (
    <PageShell
      helpScreen="series-titles"
      title={data ? t("courses.titles.titleOf", { name: data.name }) : t("courses.titles.title")}
      description={t("courses.titles.description")}
      backTo={backTo(location.state, can(user, "courses_manage"), t)}
    >
      {query.isPending ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      ) : query.isError || !data ? (
        <p className="text-sm text-red-600" role="alert">
          {t("courses.loadError")}
        </p>
      ) : (
        <>
          {inPerson && data.can_change_place ? (
            <PageCard data-testid="place-all">
              <div className="flex items-center gap-2">
                <h2 className="text-base font-semibold text-[var(--color-text)]">{t("courses.titles.placeAll")}</h2>
                {/* AF-042 */}
                <VideoGuideButton screen="my-series#place" compact />
              </div>
              <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("courses.titles.placeAllHint")}</p>
              <div className="mt-3 flex flex-col gap-2 sm:flex-row">
                <select className={inputClass} value={allPlace} onChange={(e) => setAllPlace(e.target.value)}>
                  <option value="">{t("courses.series.choosePlace")}</option>
                  {placeOptions.map((p) => (
                    <option key={p.id} value={p.id}>
                      {p.name_ar}
                    </option>
                  ))}
                </select>
                <Button
                  type="button"
                  disabled={!allPlace || changePlace.isPending}
                  onClick={() => {
                    setMessage(null);
                    changePlace.mutate({ place_id: allPlace });
                  }}
                >
                  {t("courses.titles.applyPlace")}
                </Button>
              </div>
            </PageCard>
          ) : null}

          {message ? (
            <p
              className={message.kind === "ok" ? "text-sm text-[#1B5E20]" : "text-sm text-red-600"}
              role={message.kind === "ok" ? "status" : "alert"}
            >
              {message.text}
            </p>
          ) : null}

          <PageCard padding="sm">
            <div
              className="hidden grid-cols-[4rem_minmax(10rem,1fr)_minmax(12rem,2fr)_minmax(10rem,1fr)] gap-3 border-b border-gray-100 pb-2 text-xs font-semibold text-[var(--color-text-muted)] md:grid"
              aria-hidden
            >
              <span>{t("courses.titles.number")}</span>
              <span>{t("courses.titles.when")}</span>
              <span>{t("courses.titles.titleColumn")}</span>
              <span>{inPerson ? t("courses.series.place") : ""}</span>
            </div>
            <ul className="divide-y divide-gray-100">
              {data.sessions.map((s) => {
                const cancelled = s.status === "cancelled";
                const when = formatSessionTime(s.scheduled_at, data.timezone, data.timezone, i18n.language).primary;
                return (
                  <li
                    key={s.id}
                    className="grid grid-cols-1 gap-2 py-3 md:grid-cols-[4rem_minmax(10rem,1fr)_minmax(12rem,2fr)_minmax(10rem,1fr)] md:items-center md:gap-3"
                    data-testid="title-row"
                  >
                    <span className="text-sm font-semibold text-[var(--color-text)]">
                      {s.sequence_no ? t("courses.sessionN", { n: s.sequence_no }) : "—"}
                    </span>
                    <span className="text-sm text-[var(--color-text-muted)]">
                      {when}
                      {cancelled ? (
                        <Badge variant="outline" className="ms-2 border-gray-200 bg-gray-50 text-[#6B7280]">
                          {t("courses.titles.cancelled")}
                        </Badge>
                      ) : null}
                    </span>
                    {data.can_edit_titles && !cancelled ? (
                      <input
                        className={inputClass}
                        dir="auto"
                        maxLength={200}
                        aria-label={t("courses.titles.titleFor", { n: s.sequence_no ?? "" })}
                        placeholder={s.sequence_no ? t("courses.sessionN", { n: s.sequence_no }) : ""}
                        value={titles[s.id] ?? ""}
                        onChange={(e) => setTitles((prev) => ({ ...prev, [s.id]: e.target.value }))}
                      />
                    ) : (
                      <span className="break-words text-sm text-[var(--color-text)]">{s.title ?? "—"}</span>
                    )}
                    <span className="min-w-0">{inPerson ? rowPlace(s) : null}</span>
                  </li>
                );
              })}
            </ul>
            {data.can_edit_titles ? (
              <div className="mt-3 flex flex-wrap items-center gap-3">
                <Button type="button" onClick={onSave} disabled={changed.length === 0 || save.isPending}>
                  {t("courses.titles.save", { n: changed.length })}
                </Button>
              </div>
            ) : null}
          </PageCard>
        </>
      )}
    </PageShell>
  );
}
