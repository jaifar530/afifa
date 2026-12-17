// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase B: «المقررات» for the admin (study 4.1, R1): every مقرر with
// its state and dates, and the create form.
// AF-046 (build notes 1.8 W1, D7): grouped by academic year, newest first. A
// year's header carries its totals and actions («نسخ العام إلى عام جديد»,
// «أرشفة المقررات المنتهية», rename, merge with a confirmation); each مقرر
// adds «نسخ داخل العام» (same dates, breaks and values, a new name, no
// series); the card «إعدادات المقررات» holds the three settings. Without the
// years list (an older server) the مقررات are grouped by their year's text.
// AF-049 (WZ1, M23): «إنشاء مقرر» and the empty state open the wizard
// «إعداد مقرر العام» (`/admin/courses/setup`); the form no longer opens here.
// AF-049 W2 (SM2: M19, M22, M29; D18, D25): rows are titled «مقرر سورة الملك ·
// 1448» (a مقرر with no سورة says so). Under one مقرر a year (the setting is one
// and no year holds two non-archived مقررات) a year's header has no مقرر count
// and three actions: «إعداد العام القادم» (the wizard with this year's مقرر as
// last year's, on the newest year whose مقرر is published), «أرشفة مقرر العام»
// once that مقرر has finished, and «إعادة التسمية»; no copy of the year, no
// merge, no «نسخ داخل العام». The page waits for the setting; without it
// (older server, refusal) it is the AF-046 page.

import { useMemo, useState, type FormEvent } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { PageShell } from "../../components/layout/PageShell";
import { Button } from "../../components/ui/Button";
import { EmptyState } from "../../components/ui/EmptyState";
import { CourseStateBadge } from "../../components/courses/CourseStateBadge";
import { courseInputClass } from "../../components/courses/CourseForm";
import { CourseSettingsCard } from "../../components/courses/CourseSettingsCard";
import {
  cloneInYearBody,
  courseDay,
  courseErrorText,
  courseTitle,
  courseTitleWithYear,
  isOneCourseMode,
  useAcademicYears,
  useAdminCourses,
  useArchiveYear,
  useCloneInYear,
  useCopyYear,
  useCourseSettings,
  useMergeYear,
  useRenameYear,
  yearKey,
  type AcademicYear,
  type CloneResult,
  type Course,
} from "../../data/courses";
import { useLocaleDate } from "../../hooks/useLocaleDate";

type Message = { kind: "ok" | "error"; text: string; link?: string };

function Notice({ message }: { message: Message | null }) {
  const { t } = useTranslation();
  if (!message) return null;
  return (
    <p
      className={message.kind === "ok" ? "text-sm text-[#1B5E20]" : "text-sm text-red-600"}
      role={message.kind === "ok" ? "status" : "alert"}
    >
      {message.text}
      {message.link ? (
        <>
          {" "}
          <Link className="font-semibold underline underline-offset-2" to={message.link}>
            {t("courses.clone.open")}
          </Link>
        </>
      ) : null}
    </p>
  );
}

interface YearGroup {
  key: string;
  /** The year record (absent without the years list or for a مقرر whose year is not in it). */
  year: AcademicYear | null;
  name: string;
  courses: Course[];
}

/** Years newest first (the server's order); a مقرر joins its year by id, else by the year's key. */
export function groupByYear(courses: Course[], years: AcademicYear[] | null): YearGroup[] {
  if (years) {
    const used = new Set<string>();
    const groups: YearGroup[] = years.map((y) => {
      const mine = courses.filter(
        (c) => c.academic_year_id === y.id || (!c.academic_year_id && yearKey(c.academic_year) === yearKey(y.name)),
      );
      for (const c of mine) used.add(c.id);
      return { key: y.id, year: y, name: y.name, courses: mine };
    });
    const rest = courses.filter((c) => !used.has(c.id));
    return rest.length > 0 ? [...groups, ...groupByYear(rest, null)] : groups;
  }
  const byKey = new Map<string, YearGroup>();
  for (const c of courses) {
    const key = yearKey(c.academic_year);
    const g = byKey.get(key) ?? { key: `text:${key}`, year: null, name: c.academic_year, courses: [] };
    g.courses.push(c);
    byKey.set(key, g);
  }
  return [...byKey.entries()].sort(([a], [b]) => b.localeCompare(a, "en", { numeric: true })).map(([, g]) => g);
}

/** AF-049: the set-up wizard. */
const SETUP_HREF = "/admin/courses/setup";

const isArchived = (c: Course) => c.state === "archived" || Boolean(c.archived_at);

/** AF-049 W2: the year's مقرر under one مقرر a year: its non-archived one,
 * else its latest archived one (latest teaching start); null without any. */
export function yearCourseOf(courses: Course[]): Course | null {
  const latest = (list: Course[]) =>
    list.reduce<Course | null>((best, c) => (!best || c.teaching_starts_on > best.teaching_starts_on ? c : best), null);
  return latest(courses.filter((c) => !isArchived(c))) ?? latest(courses);
}

/** AF-049 W2: «إعداد العام القادم» belongs to the newest year that has a
 * مقرر, once that مقرر is published (not a draft); its id goes to the wizard
 * as last year's (`?from=`). */
function setupFromOf(groups: YearGroup[]): { key: string; courseId: string } | null {
  for (const g of groups) {
    const c = yearCourseOf(g.courses);
    if (c) return c.state === "draft" ? null : { key: g.key, courseId: c.id };
  }
  return null;
}

export function CoursesPage() {
  const { t } = useTranslation();
  const courses = useAdminCourses();
  const years = useAcademicYears();
  // AF-049 (D18): the layout follows the setting; an error leaves the AF-046 page.
  const settings = useCourseSettings();
  const groups = useMemo(
    () => groupByYear(courses.data ?? [], years.isSuccess ? years.data : null),
    [courses.data, years.isSuccess, years.data],
  );
  const one = isOneCourseMode(settings.data?.parallel_courses, courses.data ?? []);
  const setupFrom = one ? setupFromOf(groups) : null;

  return (
    <PageShell
      helpScreen="courses"
      title={t("courses.nav.courses")}
      description={t("courses.admin.description")}
      actions={
        <Button asChild>
          <Link to={SETUP_HREF} data-testid="create-course">
            {t("courses.create")}
          </Link>
        </Button>
      }
    >
      {courses.isPending || settings.isPending ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      ) : courses.isError ? (
        <p className="text-sm text-red-600" role="alert">
          {t("courses.loadError")}
        </p>
      ) : groups.length === 0 ? (
        // AF-050 (plan 4.6, addendum 5.1): the platform's first action, with its own button.
        // AF-049 (4.5): «لم يُعدّ مقرر بعد.» with «ابدئي إعداد مقرر العام», the wizard.
        <EmptyState
          title={t("courses.admin.emptyOne")}
          description={t("courses.admin.emptyOneHint")}
          primaryAction={{ label: t("courses.admin.startSetup"), to: SETUP_HREF }}
        />
      ) : (
        <div className="space-y-6">
          {groups.map((g) => (
            <YearSection
              key={g.key}
              group={g}
              years={years.data ?? []}
              one={one}
              setupFrom={setupFrom?.key === g.key ? setupFrom.courseId : null}
            />
          ))}
        </div>
      )}
      <CourseSettingsCard />
    </PageShell>
  );
}

function YearSection({
  group,
  years,
  one,
  setupFrom,
}: {
  group: YearGroup;
  years: AcademicYear[];
  /** AF-049: one مقرر a year (D18). */
  one: boolean;
  /** AF-049: the مقرر «إعداد العام القادم» starts from, on this year only. */
  setupFrom: string | null;
}) {
  const { t } = useTranslation();
  const y = group.year;
  return (
    <section aria-label={t("courses.years.heading", { name: group.name })} data-testid="year-group" className="space-y-3">
      <div className="rounded-2xl border border-gray-100 bg-gray-50/70 p-3">
        <h2 className="break-words text-base font-semibold text-[var(--color-text)]" data-testid="year-heading">
          {t("courses.years.heading", { name: group.name })}
        </h2>
        {y ? (
          <p className="mt-0.5 text-sm text-[var(--color-text-muted)]" data-testid="year-totals">
            {one
              ? t("courses.years.totalsOne", { series: y.series_count, enrolled: y.enrolled_count })
              : t("courses.years.totals", { courses: y.courses_count, series: y.series_count, enrolled: y.enrolled_count })}
          </p>
        ) : null}
        {y ? (
          one ? (
            <OneYearActions year={y} course={yearCourseOf(group.courses)} setupFrom={setupFrom} />
          ) : (
            <YearActions year={y} years={years} />
          )
        ) : null}
      </div>
      {group.courses.length > 0 ? (
        <ul className="space-y-3">
          {group.courses.map((c) => (
            <CourseRow key={c.id} course={c} one={one} />
          ))}
        </ul>
      ) : null}
    </section>
  );
}

function CourseRow({ course: c, one }: { course: Course; one: boolean }) {
  const { t, i18n } = useTranslation();
  const { medium } = useLocaleDate();
  const [copying, setCopying] = useState(false);
  const [message, setMessage] = useState<Message | null>(null);
  return (
    <li className="space-y-2">
      <Link
        to={`/admin/courses/${c.id}`}
        className="block rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-4 shadow-sm hover:border-[var(--color-primary)]/40"
        data-testid="course-row"
      >
        <div className="flex flex-wrap items-center justify-between gap-2">
          <span className="min-w-0 break-words font-semibold text-[var(--color-text)]">
            {courseTitleWithYear(t, c, i18n.language || "ar")}
          </span>
          <CourseStateBadge state={c.state} />
        </div>
        {/* AF-049 (4.2, A2): set on its page («اختاري السورة»), while it can still change (not finished). */}
        {c.surah === null && c.state !== "finished" && !isArchived(c) ? (
          <p className="mt-1 text-sm font-medium text-amber-900" data-testid="course-no-surah">
            {t("courses.admin.noSurah")}
          </p>
        ) : null}
        <p className="mt-1 text-sm text-[var(--color-text-muted)]">
          {t("courses.fields.teaching")}: {medium(courseDay(c.teaching_starts_on))} – {medium(courseDay(c.teaching_ends_on))}
        </p>
        <p className="text-sm text-[var(--color-text-muted)]">
          {t("courses.fields.registration")}: {medium(c.registration_opens_at)} – {medium(c.registration_closes_at)}
        </p>
      </Link>
      <div className="flex flex-wrap items-center gap-2 px-1">
        {!one && !copying && c.state !== "archived" ? (
          <Button
            type="button"
            variant="ghost"
            size="sm"
            onClick={() => {
              setMessage(null);
              setCopying(true);
            }}
            data-testid="clone-in-year"
          >
            {t("courses.cloneInYear.action")}
          </Button>
        ) : null}
        <Notice message={message} />
      </div>
      {copying ? (
        <CloneInYearForm
          course={c}
          onDone={(r) => {
            setCopying(false);
            setMessage({ kind: "ok", text: t("courses.cloneInYear.done", { name: r.name_ar }), link: `/admin/courses/${r.id}` });
          }}
          onCancel={() => setCopying(false)}
        />
      ) : null}
    </li>
  );
}

/** «نسخ داخل العام»: a new name; the rest comes from the source (no series). */
function CloneInYearForm({
  course,
  onDone,
  onCancel,
}: {
  course: Course;
  onDone: (r: CloneResult) => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const [nameAr, setNameAr] = useState("");
  const [nameEn, setNameEn] = useState("");
  const [error, setError] = useState<string | null>(null);
  const clone = useCloneInYear(course.id, onDone, (m, err) => setError(courseErrorText(t, err, m)));
  function submit(e: FormEvent) {
    e.preventDefault();
    setError(null);
    if (!nameAr.trim()) {
      setError(t("courses.errors.invalid_name"));
      return;
    }
    clone.mutate(cloneInYearBody(course, nameAr.trim(), nameEn.trim() || null));
  }
  return (
    <form className="space-y-3 rounded-2xl border border-gray-100 p-3" onSubmit={submit} data-testid="clone-in-year-form">
      <h3 className="break-words text-sm font-semibold text-[var(--color-text)]">
        {t("courses.cloneInYear.title", { name: course.name_ar })}
      </h3>
      <p className="text-xs text-[var(--color-text-muted)]">{t("courses.cloneInYear.hint")}</p>
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
        <label className="block min-w-0 text-sm font-medium text-[var(--color-text)]">
          {t("courses.fields.nameAr")}
          <input className={`${courseInputClass} mt-1`} dir="rtl" value={nameAr} maxLength={120} onChange={(e) => setNameAr(e.target.value)} />
        </label>
        <label className="block min-w-0 text-sm font-medium text-[var(--color-text)]">
          {t("courses.fields.nameEn")}
          <input className={`${courseInputClass} mt-1`} dir="ltr" value={nameEn} maxLength={120} onChange={(e) => setNameEn(e.target.value)} />
        </label>
      </div>
      {error ? (
        <p className="text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" size="sm" disabled={clone.isPending}>
          {t("courses.cloneInYear.submit")}
        </Button>
        <Button type="button" variant="ghost" size="sm" onClick={onCancel}>
          {t("common.cancel")}
        </Button>
      </div>
    </form>
  );
}

/** AF-049 W2: a year's actions under one مقرر a year. */
function OneYearActions({
  year,
  course,
  setupFrom,
}: {
  year: AcademicYear;
  course: Course | null;
  setupFrom: string | null;
}) {
  const { t, i18n } = useTranslation();
  const [renaming, setRenaming] = useState(false);
  const [message, setMessage] = useState<Message | null>(null);
  const archive = useArchiveYear(
    (r) =>
      setMessage({
        kind: "ok",
        text:
          r.archived > 0
            ? t("courses.years.archiveOneDone")
            : t("courses.years.archiveDone", { archived: r.archived, skipped: r.skipped }),
      }),
    (m, err) => setMessage({ kind: "error", text: courseErrorText(t, err, m) }),
  );
  const finished = course !== null && course.state === "finished" && !isArchived(course);
  return (
    <div className="mt-2 space-y-2">
      <div className="flex flex-wrap gap-2" role="group" aria-label={t("courses.years.actions")}>
        {setupFrom ? (
          <Button asChild variant="outline" size="sm">
            <Link to={`${SETUP_HREF}?from=${encodeURIComponent(setupFrom)}`} data-testid="year-setup-next">
              {t("courses.years.setupNext")}
            </Link>
          </Button>
        ) : null}
        {finished ? (
          <Button
            type="button"
            variant="outline"
            size="sm"
            disabled={archive.isPending}
            onClick={() => {
              setMessage(null);
              setRenaming(false);
              if (
                window.confirm(
                  t("courses.years.archiveOneConfirm", { course: courseTitle(t, course, i18n.language || "ar"), name: year.name }),
                )
              )
                archive.mutate(year.id);
            }}
            data-testid="year-archive-one"
          >
            {t("courses.years.archiveOne")}
          </Button>
        ) : null}
        <Button
          type="button"
          variant="ghost"
          size="sm"
          onClick={() => {
            setMessage(null);
            setRenaming((v) => !v);
          }}
          data-testid="year-rename"
        >
          {t("courses.years.rename")}
        </Button>
      </div>
      {renaming ? (
        <RenameYearForm
          year={year}
          onDone={() => {
            setRenaming(false);
            setMessage({ kind: "ok", text: t("courses.years.renameDoneOne") });
          }}
          onCancel={() => setRenaming(false)}
        />
      ) : null}
      <Notice message={message} />
    </div>
  );
}

type YearMode = null | "copy" | "rename" | "merge";

function YearActions({ year, years }: { year: AcademicYear; years: AcademicYear[] }) {
  const { t } = useTranslation();
  const [mode, setMode] = useState<YearMode>(null);
  const [message, setMessage] = useState<Message | null>(null);
  const others = years.filter((y) => y.id !== year.id);
  const fail = (m: string, err: unknown) => setMessage({ kind: "error", text: courseErrorText(t, err, m) });
  const archive = useArchiveYear(
    (r) => setMessage({ kind: "ok", text: t("courses.years.archiveDone", { archived: r.archived, skipped: r.skipped }) }),
    fail,
  );
  const open = (m: YearMode) => {
    setMessage(null);
    setMode(mode === m ? null : m);
  };
  return (
    <div className="mt-2 space-y-2">
      <div className="flex flex-wrap gap-2" role="group" aria-label={t("courses.years.actions")}>
        <Button type="button" variant="outline" size="sm" onClick={() => open("copy")} data-testid="year-copy">
          {t("courses.years.copy")}
        </Button>
        <Button
          type="button"
          variant="outline"
          size="sm"
          disabled={archive.isPending}
          onClick={() => {
            setMessage(null);
            setMode(null);
            if (window.confirm(t("courses.years.archiveConfirm", { name: year.name }))) archive.mutate(year.id);
          }}
          data-testid="year-archive"
        >
          {t("courses.years.archive")}
        </Button>
        <Button type="button" variant="ghost" size="sm" onClick={() => open("rename")} data-testid="year-rename">
          {t("courses.years.rename")}
        </Button>
        <Button type="button" variant="ghost" size="sm" onClick={() => open("merge")} data-testid="year-merge">
          {t("courses.years.merge")}
        </Button>
      </div>
      {mode === "copy" ? (
        <CopyYearForm
          year={year}
          others={others}
          onDone={(text) => {
            setMode(null);
            setMessage({ kind: "ok", text });
          }}
          onCancel={() => setMode(null)}
        />
      ) : mode === "rename" ? (
        <RenameYearForm
          year={year}
          onDone={() => {
            setMode(null);
            setMessage({ kind: "ok", text: t("courses.years.renameDone") });
          }}
          onCancel={() => setMode(null)}
        />
      ) : mode === "merge" ? (
        <MergeYearForm
          year={year}
          others={others}
          onDone={() => {
            setMode(null);
            setMessage({ kind: "ok", text: t("courses.years.mergeDone") });
          }}
          onCancel={() => setMode(null)}
        />
      ) : null}
      <Notice message={message} />
    </div>
  );
}

const panelClass = "space-y-3 rounded-xl border border-gray-200 bg-white p-3";
const fieldClass = "block min-w-0 text-sm font-medium text-[var(--color-text)]";

function CopyYearForm({
  year,
  others,
  onDone,
  onCancel,
}: {
  year: AcademicYear;
  others: AcademicYear[];
  onDone: (text: string) => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const [target, setTarget] = useState("new");
  const [name, setName] = useState("");
  const [weeks, setWeeks] = useState("52");
  const [error, setError] = useState<string | null>(null);
  const copy = useCopyYear(
    (r) => onDone(t("courses.years.copyDone", { name: r.year.name, n: r.courses.length })),
    (m, err) => setError(courseErrorText(t, err, m)),
  );
  function submit(e: FormEvent) {
    e.preventDefault();
    setError(null);
    const w = Number(weeks.trim());
    if (!/^\d{1,3}$/.test(weeks.trim()) || w < 1 || w > 104) {
      setError(t("courses.years.weeksInvalid"));
      return;
    }
    if (target === "new" && !name.trim()) {
      setError(t("courses.years.nameRequired"));
      return;
    }
    copy.mutate(
      target === "new" ? { id: year.id, name: name.trim(), weeks: w } : { id: year.id, academic_year_id: target, weeks: w },
    );
  }
  return (
    <form className={panelClass} onSubmit={submit} data-testid="year-copy-form">
      <h3 className="break-words text-sm font-semibold text-[var(--color-text)]">{t("courses.years.copyTitle", { name: year.name })}</h3>
      <p className="text-xs text-[var(--color-text-muted)]">{t("courses.years.copyHint")}</p>
      <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <label className={fieldClass}>
          {t("courses.years.copyTarget")}
          <select className={`${courseInputClass} mt-1`} value={target} onChange={(e) => setTarget(e.target.value)}>
            <option value="new">{t("courses.years.copyNew")}</option>
            {others.map((y) => (
              <option key={y.id} value={y.id}>
                {y.name}
              </option>
            ))}
          </select>
        </label>
        {target === "new" ? (
          <label className={fieldClass}>
            {t("courses.years.copyName")}
            <input className={`${courseInputClass} mt-1`} value={name} maxLength={40} onChange={(e) => setName(e.target.value)} />
          </label>
        ) : null}
        <div className="min-w-0">
          <label className={fieldClass}>
            {t("courses.years.copyWeeks")}
            <input
              type="number"
              inputMode="numeric"
              min={1}
              max={104}
              className={`${courseInputClass} mt-1`}
              value={weeks}
              aria-describedby={`copy-weeks-hint-${year.id}`}
              onChange={(e) => setWeeks(e.target.value)}
            />
          </label>
          <p id={`copy-weeks-hint-${year.id}`} className="mt-1 text-xs text-[var(--color-text-muted)]">
            {t("courses.years.copyWeeksHint")}
          </p>
        </div>
      </div>
      {error ? (
        <p className="text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" size="sm" disabled={copy.isPending}>
          {t("courses.years.copySubmit")}
        </Button>
        <Button type="button" variant="ghost" size="sm" onClick={onCancel}>
          {t("common.cancel")}
        </Button>
      </div>
    </form>
  );
}

function RenameYearForm({ year, onDone, onCancel }: { year: AcademicYear; onDone: () => void; onCancel: () => void }) {
  const { t } = useTranslation();
  const [name, setName] = useState(year.name);
  const [error, setError] = useState<string | null>(null);
  const rename = useRenameYear(onDone, (m, err) => setError(courseErrorText(t, err, m)));
  function submit(e: FormEvent) {
    e.preventDefault();
    setError(null);
    if (!name.trim()) {
      setError(t("courses.years.nameRequired"));
      return;
    }
    rename.mutate({ id: year.id, name: name.trim() });
  }
  return (
    <form className={panelClass} onSubmit={submit} data-testid="year-rename-form">
      <label className={fieldClass}>
        {t("courses.years.renameLabel")}
        <input className={`${courseInputClass} mt-1 sm:max-w-60`} value={name} maxLength={40} onChange={(e) => setName(e.target.value)} />
      </label>
      {error ? (
        <p className="text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" size="sm" disabled={rename.isPending}>
          {t("common.save")}
        </Button>
        <Button type="button" variant="ghost" size="sm" onClick={onCancel}>
          {t("common.cancel")}
        </Button>
      </div>
    </form>
  );
}

function MergeYearForm({
  year,
  others,
  onDone,
  onCancel,
}: {
  year: AcademicYear;
  others: AcademicYear[];
  onDone: () => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const [into, setInto] = useState("");
  const [error, setError] = useState<string | null>(null);
  const merge = useMergeYear(onDone, (m, err) => setError(courseErrorText(t, err, m)));
  const target = others.find((y) => y.id === into);
  function submit(e: FormEvent) {
    e.preventDefault();
    setError(null);
    if (!target) return;
    if (window.confirm(t("courses.years.mergeConfirm", { from: year.name, into: target.name })))
      merge.mutate({ id: year.id, into_id: target.id });
  }
  if (others.length === 0) {
    return (
      <p className="text-sm text-[var(--color-text-muted)]" data-testid="year-merge-none">
        {t("courses.years.mergeNone")}
      </p>
    );
  }
  return (
    <form className={panelClass} onSubmit={submit} data-testid="year-merge-form">
      <label className={fieldClass}>
        {t("courses.years.mergeInto")}
        <select className={`${courseInputClass} mt-1 sm:max-w-60`} value={into} onChange={(e) => setInto(e.target.value)}>
          <option value="">{t("courses.years.choose")}</option>
          {others.map((y) => (
            <option key={y.id} value={y.id}>
              {y.name}
            </option>
          ))}
        </select>
      </label>
      {error ? (
        <p className="text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" size="sm" variant="danger" disabled={!target || merge.isPending}>
          {t("courses.years.merge")}
        </Button>
        <Button type="button" variant="ghost" size="sm" onClick={onCancel}>
          {t("common.cancel")}
        </Button>
      </div>
    </form>
  );
}
