// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-050 (plan 4.5): whether a menu entry is shown, greyed with a short reason,
// or hidden, from the facts of `GET /api/me/guidance`. Pure.
//
// - Greyed is the default for "nothing here yet": the entry keeps its place, is
//   still a working link, and says why in two to four words (plan D13, D16).
// - Hidden only when she can do nothing there, the page tells her nothing and
//   nothing sends her there: «فيديوهات الشرح» with an empty catalogue (D14).
// - No facts: every entry as today (D4). A positive badge forces "shown".
// - Set-up pages where she acts are always shown (D15); a step's target is never
//   hidden.

import type { User } from "../types";
import type { GuidanceFacts } from "../data/guidance";

export type MenuEntryId =
  | "home"
  | "myTeachers"
  | "seriesOverview"
  | "attendanceOpen"
  | "chooseSeries"
  | "mySeries"
  | "places"
  | "changeRequests"
  | "myChangeRequests"
  | "calendar"
  | "rooms"
  | "recitations"
  | "myCertificates"
  | "help"
  | "users"
  | "courses"
  | "supervision"
  | "certificatesAdmin"
  | "analytics"
  | "funnel"
  | "invites"
  | "settings"
  | "helpAdmin"
  | "roles"
  | "audit";

export type MenuState = { kind: "shown" } | { kind: "muted"; reasonKey: string } | { kind: "hidden" };

const SHOWN: MenuState = { kind: "shown" };
const muted = (reason: string): MenuState => ({ kind: "muted", reasonKey: `guidance.menu.${reason}` });

/** The largest of the counts she has (a missing group counts as nothing). */
function most(...values: (number | undefined)[]): number {
  return Math.max(0, ...values.filter((v): v is number => typeof v === "number"));
}

export function menuState(
  id: MenuEntryId,
  user: User | null,
  facts: GuidanceFacts | null | undefined,
  badge?: number,
): MenuState {
  if (!user || !facts) return SHOWN;
  if (badge && badge > 0) return SHOWN;
  const S = facts.student;
  const T = facts.teaching;
  const X = facts.scope;
  const P = facts.platform;
  switch (id) {
    case "myTeachers":
      if (!X) return SHOWN;
      return X.teachers > 0 ? SHOWN : muted("noTeachers");
    case "seriesOverview":
      if (!X) return SHOWN;
      return X.series_offered + X.series_pending > 0 ? SHOWN : muted("noSeries");
    case "attendanceOpen":
      if (!X) return SHOWN;
      return X.sessions_completed > 0 ? SHOWN : muted("afterFirstSession");
    case "chooseSeries":
    case "mySeries":
      return facts.course ? SHOWN : muted("noCourse");
    case "changeRequests":
      if (!X) return SHOWN;
      return X.change_requests > 0 ? SHOWN : muted("noRequests");
    case "myChangeRequests":
      if (!T) return SHOWN;
      return T.sessions_upcoming > 0 || T.change_requests > 0 ? SHOWN : muted("afterSeries");
    case "calendar":
      return most(S?.rooms, T?.sessions, X?.sessions) > 0 ? SHOWN : muted("noSessions");
    case "rooms":
      return most(S?.rooms, T?.rooms, X?.rooms) > 0 ? SHOWN : muted("noSeries");
    case "recitations":
      return most(S?.recitations, T?.recitations, X?.recitations) > 0 ? SHOWN : muted("noRecitations");
    case "myCertificates":
      if (user.role === "student") return (S?.certificates ?? 0) > 0 ? SHOWN : muted("noCertificates");
      // For a مشرفة or an أميرة who issues, the page is where she issues.
      return most(T?.students, X?.students) > 0 ? SHOWN : muted("afterStudents");
    case "help":
      return facts.help_videos > 0 ? SHOWN : { kind: "hidden" };
    case "supervision":
      if (!P) return SHOWN;
      return P.teachers + P.supervisors > 0 ? SHOWN : muted("afterTeam");
    case "certificatesAdmin":
      if (!P) return SHOWN;
      return P.certificate_templates > 0 ? SHOWN : muted("noTemplates");
    case "analytics":
    case "funnel":
      return most(X?.sessions, P?.students) > 0 ? SHOWN : muted("noData");
    // «الأماكن» covers her own institution too (`handlers/places.rs:81-89`): always shown.
    case "places":
    case "home":
    case "users":
    case "courses":
    case "invites":
    case "settings":
    case "helpAdmin":
    case "roles":
    case "audit":
      return SHOWN;
  }
}
