// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 (WZ1, plan 4.5, D20-D23, D25): «إعداد مقرر العام» at
// `/admin/courses/setup`, for whoever holds `courses_manage`. Five steps and
// «ما التالي»; the wizard creates, it never edits (D21). Nothing is written
// before step 5: then `POST /api/admin/courses` (fresh) or
// `POST /api/admin/courses/{id}/clone` (from last year's مقرر, or under
// "several" from a مقرر of the same year), each with the سورة and no name,
// then `…/publish` unless she saves a draft. The typed values survive a
// refresh (`sessionStorage`, one key, cleared once the مقرر exists or on
// «إلغاء الإعداد»). Under "several" (D18, D25): titled «إعداد مقرر», a year
// that has مقررات is accepted and listed, «مقرر من هذا العام» is offered, the
// same سورة in the year is pointed out, a custom name and «ترتيب العرض».
// A phone gets one column and a bar at the bottom with «السابق» / «التالي»;
// the bar leaves room for the floating support button on its inline-end side
// (fix 1, F1), so «التالي» is never under it.
// AF-052 (fix 2): from last year's مقرر, step 2 suggests the سورة after last
// year's in مصحف order (`suggestSurah`), never over one she has.

import { useEffect, useMemo, useRef, useState } from "react";
import { useNavigate, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { Button } from "../../components/ui/Button";
import { supportClearanceClass, useSupportButtonShown } from "../../components/support/supportButtonShown";
import { cn } from "../../lib/utils";
import {
  CalendarStep,
  ReviewStep,
  SurahStep,
  ValuesStep,
  YearStep,
  refusedCourseTitle,
  type StepContext,
} from "../../components/courses/setup/SetupSteps";
import { SetupDone, type DoneState } from "../../components/courses/setup/SetupDone";
import { valueError } from "../../components/courses/setup/AttendanceValuesFields";
import {
  SETUP_STEPS,
  calendarProblem,
  clearDraft,
  emptyDraft,
  fillFrom,
  lastYearCourse,
  liveCoursesOfYear,
  loadDraft,
  overlappingCourse,
  saveDraft,
  setupBody,
  stepOfCode,
  suggestSurah,
  teachingEnd,
  valuesToCheck,
  type SetupDraft,
  type SetupStart,
  type SetupStep,
} from "../../components/courses/setup/setupState";
import {
  apiCode,
  apiErrorData,
  courseDay,
  courseErrorText,
  isOneCourseMode,
  useAcademicYears,
  useAdminCourses,
  useCourseSettings,
  type CloneResult,
  type Course,
} from "../../data/courses";
import { api, userFacingApiError } from "../../lib/api";
import { courseKeys } from "../../lib/queryKeys";
import { formatLocaleNumber } from "../../lib/formatLocaleNumber";
import { localInputToUtc } from "../../lib/sessionTime";
import { useLocaleDate } from "../../hooks/useLocaleDate";

export function CourseSetupPage() {
  const { t, i18n } = useTranslation();
  const supportShown = useSupportButtonShown();
  const { medium } = useLocaleDate();
  const navigate = useNavigate();
  const queryClient = useQueryClient();
  const [params] = useSearchParams();
  const from = params.get("from");
  const settings = useCourseSettings();
  const coursesQ = useAdminCourses();
  const yearsQ = useAcademicYears();
  const [draft, setDraft] = useState<SetupDraft>(() => {
    const stored = loadDraft();
    // «نسخ إلى سنة جديدة» of another مقرر starts over; a refresh keeps the draft.
    return stored && (!from || stored.preferredSourceId === from) ? stored : emptyDraft(from);
  });
  const [stepError, setStepError] = useState<string | null>(null);
  const [pending, setPending] = useState(false);
  const [done, setDone] = useState<{ course: Course | CloneResult; state: DoneState } | null>(null);
  const top = useRef<HTMLDivElement>(null);

  const ready = !settings.isPending && !coursesQ.isPending && !yearsQ.isPending;
  const courses = useMemo(() => coursesQ.data ?? [], [coursesQ.data]);
  const years = useMemo(() => yearsQ.data ?? [], [yearsQ.data]);
  const one = isOneCourseMode(settings.data?.parallel_courses, courses);
  // The server's rules of "one" (meeting periods, one مقرر a year) follow the
  // setting itself, not the layout.
  const overlapRule = settings.data?.parallel_courses === false;

  const update = (patch: Partial<SetupDraft>) => setDraft((d) => ({ ...d, ...patch }));

  useEffect(() => {
    if (!done) saveDraft(draft);
  }, [draft, done]);

  // A stored year that no longer exists (merged, or another tab) is dropped.
  useEffect(() => {
    if (yearsQ.isSuccess && draft.yearId && !yearsQ.data.some((y) => y.id === draft.yearId))
      setDraft((d) => ({ ...d, yearId: null, step: 1, filledFrom: null }));
  }, [yearsQ.isSuccess, yearsQ.data, draft.yearId]);

  const chosen = draft.yearId ? years.find((y) => y.id === draft.yearId) : undefined;
  const year = chosen ? { id: chosen.id, name: chosen.name } : !draft.yearId && draft.newYearName ? { id: null, name: draft.newYearName } : null;
  const yearCourses = year ? liveCoursesOfYear(courses, year) : [];
  const lastCourse = lastYearCourse(courses, years, year, draft.preferredSourceId);
  // The server refuses a second مقرر in a year while the setting is one, even
  // when older data gives the AF-046 layout (D17, D18).
  const sameSource = !overlapRule ? (yearCourses.find((c) => c.id === draft.sourceId) ?? yearCourses[0] ?? null) : null;
  const start: SetupStart =
    draft.start === "last" && lastCourse ? "last" : draft.start === "same" && sameSource ? "same" : "fresh";
  const source = start === "last" ? lastCourse : start === "same" ? sameSource : null;
  const stopped = overlapRule && yearCourses.length > 0;

  const ctx: StepContext = { draft, update, one, oneRule: overlapRule, years, courses, year, yearCourses, lastCourse, start, source };
  const stepName = (s: SetupStep) => t(`courses.setup.steps.${SETUP_STEPS[s - 1]}`);
  const num = (n: number) => formatLocaleNumber(n, i18n.language);

  function goTo(step: SetupStep) {
    setStepError(null);
    update({ step });
    top.current?.scrollIntoView?.({ block: "start" });
  }

  /** «يجب أن يبدأ التسجيل بعد انتهاء مقرر العام … في …» for a مقرر that meets the dates. */
  function overlapText(c: Course | undefined): string {
    if (!c) return t("courses.errors.course_overlap");
    const opens = localInputToUtc(draft.regOpens, draft.timezone);
    const end = teachingEnd(c);
    return opens && end && new Date(c.registration_opens_at) <= opens
      ? t("courses.setup.calendar.afterLast", { year: c.academic_year, date: medium(courseDay(c.teaching_ends_on)) })
      : t("courses.errors.course_overlap");
  }

  /** The first problem of a step in words, else null. */
  function problemOf(step: SetupStep): string | null {
    if (step === 1) {
      if (!year) return t("courses.setup.year.required");
      if (stopped) return t("courses.setup.year.hasCourse", { course: refusedCourseTitle(t, courses, yearCourses[0]!.id, null, i18n.language) });
    }
    if (step === 2 && draft.surah === null) return t("courses.errors.surah_required");
    if (step === 3) {
      const p = calendarProblem(draft);
      if (p === "missing") return t("courses.setup.calendar.missing");
      if (p) return t(`courses.errors.${p}`);
      if (overlapRule) {
        const other = overlappingCourse(draft, courses);
        if (other) return overlapText(other);
      }
    }
    if (step === 4) return valueError(t, valuesToCheck(draft, one));
    return null;
  }

  function next() {
    const problem = problemOf(draft.step);
    if (problem) {
      setStepError(problem);
      return;
    }
    let d: SetupDraft = draft;
    if (draft.step === 1) {
      // «البدء من» fills steps 3 and 4 once per choice; a refresh keeps her edits.
      const key = start === "fresh" ? "fresh" : `${start}:${source!.id}`;
      d = { ...d, start, sourceId: source?.id ?? null };
      if (d.filledFrom !== key) d = fillFrom(d, start, source);
      // AF-052 (fix 2): the سورة after last year's, unless she has one.
      d = suggestSurah(d, start, source);
    }
    setStepError(null);
    setDraft({ ...d, step: (d.step + 1) as SetupStep });
    top.current?.scrollIntoView?.({ block: "start" });
  }

  function pickYear(y: { id: string | null; name: string }) {
    setStepError(null);
    const last = lastYearCourse(courses, years, y, draft.preferredSourceId);
    update({ yearId: y.id, ...(y.id === null ? { newYearName: y.name } : {}), start: last ? "last" : "fresh", sourceId: last?.id ?? null });
  }

  /** A server refusal in words (named where the answer names a مقرر). */
  function refusalText(err: unknown): string {
    const code = apiCode(err);
    const data = apiErrorData(err);
    if (code === "year_has_course")
      return t("courses.setup.year.hasCourse", { course: refusedCourseTitle(t, courses, data.course_id, data.course_name, i18n.language) });
    if (code === "course_overlap") return overlapText(courses.find((c) => c.id === data.course_id));
    return courseErrorText(t, err, userFacingApiError(err));
  }

  async function publish(course: Course | CloneResult) {
    setPending(true);
    try {
      await api.post(`admin/courses/${course.id}/publish`, {});
      setDone({ course, state: "published" });
    } catch {
      setDone({ course, state: "publishFailed" });
    } finally {
      setPending(false);
      void queryClient.invalidateQueries({ queryKey: courseKeys.all });
    }
  }

  async function submit(andPublish: boolean) {
    for (const s of [1, 2, 3, 4] as SetupStep[]) {
      const problem = problemOf(s);
      if (problem) {
        update({ step: s });
        setStepError(problem);
        return;
      }
    }
    if (!year) return;
    setPending(true);
    setStepError(null);
    let made: Course | CloneResult;
    try {
      const body = setupBody(draft, { one, year, clone: source !== null });
      const url = source ? `admin/courses/${source.id}/clone` : "admin/courses";
      made = (await api.post<Course | CloneResult>(url, body)).data;
    } catch (err) {
      setPending(false);
      update({ step: stepOfCode(apiCode(err)) });
      setStepError(refusalText(err));
      return;
    }
    // The مقرر exists: a refresh must not make it again.
    clearDraft();
    void queryClient.invalidateQueries({ queryKey: courseKeys.all });
    if (andPublish) await publish(made);
    else {
      setPending(false);
      setDone({ course: made, state: "draft" });
    }
    top.current?.scrollIntoView?.({ block: "start" });
  }

  function cancel() {
    if (!window.confirm(t("courses.setup.cancelConfirm"))) return;
    clearDraft();
    void navigate("/admin/courses");
  }

  const title = one ? t("courses.setup.title") : t("courses.setup.titleSeveral");
  const backTo = { to: "/admin/courses", label: t("courses.nav.courses") };

  if (!ready) {
    return (
      <PageShell helpScreen="course-setup" backTo={backTo} title={title}>
        <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      </PageShell>
    );
  }
  if (coursesQ.isError || yearsQ.isError) {
    return (
      <PageShell helpScreen="course-setup" backTo={backTo} title={title}>
        <p className="text-sm text-red-600" role="alert">
          {yearsQ.isError ? t("courses.years.loadError") : t("courses.loadError")}
        </p>
      </PageShell>
    );
  }

  if (done) {
    return (
      <PageShell helpScreen="course-setup" backTo={backTo} title={title}>
        <div ref={top} className="mx-auto w-full max-w-2xl">
          <PageCard>
            <h2 className="mb-3 text-base font-semibold text-[var(--color-text)]">{t("courses.setup.steps.next")}</h2>
            <SetupDone course={done.course} state={done.state} onPublish={() => void publish(done.course)} publishing={pending} />
          </PageCard>
        </div>
      </PageShell>
    );
  }

  const step = draft.step;
  return (
    <PageShell helpScreen="course-setup" backTo={backTo} title={title} description={t("courses.setup.description")}>
      <div ref={top} className="mx-auto w-full min-w-0 max-w-2xl space-y-3 pb-2">
        <p className="text-sm font-semibold text-[var(--color-primary)]" data-testid="setup-head" aria-live="polite">
          {t("courses.setup.step", { n: num(step), total: num(5), name: stepName(step) })}
        </p>
        <PageCard data-testid={`setup-step-${step}`}>
          <h2 className="mb-3 text-base font-semibold text-[var(--color-text)]">{stepName(step)}</h2>
          {step === 1 ? <YearStep ctx={ctx} onPickYear={pickYear} /> : null}
          {step === 2 ? <SurahStep ctx={ctx} /> : null}
          {step === 3 ? <CalendarStep ctx={ctx} /> : null}
          {step === 4 ? <ValuesStep ctx={ctx} /> : null}
          {step === 5 ? <ReviewStep ctx={ctx} onEdit={goTo} onSubmit={(p) => void submit(p)} pending={pending} /> : null}
          {stepError && !(step === 1 && stopped) ? (
            <p className="mt-3 break-words text-sm text-red-600" role="alert" data-testid="step-error">
              {stepError}
            </p>
          ) : null}
        </PageCard>
        <div
          className={cn(
            "sticky bottom-0 z-10 -mx-1 flex items-center gap-2 border-t border-gray-100 bg-[var(--color-surface)]/95 px-1 py-2 backdrop-blur",
            supportClearanceClass(supportShown),
          )}
          data-testid="setup-bar"
        >
          <Button type="button" variant="outline" className="flex-1" disabled={step === 1 || pending} onClick={() => goTo((step - 1) as SetupStep)}>
            {t("courses.setup.back")}
          </Button>
          {step < 5 ? (
            <Button type="button" className="flex-1" disabled={pending || (step === 1 && stopped)} onClick={next} data-testid="setup-next">
              {t("courses.setup.forward")}
            </Button>
          ) : null}
        </div>
        <div className="text-center">
          <Button type="button" variant="ghost" size="sm" onClick={cancel} disabled={pending}>
            {t("courses.setup.cancel")}
          </Button>
        </div>
      </div>
    </PageShell>
  );
}
