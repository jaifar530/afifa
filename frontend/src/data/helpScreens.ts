// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042 (plan 2.4.3): the screens a help video can explain. A screen is a
// page (`users`) or a named part of one (`users#invite`: a tab, a dialog or a
// card). The catalogue's mappings store these keys; the server checks only
// their shape, so a key removed here stays visible as an orphan on the
// admin's coverage tab. `helpScreens.test.ts` checks this list against the
// routes in `App.tsx`.

import type { Role } from "../types";

/** A help video's audience on the role ladder. */
export type HelpAudience = "public" | "student" | "teacher" | "supervisor" | "staff";

/** The roles that reach screens, by audience (staff = مشرفة المنصة and مدير النظام). */
export type ReachAudience = Exclude<HelpAudience, "public">;

export interface HelpScreen {
  key: string;
  /** The route in `App.tsx` (for a part: its page's route). */
  route: string;
  ar: string;
  en: string;
  /** Who reaches it. */
  roles: readonly ReachAudience[];
}

const ALL: readonly ReachAudience[] = ["student", "teacher", "supervisor", "staff"];
const TEACHING: readonly ReachAudience[] = ["teacher", "supervisor", "staff"];
const SUPERVISING: readonly ReachAudience[] = ["supervisor", "staff"];
const STAFF: readonly ReachAudience[] = ["staff"];

export const HELP_SCREENS: readonly HelpScreen[] = [
  // Before the app layout.
  { key: "login", route: "/login", ar: "تسجيل الدخول", en: "Sign in", roles: ALL },
  { key: "staff-login", route: "/staff-login", ar: "دخول الإدارة", en: "Staff sign-in", roles: STAFF },
  { key: "register", route: "/register", ar: "إنشاء حساب", en: "Create an account", roles: ["student"] },
  { key: "forgot-password", route: "/forgot-password", ar: "نسيت كلمة المرور", en: "Forgot password", roles: STAFF },
  { key: "reset-password", route: "/reset-password", ar: "تعيين كلمة المرور", en: "Reset password", roles: STAFF },
  { key: "verify-email", route: "/verify-email", ar: "تأكيد البريد", en: "Confirm e-mail", roles: ALL },
  { key: "certificate-verify", route: "/c/:serial", ar: "التحقق من شهادة", en: "Certificate check", roles: ALL },
  { key: "setup-name", route: "/profile/name", ar: "الاسم الرباعي", en: "Four-part name", roles: ALL },
  { key: "setup-profile", route: "/profile/complete", ar: "إكمال الملف", en: "Complete the profile", roles: ALL },
  { key: "setup-university-email", route: "/profile/university-email", ar: "البريد الجامعي", en: "University e-mail", roles: ["student"] },
  { key: "notification-settings", route: "/settings/notifications", ar: "إعدادات البريد", en: "E-mail settings", roles: ALL },
  { key: "share-accept", route: "/share/:token", ar: "رابط الدعوة", en: "Invitation link", roles: ["student", "teacher", "supervisor"] },
  { key: "join", route: "/j/:code", ar: "رابط الانضمام", en: "Join link", roles: ALL },
  // Inside the app layout.
  { key: "home", route: "/", ar: "الصفحة الرئيسية", en: "Home", roles: ALL },
  { key: "users", route: "/users", ar: "المستخدمات", en: "Users", roles: STAFF },
  { key: "users#invite", route: "/users", ar: "المستخدمات · دعوة إلى الفريق", en: "Users · Invite to the team", roles: STAFF },
  { key: "user", route: "/users/:id", ar: "ملف مستخدمة", en: "User profile", roles: STAFF },
  { key: "admin-dashboard", route: "/admin/dashboard", ar: "التحليلات", en: "Analytics", roles: STAFF },
  { key: "admin-funnel", route: "/admin/funnel", ar: "مسار التسجيل", en: "Sign-up funnel", roles: STAFF },
  { key: "admin-settings", route: "/admin/settings", ar: "الإعدادات", en: "Settings", roles: STAFF },
  { key: "admin-settings#institutions", route: "/admin/settings", ar: "الإعدادات · الجهات التعليمية", en: "Settings · Institutions", roles: STAFF },
  { key: "admin-settings#support", route: "/admin/settings", ar: "الإعدادات · الدعم", en: "Settings · Support", roles: STAFF },
  { key: "admin-roles", route: "/admin/roles", ar: "صلاحيات الأدوار", en: "Role permissions", roles: STAFF },
  { key: "admin-audit", route: "/admin/audit", ar: "سجل التدقيق", en: "Audit log", roles: STAFF },
  { key: "supervision-board", route: "/admin/supervision", ar: "لوحة الإشراف", en: "Supervision board", roles: STAFF },
  { key: "certificates-admin", route: "/admin/certificates", ar: "الشهادات (الإدارة)", en: "Certificates (admin)", roles: STAFF },
  { key: "certificate-template", route: "/admin/certificates/templates/:id", ar: "قالب شهادة", en: "Certificate template", roles: STAFF },
  { key: "supervision-teachers", route: "/supervision/teachers", ar: "أميراتي", en: "My Amirat", roles: SUPERVISING },
  { key: "supervision-teacher", route: "/supervision/teachers/:id", ar: "صفحة الأميرة", en: "An Amira's page", roles: SUPERVISING },
  // AF-046 (1.7).
  { key: "series-overview", route: "/supervision/series", ar: "حلقات الأميرات", en: "Amirat's series", roles: SUPERVISING },
  { key: "courses", route: "/admin/courses", ar: "المقررات", en: "Courses", roles: STAFF },
  { key: "course", route: "/admin/courses/:id", ar: "صفحة المقرر", en: "Course page", roles: STAFF },
  // AF-049 (plan 8): the set-up wizard, filmed in the re-made P06.
  { key: "course-setup", route: "/admin/courses/setup", ar: "إعداد مقرر العام", en: "Set up the year's course", roles: STAFF },
  { key: "choose-series", route: "/choose-series", ar: "اختاري حلقتك", en: "Choose your series", roles: ["student"] },
  { key: "my-series", route: "/my-series", ar: "سلاسل حلقاتي", en: "My series", roles: TEACHING },
  { key: "my-series#form", route: "/my-series", ar: "سلاسل حلقاتي · نموذج السلسلة", en: "My series · Series form", roles: TEACHING },
  { key: "my-series#place", route: "/series/:id/titles", ar: "عناوين الحلقات · تغيير المكان", en: "Session titles · Change the place", roles: TEACHING },
  { key: "series-titles", route: "/series/:id/titles", ar: "عناوين الحلقات", en: "Session titles", roles: TEACHING },
  { key: "places", route: "/supervision/places", ar: "الأماكن", en: "Places", roles: SUPERVISING },
  { key: "attendance-open", route: "/attendance/open", ar: "حضور لم يُعتمد", en: "Open attendance", roles: SUPERVISING },
  { key: "notifications", route: "/notifications", ar: "الإشعارات", en: "Notifications", roles: ALL },
  { key: "change-requests", route: "/change-requests", ar: "طلبات التغيير", en: "Change requests", roles: SUPERVISING },
  { key: "my-change-requests", route: "/my-change-requests", ar: "طلباتي", en: "My requests", roles: ["teacher", "supervisor"] },
  { key: "invites", route: "/admin/invites", ar: "روابط الدعوة", en: "Invitation links", roles: STAFF },
  { key: "rooms", route: "/rooms", ar: "سلاسل الحلقات", en: "Series", roles: ALL },
  { key: "room-new", route: "/rooms/new", ar: "سلسلة جديدة", en: "New series", roles: TEACHING },
  { key: "room-setup", route: "/rooms/:id/setup", ar: "إعداد السلسلة", en: "Series setup", roles: TEACHING },
  { key: "rooms-archived", route: "/rooms/archived", ar: "السلاسل المؤرشفة", en: "Archived series", roles: STAFF },
  { key: "series", route: "/rooms/:id", ar: "صفحة السلسلة", en: "Series page", roles: ALL },
  { key: "series#students", route: "/rooms/:id", ar: "صفحة السلسلة · الطالبات", en: "Series page · Students", roles: TEACHING },
  { key: "calendar", route: "/calendar", ar: "الحلقات", en: "Sessions", roles: ALL },
  { key: "session", route: "/sessions/:id", ar: "صفحة الحلقة", en: "Session page", roles: ALL },
  { key: "session#change-request", route: "/sessions/:id", ar: "صفحة الحلقة · طلب تغيير", en: "Session page · Change request", roles: ["teacher", "supervisor"] },
  { key: "attendance-sheet", route: "/sessions/:id/attendance", ar: "كشف الحضور", en: "Attendance sheet", roles: TEACHING },
  { key: "student-recitation", route: "/sessions/:sessionId/students/:studentId", ar: "تلاوة طالبة", en: "A student's recitation", roles: TEACHING },
  { key: "recitations", route: "/recitations", ar: "التلاوات", en: "Recitations", roles: ALL },
  { key: "certificates", route: "/certificates", ar: "شهاداتي", en: "My certificates", roles: ALL },
  { key: "certificates-issue", route: "/certificates/issue", ar: "إصدار شهادات", en: "Issue certificates", roles: TEACHING },
  { key: "live-sessions", route: "/live", ar: "الحلقات المباشرة", en: "Live sessions", roles: ALL },
  { key: "profile", route: "/profile", ar: "ملفي", en: "My profile", roles: ALL },
  { key: "student-progress", route: "/students/:id/progress", ar: "تقدّم الطالبة", en: "Student progress", roles: ALL },
  { key: "mushaf", route: "/mushaf/:page", ar: "المصحف", en: "Mushaf", roles: ALL },
  { key: "help", route: "/help", ar: "فيديوهات الشرح", en: "Help videos", roles: ALL },
  { key: "admin-help-videos", route: "/admin/help-videos", ar: "فيديوهات الشرح (الإدارة)", en: "Help videos (admin)", roles: STAFF },
];

/**
 * Routes in `App.tsx` that are not screens of their own, with the reason
 * (the router test requires every other route to have a screen).
 */
export const ROUTES_WITHOUT_SCREEN: Readonly<Record<string, string>> = {
  "/reset-password/:token": "same screen as /reset-password",
  "/verify-email/:token": "same screen as /verify-email",
  "/c": "same screen as /c/:serial",
  "/sessions/:id/live": "the live room: no help icon inside it (plan D12)",
  "/demo": "the demo room, not a screen users are taught",
  "/mushaf": "redirects to /mushaf/<page>: the student's مقرر سورة, else page 1 (AF-049 ST5)",
};

const BY_KEY = new Map(HELP_SCREENS.map((s) => [s.key, s]));

export function helpScreen(key: string): HelpScreen | undefined {
  return BY_KEY.get(key);
}

/** The screen's name in the page language. */
export function helpScreenName(key: string, language: string | undefined): string {
  const s = BY_KEY.get(key);
  if (!s) return key;
  return (language ?? "ar").toLowerCase().startsWith("ar") ? s.ar : s.en;
}

/** The audience a role's own videos carry. */
export function audienceOfRole(role: Role): ReachAudience {
  switch (role) {
    case "student":
      return "student";
    case "teacher":
      return "teacher";
    case "supervisor":
      return "supervisor";
    case "platform_staff":
    case "admin":
      return "staff";
  }
}

export const AUDIENCE_RANK: Readonly<Record<HelpAudience, number>> = {
  public: 0,
  student: 1,
  teacher: 2,
  supervisor: 3,
  staff: 4,
};
