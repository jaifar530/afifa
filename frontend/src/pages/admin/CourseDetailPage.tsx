// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: one مقرر for the admin (study 4.1, 4.3, R1, R2, D21, D26):
// its state and actions (publish, archive, edit, delete while unpublished and
// empty), the progress totals, the launch e-mail (all, chosen, re-send to
// those without series), «تغيير مواعيد التدريس» (preview, then apply), every
// أميرة with her series and «إضافة سلسلة لأميرة», and every series.
// AF-046 (build notes 1.8 W1): with several open مقررات the invitations start
// on "choose" (the chosen ones first; «الكل» asks first), and the series
// waiting for approval are counted when there are any.
// AF-049: the title «مقرر سورة الملك · ١٤٤٨» (D5); the edit form in the
// one-مقرر layout when `isOneCourseMode` says so (A1, D25); a مقرر with no
// سورة says so and offers «اختاري السورة» (A2); under "one", «نسخ إلى سنة
// جديدة» opens the wizard filled from this مقرر (no typed names, D4).
// AF-052 (fix 1): under "one" that button reads «إعداد العام القادم» and is
// offered on the same مقرر as the year's button on «المقررات» (the newest
// year's مقرر once published, `setupFromOf`); under "several" the in-page
// copy form is unchanged.
// WZ2: until teaching starts, «ما التالي» heads the page: published or not,
// the launch e-mail sent or not, how many أميرات added their series, the
// registration dates, and the series to follow.
// W6 (A4): with a سورة and seated students, «أتممن السورة» and «متوسط التقدّم
// في السورة» from the totals.

import { useEffect, useMemo, useRef, useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { Button } from "../../components/ui/Button";
import { CourseStateBadge } from "../../components/courses/CourseStateBadge";
import { BreaksEditor, CourseForm, cleanBreaks, courseInputClass } from "../../components/courses/CourseForm";
import { SeriesCard } from "../../components/courses/SeriesCard";
import { SeriesForm } from "../../components/courses/SeriesForm";
import { SurahLine } from "../../components/courses/setup/SurahField";
import {
  courseDay,
  courseErrorKey,
  courseTitleWithYear,
  isOneCourseMode,
  mayArchive,
  severalOpen,
  surahFiguresOf,
  surahNumberOf,
  useAdminCourse,
  useAcademicYears,
  useAdminCourses,
  useCourseSettings,
  useOpenCourses,
  useCourseAction,
  useCourseSeries,
  useCourseTeachers,
  useDeleteCourse,
  useScheduleChange,
  useSendInvitations,
  type CloneResult,
  type Course,
  type CourseBreak,
  type ScheduleChangeResult,
  type TeacherProgress,
} from "../../data/courses";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { useAuthStore } from "../../stores/authStore";
import { isTeachingRole } from "../../lib/roleLabels";
import { tzCityLabel } from "../../lib/sessionTime";
import { groupByYear, setupFromOf, setupNextHref } from "../../lib/yearCourse";

type Message = { kind: "ok" | "error"; text: string };

function Notice({ message }: { message: Message | null }) {
  if (!message) return null;
  return (
    <p
      className={message.kind === "ok" ? "text-sm text-[#1B5E20]" : "text-sm text-red-600"}
      role={message.kind === "ok" ? "status" : "alert"}
    >
      {message.text}
    </p>
  );
}

function Totals({ course }: { course: Course }) {
  const { t } = useTranslation();
  const totals = course.totals;
  if (!totals) return null;
  const items: [string, number | string][] = [
    [t("courses.totals.teachers"), totals.teachers_total],
    [t("courses.totals.teachersConfirmed"), totals.teachers_confirmed],
    [t("courses.totals.seriesConfirmed"), totals.series_confirmed],
    [t("courses.totals.seriesDraft"), totals.series_draft],
    [t("courses.totals.seats"), totals.seats_total],
    [t("courses.totals.enrolled"), totals.enrolled_total],
  ];
  // Phase E: the year's figures (attendance taken, its rate, sheets still
  // open, change requests).
  const year: [string, number | string, string][] =
    totals.sessions_confirmed === undefined
      ? []
      : [
          [t("courses.totals.sessionsConfirmed"), totals.sessions_confirmed, "sessions"],
          [
            t("courses.totals.attendanceRate"),
            totals.attendance_percent == null ? "—" : `${totals.attendance_percent}%`,
            "rate",
          ],
          [t("courses.totals.attendanceOpen"), totals.attendance_open ?? 0, "open"],
          [
            t("courses.totals.requests"),
            t("courses.totals.requestsValue", { pending: totals.requests_pending ?? 0, total: totals.requests_total ?? 0 }),
            "requests",
          ],
        ];
  const tile = "rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-3 shadow-sm";
  const pendingApproval = totals.series_pending_approval ?? 0;
  // AF-049 A4: how far the seated students are in the مقرر's سورة (nothing
  // without a سورة or before any student is seated).
  const surah = surahFiguresOf(totals);
  return (
    <div className="space-y-3">
      {pendingApproval > 0 ? (
        <p className="rounded-xl bg-amber-50 p-3 text-sm font-medium text-amber-900" role="note" data-testid="series-pending-approval">
          {t("courses.totals.seriesPendingApproval")}: <span className="tabular-nums">{pendingApproval}</span>
        </p>
      ) : null}
      <div className="grid grid-cols-2 gap-3 sm:grid-cols-3 lg:grid-cols-6" data-testid="course-totals">
        {items.map(([label, value]) => (
          <div key={label} className={tile}>
            <p className="text-xs text-[var(--color-text-muted)]">{label}</p>
            <p className="text-xl font-semibold tabular-nums text-[var(--color-text)]">{value}</p>
          </div>
        ))}
      </div>
      {year.length > 0 ? (
        <div className="grid grid-cols-2 gap-3 lg:grid-cols-4" data-testid="course-figures">
          {year.map(([label, value, id]) => (
            <div key={id} className={tile} data-testid={`figure-${id}`}>
              <p className="text-xs text-[var(--color-text-muted)]">{label}</p>
              <p className="break-words text-xl font-semibold tabular-nums text-[var(--color-text)]">{value}</p>
            </div>
          ))}
        </div>
      ) : null}
      {surah ? (
        <div className="grid grid-cols-2 gap-3" data-testid="course-surah-figures">
          <div className={tile} data-testid="figure-surah-done">
            <p className="text-xs text-[var(--color-text-muted)]">{t("courses.totals.surahDone")}</p>
            <p className="break-words text-xl font-semibold tabular-nums text-[var(--color-text)]">
              {t("courses.totals.surahDoneValue", { done: surah.done, students: surah.students })}
            </p>
          </div>
          <div className={tile} data-testid="figure-surah-average">
            <p className="text-xs text-[var(--color-text-muted)]">{t("courses.totals.surahAverage")}</p>
            <p className="break-words text-xl font-semibold tabular-nums text-[var(--color-text)]">
              {surah.average == null ? "—" : t("courses.totals.surahAverageValue", { n: surah.average })}
            </p>
          </div>
        </div>
      ) : null}
    </div>
  );
}

/** Phase E: «نسخ إلى سنة جديدة» — what the copy made and what needs a look.
 * AF-049: the wizard's «ما التالي» shows only what needs a look (`notesOnly`). */
export function CloneSummary({ result, notesOnly = false }: { result: CloneResult; notesOnly?: boolean }) {
  const { t } = useTranslation();
  const changed = result.institution_changed ?? [];
  if (notesOnly && result.skipped.length + result.needs_place.length + changed.length === 0) return null;
  return (
    <div className="rounded-xl border border-[#1B5E20]/30 bg-[#E8F5E9] p-3 text-sm text-[#1B5E20]" data-testid="clone-result" role="status">
      {notesOnly ? null : (
        <p className="font-semibold">
          {t("courses.clone.done", { name: result.name_ar, year: result.academic_year, drafts: result.drafts })}
        </p>
      )}
      {result.skipped.length > 0 ? (
        <div className="mt-2">
          <p>{t("courses.clone.skipped", { n: result.skipped.length })}</p>
          <ul className="mt-1 list-inside list-disc">
            {result.skipped.map((n) => (
              <li key={n.room_id} className="break-words">
                <bdi>{n.teacher_name}</bdi> · <bdi>{n.room_name}</bdi>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      {result.needs_place.length > 0 ? (
        <div className="mt-2">
          <p>{t("courses.clone.needsPlace", { n: result.needs_place.length })}</p>
          <ul className="mt-1 list-inside list-disc">
            {result.needs_place.map((n) => (
              <li key={n.room_id} className="break-words">
                <bdi>{n.teacher_name}</bdi> · <bdi>{n.room_name}</bdi>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      {(result.institution_changed ?? []).length > 0 ? (
        <div className="mt-2" data-testid="clone-institution-changed">
          <p>{t("courses.clone.institutionChanged", { n: (result.institution_changed ?? []).length })}</p>
          <ul className="mt-1 list-inside list-disc">
            {(result.institution_changed ?? []).map((n) => (
              <li key={n.room_id} className="break-words">
                <bdi>{n.teacher_name}</bdi> · <bdi>{n.room_name}</bdi>
              </li>
            ))}
          </ul>
        </div>
      ) : null}
      {notesOnly ? null : (
        <>
          <p className="mt-2">{t("courses.clone.next")}</p>
          <Link className="mt-2 inline-block font-semibold underline underline-offset-2" to={`/admin/courses/${result.id}`}>
            {t("courses.clone.open")}
          </Link>
        </>
      )}
    </div>
  );
}

/** WZ2: «ما التالي» until teaching starts (plan 5.1). */
function NextSteps({ course }: { course: Course }) {
  const { t } = useTranslation();
  const { medium, mediumTime } = useLocaleDate();
  const teachers = useCourseTeachers(course.id);
  const list = teachers.data ?? [];
  const invited = list.filter((x) => x.invite_count > 0).length;
  const withSeries = list.filter((x) => x.confirmed_series + x.draft_series > 0).length;
  const published = Boolean(course.published_at);
  return (
    <PageCard data-testid="course-next">
      <h2 className="text-base font-semibold text-[var(--color-text)]">{t("courses.setup.steps.next")}</h2>
      <ul className="mt-2 list-inside list-disc space-y-1.5 text-sm text-[var(--color-text)]">
        <li className="break-words" data-testid="next-published">
          {published ? t("courses.setup.next.published", { date: medium(courseDay(course.last_day_to_add)) }) : t("courses.setup.next.draft")}
        </li>
        {published && !teachers.isPending ? (
          <li className="break-words" data-testid="next-invite">
            {invited === 0 ? t("courses.setup.next.notInvited") : t("courses.setup.next.invited", { n: invited, total: list.length })}{" "}
            <a className="font-semibold text-[var(--color-primary)] underline underline-offset-2" href="#course-teachers">
              {t("courses.setup.next.toInvite")}
            </a>
          </li>
        ) : null}
        {published && list.length > 0 ? (
          <li className="break-words" data-testid="next-series">
            {t("courses.setup.next.series", { done: withSeries, total: list.length })}
          </li>
        ) : null}
        <li className="break-words" data-testid="next-registration">
          {t("courses.setup.done.registration", { opens: mediumTime(course.registration_opens_at), closes: mediumTime(course.registration_closes_at) })}
        </li>
        <li>
          <Link className="font-semibold text-[var(--color-primary)] underline underline-offset-2" to="/supervision/series">
            {t("courses.setup.done.follow")}
          </Link>
        </li>
      </ul>
    </PageCard>
  );
}

function ScheduleChange({ course }: { course: Course }) {
  const { t } = useTranslation();
  const [from, setFrom] = useState(course.teaching_starts_on);
  const [to, setTo] = useState(course.teaching_ends_on);
  const [breaks, setBreaks] = useState<CourseBreak[]>(course.breaks);
  const [preview, setPreview] = useState<ScheduleChangeResult | null>(null);
  const [message, setMessage] = useState<Message | null>(null);
  const onError = (m: string, err: unknown) => {
    const key = courseErrorKey(err);
    setMessage({ kind: "error", text: key ? t(key) : m });
  };
  const previewing = useScheduleChange(course.id, false, (r) => setPreview(r), onError);
  const applying = useScheduleChange(
    course.id,
    true,
    (r) => {
      setPreview(null);
      setMessage({ kind: "ok", text: t("courses.schedule.applied", { added: r.added, cancelled: r.cancelled, changed: r.changed }) });
    },
    onError,
  );
  const body = () => ({ teaching_starts_on: from, teaching_ends_on: to, breaks: cleanBreaks(breaks) });

  return (
    <PageCard data-testid="schedule-change">
      <h2 className="text-base font-semibold text-[var(--color-text)]">{t("courses.schedule.title")}</h2>
      <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("courses.schedule.hint")}</p>
      <div className="mt-3 grid grid-cols-1 gap-3 sm:grid-cols-2">
        <label className="block text-sm font-medium text-[var(--color-text)]">
          {t("courses.fields.teachingFrom")}
          <input
            type="date"
            className={`${courseInputClass} mt-1`}
            value={from}
            onChange={(e) => {
              setFrom(e.target.value);
              setPreview(null);
            }}
          />
        </label>
        <label className="block text-sm font-medium text-[var(--color-text)]">
          {t("courses.fields.teachingTo")}
          <input
            type="date"
            className={`${courseInputClass} mt-1`}
            value={to}
            onChange={(e) => {
              setTo(e.target.value);
              setPreview(null);
            }}
          />
        </label>
      </div>
      <div className="mt-3">
        <BreaksEditor
          breaks={breaks}
          onChange={(b) => {
            setBreaks(b);
            setPreview(null);
          }}
        />
      </div>
      {preview ? (
        <div className="mt-3 rounded-xl border border-amber-200 bg-amber-50 p-3 text-sm text-amber-900" data-testid="schedule-preview">
          <p className="font-semibold">
            {t("courses.schedule.previewTotals", { added: preview.added, cancelled: preview.cancelled, changed: preview.changed })}
          </p>
          {preview.series.length > 0 ? (
            <ul className="mt-2 space-y-1">
              {preview.series.map((s) => (
                <li key={s.room_id} className="break-words">
                  {s.teacher_name} · {s.name}:{" "}
                  {t("courses.schedule.previewLine", { added: s.added, cancelled: s.cancelled, changed: s.changed })}
                </li>
              ))}
            </ul>
          ) : null}
          <p className="mt-2 text-xs">{t("courses.schedule.pastKept")}</p>
        </div>
      ) : null}
      <div className="mt-3">
        <Notice message={message} />
      </div>
      <div className="mt-3 flex flex-wrap gap-2">
        <Button
          type="button"
          variant="outline"
          disabled={!from || !to || previewing.isPending}
          onClick={() => {
            setMessage(null);
            previewing.mutate(body());
          }}
        >
          {t("courses.schedule.preview")}
        </Button>
        <Button
          type="button"
          disabled={!preview || applying.isPending}
          onClick={() => {
            setMessage(null);
            applying.mutate(body());
          }}
        >
          {t("courses.schedule.apply")}
        </Button>
      </div>
    </PageCard>
  );
}

function Teachers({ course }: { course: Course }) {
  const { t } = useTranslation();
  const { mediumTime } = useLocaleDate();
  const teachers = useCourseTeachers(course.id);
  const [chosen, setChosen] = useState<Set<string>>(new Set());
  const [addingFor, setAddingFor] = useState<
    (Pick<TeacherProgress, "teacher_id" | "name" | "institution_code"> & { self?: boolean }) | null
  >(null);
  const [message, setMessage] = useState<Message | null>(null);
  // AF-069: the form opens above the list, far from the button of an أميرة low
  // in it: bring it into view and start in its first field.
  const addPanel = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!addingFor || !addPanel.current) return;
    addPanel.current.scrollIntoView?.({ block: "start" });
    addPanel.current.querySelector<HTMLElement>("select, input")?.focus({ preventScroll: true });
  }, [addingFor]);
  const published = Boolean(course.published_at);
  const readOnly = course.state === "finished" || course.state === "archived";
  // AF-065 phase 1 (AF-064 1.6 point 8): a مشرفة المنصة teaches too, but the
  // list below holds أميرات (and whoever already has a group here), so she
  // adds her own groups from this button. Not the admin, who does not teach.
  const me = useAuthStore((s) => s.user);
  const mayAddSelf = !!me && isTeachingRole(me.role) && !readOnly;
  // AF-046: several open مقررات → the panel starts on "choose".
  const several = severalOpen(useOpenCourses()) !== null;
  const invite = useSendInvitations(
    course.id,
    (r) => {
      setChosen(new Set());
      setMessage({
        kind: "ok",
        text: t("courses.invite.result", { sent: r.sent, recent: r.skipped_recent, hasSeries: r.skipped_has_series }),
      });
    },
    (m, err) => {
      const key = courseErrorKey(err);
      setMessage({ kind: "error", text: key ? t(key) : m });
    },
  );
  const list = teachers.data ?? [];

  function toggle(id: string) {
    setChosen((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  return (
    <PageCard data-testid="course-teachers" id="course-teachers">
      <h2 className="text-base font-semibold text-[var(--color-text)]">{t("courses.invite.title")}</h2>
      <p className="mt-1 text-sm text-[var(--color-text-muted)]">
        {published ? t("courses.invite.hint") : t("courses.invite.publishFirst")}
      </p>
      {published && !readOnly && several ? (
        <div className="mt-3 space-y-2" data-testid="invite-choose-first">
          <p className="text-sm text-[var(--color-text)]">{t("courses.invite.several")}</p>
          <div className="flex flex-wrap gap-2">
            <Button
              type="button"
              disabled={invite.isPending || chosen.size === 0}
              onClick={() => invite.mutate({ teacher_ids: [...chosen], only_without_series: false })}
            >
              {t("courses.invite.chosen", { n: chosen.size })}
            </Button>
            <Button
              type="button"
              variant="outline"
              disabled={invite.isPending}
              onClick={() => invite.mutate({ only_without_series: true })}
            >
              {t("courses.invite.withoutSeries")}
            </Button>
            <Button
              type="button"
              variant="outline"
              disabled={invite.isPending}
              onClick={() => {
                if (window.confirm(t("courses.invite.allConfirm"))) invite.mutate({ only_without_series: false });
              }}
            >
              {t("courses.invite.all")}
            </Button>
          </div>
        </div>
      ) : published && !readOnly ? (
        <div className="mt-3 flex flex-wrap gap-2">
          <Button type="button" disabled={invite.isPending} onClick={() => invite.mutate({ only_without_series: false })}>
            {t("courses.invite.all")}
          </Button>
          <Button
            type="button"
            variant="outline"
            disabled={invite.isPending}
            onClick={() => invite.mutate({ only_without_series: true })}
          >
            {t("courses.invite.withoutSeries")}
          </Button>
          <Button
            type="button"
            variant="outline"
            disabled={invite.isPending || chosen.size === 0}
            onClick={() => invite.mutate({ teacher_ids: [...chosen], only_without_series: false })}
          >
            {t("courses.invite.chosen", { n: chosen.size })}
          </Button>
        </div>
      ) : null}
      <div className="mt-3">
        <Notice message={message} />
      </div>

      {mayAddSelf && !addingFor?.self ? (
        <div className="mt-3">
          <Button
            type="button"
            variant="outline"
            data-testid="add-for-self"
            onClick={() =>
              setAddingFor({
                teacher_id: me.id,
                name: me.name,
                institution_code: me.university_code ?? null,
                self: true,
              })
            }
          >
            {t("courses.teacherSeries.addSelf")}
          </Button>
        </div>
      ) : null}

      {addingFor ? (
        <div
          ref={addPanel}
          role="group"
          aria-labelledby="add-for-teacher-title"
          className="mt-4 scroll-mt-20 rounded-xl border border-gray-100 p-3"
          data-testid="add-for-teacher"
        >
          <h3 id="add-for-teacher-title" className="mb-2 text-sm font-semibold text-[var(--color-text)]">
            {addingFor.self
              ? t("courses.teacherSeries.addSelf")
              : t("courses.teacherSeries.addFor", { name: addingFor.name })}
          </h3>
          <SeriesForm
            course={course}
            teacherId={addingFor.teacher_id}
            forSelf={addingFor.self}
            institutionCode={addingFor.institution_code}
            onDone={() => setAddingFor(null)}
            onCancel={() => setAddingFor(null)}
          />
        </div>
      ) : null}

      {teachers.isPending ? (
        <p className="mt-3 text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      ) : list.length === 0 ? (
        <p className="mt-3 text-sm text-[var(--color-text-muted)]">{t("courses.invite.noTeachers")}</p>
      ) : (
        <ul className="mt-4 divide-y divide-gray-100">
          {list.map((tp) => (
            <li key={tp.teacher_id} className="flex flex-col gap-2 py-3 sm:flex-row sm:items-center sm:justify-between" data-testid="teacher-row">
              <label className="flex min-w-0 items-start gap-2">
                {published && !readOnly ? (
                  <input
                    type="checkbox"
                    className="mt-1"
                    checked={chosen.has(tp.teacher_id)}
                    onChange={() => toggle(tp.teacher_id)}
                    aria-label={tp.name}
                  />
                ) : null}
                <span className="min-w-0">
                  <span className="block break-words font-medium text-[var(--color-text)]">{tp.name}</span>
                  <span className="block text-xs text-[var(--color-text-muted)]">
                    {[tp.institution_name, tp.supervisor_name].filter(Boolean).join(" · ") || "—"}
                  </span>
                  <span className="block text-xs text-[var(--color-text-muted)]">
                    {tp.invited_last_at
                      ? t("courses.invite.lastSent", { when: mediumTime(tp.invited_last_at), n: tp.invite_count })
                      : t("courses.invite.notSent")}
                  </span>
                </span>
              </label>
              <div className="flex flex-wrap items-center gap-2">
                <span className="text-sm tabular-nums text-[var(--color-text)]">
                  {t("courses.invite.seriesCounts", { confirmed: tp.confirmed_series, draft: tp.draft_series })}
                </span>
                {!readOnly ? (
                  <Button type="button" size="sm" variant="outline" onClick={() => setAddingFor({ ...tp, self: mayAddSelf && tp.teacher_id === me.id })}>
                    {t("courses.teacherSeries.add")}
                  </Button>
                ) : null}
              </div>
            </li>
          ))}
        </ul>
      )}
    </PageCard>
  );
}

function AllSeries({ course }: { course: Course }) {
  const { t } = useTranslation();
  const series = useCourseSeries(course.id);
  const list = useMemo(() => series.data ?? [], [series.data]);
  return (
    <section data-testid="course-series">
      <h2 className="mb-3 text-base font-semibold text-[var(--color-text)]">
        {t("courses.admin.allSeries", { n: list.length })}
      </h2>
      {series.isPending ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      ) : list.length === 0 ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("courses.admin.noSeries")}</p>
      ) : (
        <ul className="space-y-3">
          {list.map((s) => (
            <SeriesCard key={s.id} series={s} showTeacher />
          ))}
        </ul>
      )}
    </section>
  );
}

export function CourseDetailPage() {
  const { id } = useParams<{ id: string }>();
  const { t, i18n } = useTranslation();
  const { medium, mediumTime } = useLocaleDate();
  const navigate = useNavigate();
  const query = useAdminCourse(id);
  const [editing, setEditing] = useState(false);
  const [cloning, setCloning] = useState(false);
  const [cloned, setCloned] = useState<CloneResult | null>(null);
  const [message, setMessage] = useState<Message | null>(null);
  const onError = (m: string, err: unknown) => {
    const key = courseErrorKey(err);
    setMessage({ kind: "error", text: key ? t(key) : m });
  };
  const action = useCourseAction(id ?? "", () => setMessage({ kind: "ok", text: t("courses.admin.saved") }), onError);
  const remove = useDeleteCourse(id ?? "", () => void navigate("/admin/courses"), onError);
  const backTo = { to: "/admin/courses", label: t("courses.nav.courses") };
  // AF-049 (D18): the layout of the edit form; known once both answers are in
  // (an error counts as known: the AF-046 layout).
  const settings = useCourseSettings();
  const allCourses = useAdminCourses();
  const modeKnown = !settings.isPending && !allCourses.isPending;
  const oneCourse = isOneCourseMode(settings.data?.parallel_courses, allCourses.data ?? []);
  // AF-052: the مقرر «إعداد العام القادم» starts from, by the rule of «المقررات».
  const years = useAcademicYears();
  const setupFromId = useMemo(
    () =>
      oneCourse && allCourses.data
        ? (setupFromOf(groupByYear(allCourses.data, years.isSuccess ? years.data : null))?.courseId ?? null)
        : null,
    [oneCourse, allCourses.data, years.isSuccess, years.data],
  );

  if (query.isPending) {
    return (
      <PageShell
      helpScreen="course" backTo={backTo} title={t("courses.nav.courses")}>
        <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      </PageShell>
    );
  }
  if (query.isError || !query.data) {
    return (
      <PageShell
      helpScreen="course" backTo={backTo} title={t("courses.loadError")}>
        <p className="text-sm text-red-600" role="alert">
          {t("courses.loadError")}
        </p>
      </PageShell>
    );
  }

  const course = query.data;
  const readOnly = course.state === "finished" || course.state === "archived";
  const empty = (course.totals?.series_confirmed ?? 0) + (course.totals?.series_draft ?? 0) === 0;

  return (
    <PageShell
      helpScreen="course"
      backTo={backTo}
      title={courseTitleWithYear(t, course, i18n.language)}
      titleAside={<CourseStateBadge state={course.state} />}
      actions={
        <div className="flex flex-wrap gap-2">
          {!course.published_at ? (
            <Button type="button" disabled={action.isPending} onClick={() => action.mutate("publish")}>
              {t("courses.admin.publish")}
            </Button>
          ) : null}
          {!readOnly && !editing ? (
            <Button type="button" variant="outline" onClick={() => setEditing(true)}>
              {t("common.edit")}
            </Button>
          ) : null}
          {!cloning && modeKnown && oneCourse ? (
            setupFromId === course.id ? (
              <Button asChild variant="outline">
                <Link to={setupNextHref(course.id)} data-testid="clone-to-wizard">
                  {t("courses.years.setupNext")}
                </Link>
              </Button>
            ) : null
          ) : !cloning && modeKnown ? (
            <Button
              type="button"
              variant="outline"
              onClick={() => {
                setCloned(null);
                setCloning(true);
              }}
            >
              {t("courses.clone.action")}
            </Button>
          ) : null}
          {course.archived_at ? (
            <Button type="button" variant="outline" disabled={action.isPending} onClick={() => action.mutate("unarchive")}>
              {t("courses.admin.unarchive")}
            </Button>
          ) : mayArchive(course.state) ? (
            <Button
              type="button"
              variant="outline"
              disabled={action.isPending}
              onClick={() => {
                if (window.confirm(t("courses.admin.archiveConfirm"))) action.mutate("archive");
              }}
            >
              {t("courses.admin.archive")}
            </Button>
          ) : null}
          {!course.published_at && empty ? (
            <Button
              type="button"
              variant="ghost"
              className="text-red-700"
              disabled={remove.isPending}
              onClick={() => {
                if (window.confirm(t("courses.admin.deleteConfirm"))) remove.mutate();
              }}
            >
              {t("common.delete")}
            </Button>
          ) : null}
        </div>
      }
    >
      <Notice message={message} />
      {["draft", "preparing", "registration"].includes(course.state) ? <NextSteps course={course} /> : null}
      {cloned ? <CloneSummary result={cloned} /> : null}
      {cloning ? (
        <PageCard data-testid="clone-form">
          <h2 className="text-base font-semibold text-[var(--color-text)]">{t("courses.clone.title")}</h2>
          <p className="mb-3 mt-1 text-sm text-[var(--color-text-muted)]">{t("courses.clone.hint")}</p>
          <CourseForm
            cloneFrom={course}
            onCloned={(r) => {
              setCloning(false);
              setCloned(r);
            }}
            onCancel={() => setCloning(false)}
          />
        </PageCard>
      ) : null}
      {!readOnly && !editing && surahNumberOf(course.surah) === null ? (
        <div
          className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-amber-200 bg-amber-50 p-3 text-sm text-amber-900"
          data-testid="no-surah"
        >
          <p className="font-medium">{t("courses.admin.noSurah")}</p>
          <Button type="button" size="sm" variant="outline" onClick={() => setEditing(true)}>
            {t("courses.admin.chooseSurah")}
          </Button>
        </div>
      ) : null}
      {!readOnly ? null : (
        <p className="rounded-xl bg-gray-50 p-3 text-sm text-[var(--color-text-muted)]" role="note" data-testid="read-only-note">
          {course.state === "archived" ? t("courses.admin.archivedNote") : t("courses.admin.finishedNote")}
        </p>
      )}
      <PageCard>
        {editing && !modeKnown ? (
          <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
        ) : editing ? (
          <CourseForm course={course} oneCourse={oneCourse} onDone={() => setEditing(false)} onCancel={() => setEditing(false)} />
        ) : (
          <dl className="grid grid-cols-1 gap-2 text-sm sm:grid-cols-2">
            {surahNumberOf(course.surah) !== null ? (
              <div data-testid="course-surah">
                <dt className="text-[var(--color-text-muted)]">{t("courses.fields.surah")}</dt>
                <dd>
                  <SurahLine surah={course.surah as number} />
                </dd>
              </div>
            ) : null}
            <div>
              <dt className="text-[var(--color-text-muted)]">{t("courses.fields.registration")}</dt>
              <dd>
                {mediumTime(course.registration_opens_at)} – {mediumTime(course.registration_closes_at)}
              </dd>
            </div>
            <div>
              <dt className="text-[var(--color-text-muted)]">{t("courses.fields.teaching")}</dt>
              <dd>
                {medium(courseDay(course.teaching_starts_on))} – {medium(courseDay(course.teaching_ends_on))}
              </dd>
            </div>
            <div>
              <dt className="text-[var(--color-text-muted)]">{t("courses.mySeries.lastDay")}</dt>
              <dd>{medium(courseDay(course.last_day_to_add))}</dd>
            </div>
            <div>
              <dt className="text-[var(--color-text-muted)]">{t("courses.fields.timezone")}</dt>
              <dd>
                {tzCityLabel(course.timezone, i18n.language)} <span dir="ltr">({course.timezone})</span>
              </dd>
            </div>
            <div>
              <dt className="text-[var(--color-text-muted)]">{t("courses.fields.defaults")}</dt>
              <dd>
                {t("courses.fields.defaultsValue", {
                  capacity: course.default_capacity,
                  minutes: course.default_duration_minutes,
                })}
              </dd>
            </div>
            <div data-testid="course-values">
              <dt className="text-[var(--color-text-muted)]">{t("courses.fields.attendanceValues")}</dt>
              <dd className="break-words">
                {t("courses.fields.valuesValue", {
                  late: course.late_after_minutes,
                  reminder: course.attendance_reminder_after_minutes,
                  hour: course.attendance_notice_hour,
                  days: course.teacher_attendance_edit_days,
                  percent: course.attendance_certificate_percent,
                })}
              </dd>
            </div>
            <div>
              <dt className="text-[var(--color-text-muted)]">{t("courses.fields.breaks")}</dt>
              <dd>
                {course.breaks.length === 0
                  ? t("courses.fields.noBreaks")
                  : course.breaks
                      .map((b) => `${b.label ? `${b.label}: ` : ""}${medium(courseDay(b.starts_on))} – ${medium(courseDay(b.ends_on))}`)
                      .join("، ")}
              </dd>
            </div>
          </dl>
        )}
      </PageCard>
      <Totals course={course} />
      {!readOnly ? <ScheduleChange key={`${course.teaching_starts_on}-${course.teaching_ends_on}-${course.breaks.length}`} course={course} /> : null}
      <Teachers course={course} />
      <AllSeries course={course} />
    </PageShell>
  );
}
