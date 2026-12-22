// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-050 (plan 4.3): the steps of the «ابدئي من هنا» card, per role, from the
// facts of `GET /api/me/guidance`. Pure: the dates are formatted by the caller.
//
// Rules (plan D8, D9, D12, D21):
// - Each step is judged by its own condition: done, blocked (locked, with a
//   reason) or actionable.
// - The first actionable step is the "next" one and carries the card's only
//   button. Later actionable steps are "open" (their title is a link).
// - A step is done when at least one of its thing exists.
// - Steps count only the year's مقرر (open مقررات); a free حلقة never ticks one.
// - Between years (no open مقرر) a student, an أميرة or a مشرفة who took part in
//   an earlier year gets no card; staff get «جهّزي مقرر العام» as the next step.

import type { User } from "../types";
import type { GuidanceFacts } from "../data/guidance";
import { can } from "./permissions";

export type StepState = "done" | "next" | "open" | "locked";

export interface StepLink {
  labelKey: string;
  to: string;
}

export type StepParams = Record<string, string | number>;

export interface Step {
  id: string;
  titleKey: string;
  state: StepState;
  noteKey?: string;
  noteParams?: StepParams;
  /** The button of the next step; the title link of an open one. */
  action?: StepLink;
  /** What she can look at while the step waits (shown when no step is next). */
  meanwhile?: StepLink;
  /** A screen key of `data/helpScreens.ts`: the «شرح بالفيديو» button of the next step. */
  helpScreen?: string;
}

export interface FirstSteps {
  steps: Step[];
  /** Plain links under the list («روابط مفيدة»); not steps. */
  links: StepLink[];
  /** The academic year the steps speak about; a new one unfolds a folded card. */
  yearKey: string;
  /** Nothing to show: every step is done, or (between years) she took part before. */
  allDone: boolean;
  /** When no step is next: the first unfinished step's "meanwhile" link, if any. */
  waiting: StepLink | null;
}

export interface DateFormat {
  /** A calendar day `YYYY-MM-DD`. */
  day: (ymd: string) => string;
  /** An instant (ISO date-time). */
  instant: (iso: string) => string;
}

type Draft = {
  id: string;
  titleKey: string;
  done: boolean;
  blocked: boolean;
  noteKey?: string;
  noteParams?: StepParams;
  action?: StepLink;
  meanwhile?: StepLink;
  helpScreen?: string;
};

const DEMO: StepLink = { labelKey: "guidance.steps.teacher.demo", to: "/demo" };

function done(id: string, titleKey: string, extra: Partial<Draft> = {}): Draft {
  return { id, titleKey, done: true, blocked: false, ...extra };
}

function locked(id: string, titleKey: string, noteKey: string, extra: Partial<Draft> = {}): Draft {
  return { id, titleKey, done: false, blocked: true, noteKey, ...extra };
}

function actionable(id: string, titleKey: string, action: StepLink, extra: Partial<Draft> = {}): Draft {
  return { id, titleKey, done: false, blocked: false, action, ...extra };
}

/** True while today (by the server's clock) is before the given day. */
function beforeDay(nowIso: string, ymd: string | null): boolean {
  if (!ymd) return false;
  return nowIso.slice(0, 10) < ymd;
}

function finish(drafts: Draft[], links: StepLink[], yearKey: string): FirstSteps {
  let nextGiven = false;
  const steps: Step[] = drafts.map((d) => {
    let state: StepState;
    if (d.done) state = "done";
    else if (d.blocked) state = "locked";
    else if (!nextGiven) {
      state = "next";
      nextGiven = true;
    } else state = "open";
    const step: Step = { id: d.id, titleKey: d.titleKey, state };
    if (d.noteKey) step.noteKey = d.noteKey;
    if (d.noteParams) step.noteParams = d.noteParams;
    if (d.action && state !== "done" && state !== "locked") step.action = d.action;
    if (d.meanwhile && state === "locked") step.meanwhile = d.meanwhile;
    if (d.helpScreen) step.helpScreen = d.helpScreen;
    return step;
  });
  const allDone = steps.every((s) => s.state === "done");
  const waiting = nextGiven ? null : (steps.find((s) => s.state === "locked" && s.meanwhile)?.meanwhile ?? null);
  return { steps, links, yearKey, allDone, waiting };
}

function none(yearKey: string): FirstSteps {
  return { steps: [], links: [], yearKey, allDone: true, waiting: null };
}

function studentSteps(f: GuidanceFacts, fmt: DateFormat, yearKey: string): FirstSteps {
  const S = f.student;
  if (!S) return none(yearKey);
  if (f.open_courses === 0 && S.ever_seated) return none(yearKey);
  const C = f.course;
  const seat = S.seat;
  const approved = seat?.status === "approved";
  const title2 = "guidance.steps.student.choose.title";
  let choose: Draft;
  if (approved) choose = done("choose", title2);
  else if (seat?.status === "pending")
    choose = locked("choose", title2, "guidance.steps.student.choose.pending", { noteParams: { series: seat.room_name } });
  else if (!C) choose = locked("choose", title2, "guidance.steps.student.choose.noCourse");
  else if (C.state === "preparing")
    choose = locked("choose", title2, "guidance.steps.student.choose.preparing", {
      noteParams: { date: fmt.instant(C.registration_opens_at) },
      meanwhile: { labelKey: "guidance.steps.student.choose.browse", to: "/choose-series" },
    });
  else if (C.state === "registration")
    choose = actionable(
      "choose",
      title2,
      { labelKey: "guidance.steps.student.choose.action", to: "/choose-series" },
      { noteKey: "guidance.steps.student.choose.open", noteParams: { date: fmt.instant(C.registration_closes_at) } },
    );
  else choose = locked("choose", title2, "guidance.steps.student.choose.closed");
  choose.helpScreen = "choose-series";

  const title3 = "guidance.steps.student.attend.title";
  let attend: Draft;
  if (S.attended > 0) attend = done("attend", title3);
  else if (!approved || !seat) attend = locked("attend", title3, "guidance.steps.student.attend.locked");
  else
    attend = actionable(
      "attend",
      title3,
      { labelKey: "guidance.steps.student.attend.action", to: `/rooms/${seat.room_id}` },
      { noteKey: "guidance.steps.student.attend.next", helpScreen: "join" },
    );

  return finish([done("account", "guidance.steps.account.student"), choose, attend], [], yearKey);
}

function teacherSteps(f: GuidanceFacts, fmt: DateFormat, yearKey: string): FirstSteps {
  const T = f.teaching;
  if (!T) return none(yearKey);
  if (f.open_courses === 0 && T.ever_series) return none(yearKey);
  const C = f.course;

  const tSeries = "guidance.steps.teacher.series.title";
  let series: Draft;
  if (T.series_confirmed > 0) series = done("series", tSeries);
  else if (!C) series = locked("series", tSeries, "guidance.steps.teacher.series.noCourse", { meanwhile: DEMO });
  else if (T.series_draft > 0)
    series = actionable(
      "series",
      tSeries,
      { labelKey: "guidance.steps.teacher.series.confirm", to: "/my-series" },
      { noteKey: "guidance.steps.teacher.series.draft" },
    );
  else if (C.state === "preparing")
    series = actionable(
      "series",
      tSeries,
      { labelKey: "guidance.steps.teacher.series.action", to: "/my-series" },
      {
        noteKey: C.last_day_to_add ? "guidance.steps.teacher.series.open" : undefined,
        noteParams: C.last_day_to_add ? { date: fmt.day(C.last_day_to_add) } : undefined,
      },
    );
  else series = locked("series", tSeries, "guidance.steps.teacher.series.closed");
  series.helpScreen = "my-series";

  const drafts: Draft[] = [done("account", "guidance.steps.account.staff"), series];

  if (f.series_approval) {
    const tApp = "guidance.steps.teacher.approval.title";
    let approval: Draft;
    if (T.series_offered > 0) approval = done("approval", tApp);
    else if (T.series_confirmed === 0) approval = locked("approval", tApp, "guidance.steps.teacher.afterSeries");
    else if (T.series_returned > 0)
      approval = actionable(
        "approval",
        tApp,
        { labelKey: "guidance.steps.teacher.approval.action", to: "/my-series" },
        { noteKey: "guidance.steps.teacher.approval.returned" },
      );
    else approval = locked("approval", tApp, "guidance.steps.teacher.approval.pending", { meanwhile: DEMO });
    approval.helpScreen = "my-series";
    drafts.push(approval);
  }

  const tStud = "guidance.steps.teacher.students.title";
  let students: Draft;
  if (T.course_students > 0) students = done("students", tStud);
  else if (T.series_offered === 0 || !C) students = locked("students", tStud, "guidance.steps.teacher.afterSeries");
  else if (C.state === "preparing")
    students = locked("students", tStud, "guidance.steps.teacher.students.preparing", {
      noteParams: { date: fmt.instant(C.registration_opens_at) },
      meanwhile: DEMO,
    });
  else if (C.state === "registration")
    students = locked("students", tStud, "guidance.steps.teacher.students.open", {
      noteParams: { date: fmt.instant(C.registration_closes_at) },
      meanwhile: { labelKey: "guidance.steps.teacher.students.view", to: "/rooms" },
    });
  else students = locked("students", tStud, "guidance.steps.teacher.students.closed");
  drafts.push(students);

  const tFirst = "guidance.steps.teacher.first.title";
  let first: Draft;
  if (T.course_sessions_held > 0) first = done("first", tFirst);
  else if (T.course_students === 0) first = locked("first", tFirst, "guidance.steps.teacher.first.locked");
  else if (C && beforeDay(f.now, C.teaching_starts_on))
    first = locked("first", tFirst, "guidance.steps.startsOn", {
      noteParams: { date: fmt.day(C.teaching_starts_on!) },
      meanwhile: DEMO,
    });
  else
    first = actionable(
      "first",
      tFirst,
      { labelKey: "guidance.steps.teacher.first.action", to: "/calendar" },
      { noteKey: "guidance.steps.teacher.first.next", helpScreen: "calendar" },
    );
  drafts.push(first);

  return finish(drafts, [], yearKey);
}

function supervisorSteps(user: User, f: GuidanceFacts, fmt: DateFormat, yearKey: string): FirstSteps {
  const X = f.scope;
  if (!X) return none(yearKey);
  if (f.open_courses === 0 && X.ever_series) return none(yearKey);
  const C = f.course;

  const tTeachers = "guidance.steps.supervisor.teachers.title";
  const teachers =
    X.teachers > 0
      ? done("teachers", tTeachers)
      : locked("teachers", tTeachers, "guidance.steps.supervisor.teachers.none");
  teachers.helpScreen = "supervision-teachers";

  const tSeries = "guidance.steps.supervisor.series.title";
  const review: StepLink = { labelKey: "guidance.steps.reviewSeries", to: "/supervision/series" };
  let series: Draft;
  if (X.series_offered > 0)
    series = done("series", tSeries, {
      noteKey: X.series_pending > 0 ? "guidance.steps.supervisor.series.pending" : undefined,
      noteParams: X.series_pending > 0 ? { n: X.series_pending } : undefined,
    });
  else if (X.teachers === 0) series = locked("series", tSeries, "guidance.steps.supervisor.series.locked");
  else if (X.series_pending > 0)
    series = actionable("series", tSeries, review, {
      noteKey: "guidance.steps.supervisor.series.pending",
      noteParams: { n: X.series_pending },
    });
  else if (!C) series = locked("series", tSeries, "guidance.steps.noCourse");
  else
    series = locked("series", tSeries, "guidance.steps.seriesAdded", {
      noteParams: { with: X.teachers_with_series, all: X.teachers },
      meanwhile: { labelKey: "courses.overview.nav", to: "/supervision/series" },
    });
  series.helpScreen = "series-overview";

  const tFollow = "guidance.steps.supervisor.follow.title";
  let follow: Draft;
  if (X.course_sessions_held > 0) follow = done("follow", tFollow);
  else if (X.series_offered === 0) follow = locked("follow", tFollow, "guidance.steps.supervisor.follow.locked");
  else if (C && beforeDay(f.now, C.teaching_starts_on))
    follow = locked("follow", tFollow, "guidance.steps.startsOn", { noteParams: { date: fmt.day(C.teaching_starts_on!) } });
  else follow = locked("follow", tFollow, "guidance.steps.supervisor.follow.none");
  follow.helpScreen = "attendance-open";

  const links: StepLink[] = [];
  if (can(user, "places_manage") && !can(user, "operations_settings"))
    links.push({ labelKey: "courses.nav.places", to: "/supervision/places" });
  if (can(user, "series_manage"))
    links.push({ labelKey: "guidance.steps.supervisor.teachToo", to: "/my-series" });

  return finish([done("account", "guidance.steps.account.staff"), teachers, series, follow], links, yearKey);
}

/**
 * The link of staff step `year_setup`. AF-049 (contract 7): the wizard
 * «إعداد مقرر العام» (`/admin/courses/setup`) when there is no draft; a draft
 * keeps its own page (open it and publish).
 */
export function yearSetupHref(f: GuidanceFacts): string {
  const draft = f.platform?.draft_course_id;
  return draft ? `/admin/courses/${draft}` : "/admin/courses/setup";
}

function staffSteps(user: User, f: GuidanceFacts, fmt: DateFormat, yearKey: string): FirstSteps {
  const P = f.platform;
  const X = f.scope;
  if (!P || !X) return none(yearKey);
  const C = f.course;

  const tYear = "guidance.steps.staff.year.title";
  let year: Draft;
  if (f.open_courses > 0) year = done("year_setup", tYear);
  else if (P.courses_draft > 0 && P.draft_course_id)
    year = actionable(
      "year_setup",
      tYear,
      { labelKey: "guidance.steps.staff.year.actionPublish", to: yearSetupHref(f) },
      { noteKey: "guidance.steps.staff.year.draft" },
    );
  else
    year = actionable(
      "year_setup",
      tYear,
      { labelKey: "guidance.steps.staff.year.actionCreate", to: yearSetupHref(f) },
      { noteKey: "guidance.steps.staff.year.create" },
    );
  year.helpScreen = "courses";

  const tTeam = "guidance.steps.staff.team.title";
  const team =
    P.teachers > 0
      ? done("team", tTeam)
      : actionable(
          "team",
          tTeam,
          { labelKey: "users.staffInvite.open", to: "/users?invite=1" },
          {
            noteKey: "guidance.steps.staff.team.count",
            noteParams: { teachers: P.teachers, supervisors: P.supervisors },
          },
        );
  team.helpScreen = "users#invite";

  const drafts: Draft[] = [done("account", "guidance.steps.account.staff"), year, team];

  if (P.supervisors > 0) {
    const tAssign = "guidance.steps.staff.assign.title";
    let assign: Draft;
    if (P.teachers > P.teachers_unassigned)
      assign = done("assign", tAssign, {
        noteKey: P.teachers_unassigned > 0 ? "guidance.steps.staff.assign.count" : undefined,
        noteParams: P.teachers_unassigned > 0 ? { n: P.teachers_unassigned } : undefined,
      });
    else if (P.teachers === 0) assign = locked("assign", tAssign, "guidance.steps.staff.afterTeam");
    else
      assign = actionable(
        "assign",
        tAssign,
        { labelKey: "guidance.steps.staff.assign.action", to: "/admin/supervision" },
        { noteKey: "guidance.steps.staff.assign.count", noteParams: { n: P.teachers_unassigned } },
      );
    assign.helpScreen = "supervision-board";
    drafts.push(assign);
  }

  const tSeries = "guidance.steps.staff.series.title";
  const launch: StepLink | undefined = C
    ? { labelKey: "guidance.steps.staff.series.launch", to: `/admin/courses/${C.id}` }
    : undefined;
  let series: Draft;
  if (X.series_offered > 0)
    series = done("series", tSeries, {
      noteKey: X.series_pending > 0 ? "guidance.steps.staff.series.pending" : undefined,
      noteParams: X.series_pending > 0 ? { n: X.series_pending } : undefined,
    });
  else if (f.open_courses === 0 || !C) series = locked("series", tSeries, "guidance.steps.staff.afterCourse");
  else if (P.teachers === 0) series = locked("series", tSeries, "guidance.steps.staff.afterTeam");
  else if (X.series_pending > 0)
    series = actionable(
      "series",
      tSeries,
      { labelKey: "guidance.steps.reviewSeries", to: "/supervision/series" },
      { noteKey: "guidance.steps.staff.series.pending", noteParams: { n: X.series_pending } },
    );
  else if (C.state === "preparing")
    series = locked("series", tSeries, "guidance.steps.staff.series.preparing", {
      noteParams: {
        with: X.teachers_with_series,
        all: P.teachers,
        date: C.last_day_to_add ? fmt.day(C.last_day_to_add) : "",
      },
      meanwhile: launch,
    });
  else series = locked("series", tSeries, "guidance.steps.staff.series.late", { meanwhile: launch });
  series.helpScreen = "course";
  drafts.push(series);

  const tReg = "guidance.steps.staff.reg.title";
  let reg: Draft;
  if (C && (C.state === "registration" || C.state === "running")) reg = done("registration", tReg);
  else if (f.open_courses === 0 || !C) reg = locked("registration", tReg, "guidance.steps.staff.afterCourse");
  else
    reg = locked("registration", tReg, "guidance.steps.staff.reg.date", {
      noteParams: { date: fmt.instant(C.registration_opens_at) },
    });
  reg.helpScreen = "course";
  drafts.push(reg);

  const links: StepLink[] = [];
  if (can(user, "operations_settings")) links.push({ labelKey: "adminSettings.nav", to: "/admin/settings" });
  if (can(user, "certificate_templates")) links.push({ labelKey: "guidance.links.templates", to: "/admin/certificates" });
  if (can(user, "operations_settings") && f.help_videos === 0)
    links.push({ labelKey: "guidance.links.helpVideosEmpty", to: "/admin/help-videos" });
  if (can(user, "app_settings")) links.push({ labelKey: "rolePermissions.nav", to: "/admin/roles" });
  if (can(user, "staff_manage")) links.push({ labelKey: "guidance.links.inviteStaff", to: "/users?invite=1" });

  return finish(drafts, links, yearKey);
}

/**
 * AF-065 phase 2: the أميرة's steps for a مشرفة المنصة who teaches, shown in
 * «حلقاتي» only (her staff card does not grow), and only while a group of hers
 * is in an open مقرر.
 */
export function buildTeachingSteps(facts: GuidanceFacts | null | undefined, fmt: DateFormat): FirstSteps | null {
  const course = facts?.teaching_course;
  if (!facts?.teaching || !course) return null;
  return teacherSteps({ ...facts, course }, fmt, course.academic_year_id ?? "none");
}

/**
 * The card for this user, or null when the facts are missing (the home page
 * then shows today's blocks: plan D4).
 */
export function buildSteps(user: User | null, facts: GuidanceFacts | null | undefined, fmt: DateFormat): FirstSteps | null {
  if (!user || !facts) return null;
  const yearKey = facts.course?.academic_year_id ?? "none";
  switch (user.role) {
    case "student":
      return studentSteps(facts, fmt, yearKey);
    case "teacher":
      return teacherSteps(facts, fmt, yearKey);
    case "supervisor":
      return supervisorSteps(user, facts, fmt, yearKey);
    case "admin":
    case "platform_staff":
      return staffSteps(user, facts, fmt, yearKey);
    default:
      return null;
  }
}
