// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

/**
 * Central query-key factory for TanStack Query.
 * Reference guide: `frontend/docs/data-fetching.md`.
 *
 * Rules:
 * - Every `useQuery` / `useApiMutation` call site MUST import a key from here.
 * - Never inline a key as `["rooms", ...]` in a page or component.
 * - Each factory returns a tuple `as const`, so the type system tracks
 *   exactly which slot is which parameter.
 * - Keys are namespaced by domain (rooms, sessions, ...) so partial
 *   invalidation works: `qc.invalidateQueries({ queryKey: roomKeys.all })`
 *   refreshes every rooms-related query.
 *
 * When adding a new key, prefer this hierarchy:
 *   - `domain.all`            — invalidates everything in the domain
 *   - `domain.lists()`        — invalidates every list view in the domain
 *   - `domain.list(filters)`  — one specific filtered list
 *   - `domain.details()`      — invalidates every detail view
 *   - `domain.detail(id)`     — one specific entity
 */

// ─── Rooms ───────────────────────────────────────────────────────────────

export const roomKeys = {
  all: ["rooms"] as const,
  stats: () => ["rooms", "stats"] as const,
  lists: () => ["rooms", "list"] as const,
  list: (filters: {
    search: string;
    active: "all" | "active" | "archived";
    halaqahType?: string;
    riwaya?: string;
    myStatus?: "" | "approved" | "pending";
    role?: string;
  }) => ["rooms", "list", filters] as const,
  archived: () => ["rooms", "archived"] as const,
  /** AF-035: accounts the أميرة tied to the سلسلة's students. */
  meetIdentities: (roomId: string) => ["rooms", "meet-identities", roomId] as const,
  details: () => ["rooms", "detail"] as const,
  detail: (id: string) => ["rooms", "detail", id] as const,
  myEnrollment: (roomId: string) => ["rooms", roomId, "my-enrollment"] as const,
  enrollments: (roomId: string) => ["rooms", roomId, "enrollments"] as const,
  pending: (roomId: string) => ["rooms", roomId, "pending"] as const,
  recitations: (roomId: string) => ["rooms", roomId, "recitations"] as const,
  sessions: (roomId: string) => ["rooms", roomId, "sessions"] as const,
  studentMemory: (roomId: string) => ["rooms", roomId, "student-memory"] as const,
  teachersList: () => ["rooms", "teachers"] as const,
  studentsList: (excludeRoomId?: string) =>
    ["rooms", "students", excludeRoomId ?? null] as const,
  /** AF-030: the series' join link. */
  joinLink: (roomId: string) => ["rooms", roomId, "join-link"] as const,
  /** AF-030: delivery mode and the pasted Meet link (staff). */
  venue: (roomId: string) => ["rooms", roomId, "venue"] as const,
};

// ─── Users ───────────────────────────────────────────────────────────────

export const userKeys = {
  all: ["users"] as const,
  stats: () => ["users", "stats"] as const,
  lists: () => ["users", "list"] as const,
  list: (filters: {
    search: string;
    role?: string;
    limit?: number;
    offset?: number;
    sort?: string;
    order?: string;
  }) => ["users", "list", filters] as const,
  detail: (id: string) => ["users", "detail", id] as const,
  studentRecitations: (id: string) => ["users", id, "recitations"] as const,
  studentProgress: (id: string) => ["users", id, "progress"] as const,
  notifications: (id: string) => ["users", id, "notifications"] as const,
  /** AF-062: what the delete dialog shows (her rooms, the choices). */
  deletePreview: (id: string) => ["users", id, "delete-preview"] as const,
};

// ─── Sessions ────────────────────────────────────────────────────────────

export const sessionKeys = {
  all: ["sessions"] as const,
  upcoming: () => ["sessions", "upcoming"] as const,
  /** AF-065: her own upcoming حلقات (under `upcoming`, so its invalidations reach it). */
  upcomingMine: () => ["sessions", "upcoming", "mine"] as const,
  stats: () => ["sessions", "stats"] as const,
  live: (userId: string | null) => ["sessions", "live", userId] as const,
  calendars: () => ["sessions", "calendar"] as const,
  calendar: (range: { from: string; to: string }) =>
    ["sessions", "calendar", range] as const,
  details: () => ["sessions", "detail"] as const,
  detail: (id: string) => ["sessions", "detail", id] as const,
  attendance: (id: string) => ["sessions", id, "attendance"] as const,
  plans: (sessionId: string) => ["sessions", sessionId, "plans"] as const,
  annotations: (recitationId: string) =>
    ["sessions", "annotations", recitationId] as const,
  /** AF-030: this حلقة's own mode and Meet link (staff). */
  venue: (id: string) => ["sessions", id, "venue"] as const,
  /** AF-030: openings of the join link for this حلقة. */
  joinHits: (id: string) => ["sessions", id, "join-hits"] as const,
};

/** AF-007: session recordings. */
export const recordingKeys = {
  all: ["recordings"] as const,
  current: (sessionId: string) => ["recordings", "current", sessionId] as const,
  list: (sessionId: string) => ["recordings", "list", sessionId] as const,
  usage: () => ["recordings", "usage"] as const,
};

/** Student/teacher open-annotation lists (not scoped to a single recitation). */
export const annotationKeys = {
  all: ["annotations"] as const,
  open: (studentId: string | null) => ["annotations", "open", studentId] as const,
};

// ─── Schedules (recurring) ───────────────────────────────────────────────

export const scheduleKeys = {
  all: ["schedules"] as const,
  list: (roomId: string) => ["schedules", "list", roomId] as const,
};

// ─── Recitations ─────────────────────────────────────────────────────────

export const recitationKeys = {
  all: ["recitations"] as const,
  stats: () => ["recitations", "stats"] as const,
  lists: () => ["recitations", "list"] as const,
  list: (filters: {
    student?: string;
    room?: string;
    session?: string;
    surah?: number;
    grade?: string;
    turnType?: string;
    from?: string;
    to?: string;
  }) => ["recitations", "list", filters] as const,
  detail: (id: string) => ["recitations", "detail", id] as const,
};

// ─── Quran content (audio metadata, etc) ─────────────────────────────────

export const quranKeys = {
  chapterAudio: (chapterId: number, reciterId: number) =>
    ["quran", "chapter-audio", chapterId, reciterId] as const,
};

export const shareKeys = {
  all: ["share-links"] as const,
  lists: () => ["share-links", "list"] as const,
  list: (targetType: string, targetId: string) =>
    ["share-links", "list", targetType, targetId] as const,
};

// ─── Home aggregates ─────────────────────────────────────────────────────

export const homeKeys = {
  whatsNew: (userId: string, prevSeen: string | null) =>
    ["home", "whats-new", userId, prevSeen] as const,
};

// AF-050: the facts behind «ابدئي من هنا» and the menu's greyed entries.
export const guidanceKeys = {
  all: ["guidance"] as const,
  mine: (userId: string) => ["guidance", "mine", userId] as const,
};

// ─── Admin ───────────────────────────────────────────────────────────────

export const adminKeys = {
  all: ["admin"] as const,
  dashboard: (days: number) => ["admin", "dashboard", days] as const,
  funnel: (days: number) => ["admin", "funnel", days] as const,
  settings: () => ["admin", "settings"] as const,
  /** AF-019 phase 2: the role switches. */
  roleSettings: () => ["admin", "role-settings"] as const,
  /** AF-019 phase 2: one page of the audit log. */
  auditLog: (params: { action: string; page: number }) => ["admin", "audit-log", params] as const,
  auditLogAll: () => ["admin", "audit-log"] as const,
};

// ─── Supervision (AF-019 phase 4) ───────────────────────────────────────

export const supervisionKeys = {
  all: ["supervision"] as const,
  /** The admin's board: supervisors with their teachers, and the unassigned. */
  board: () => ["supervision", "board"] as const,
  /** Her teachers (the admin: all, or one supervisor's). */
  teachers: (supervisorId?: string) => ["supervision", "teachers", supervisorId ?? null] as const,
  teacher: (id: string) => ["supervision", "teacher", id] as const,
  teacherStudents: (id: string) => ["supervision", "teacher", id, "students"] as const,
  /** AF-046 (1.7): «حلقات الأميرات», per year (null = the server's default) and مشرفة. */
  seriesOverview: (yearId: string | null, supervisorId: string | null = null) =>
    ["supervision", "series-overview", yearId, supervisorId] as const,
};

// ─── Institutions (AF-023) ──────────────────────────────────────────────

/** AF-024: the signed-in student's university e-mail step. */
export const universityEmailKeys = {
  all: ["university-email"] as const,
  mine: () => ["university-email", "mine"] as const,
};

export const institutionKeys = {
  all: ["institutions"] as const,
  publicLists: () => ["institutions", "public"] as const,
  /** Enabled ones, plus `include` (a user's own stored code) even when disabled. */
  publicList: (include: string | null) => ["institutions", "public", include] as const,
  admin: () => ["institutions", "admin"] as const,
};

// ─── Help videos (AF-042) ───────────────────────────────────────────────

export const helpVideoKeys = {
  all: ["help-videos"] as const,
  /** Hers (signed in), filtered by role on the server. */
  mine: () => ["help-videos", "mine"] as const,
  /** Signed out: the `public` ones only. */
  publicList: () => ["help-videos", "public"] as const,
  admin: () => ["help-videos", "admin"] as const,
  /** AF-066: «من شاهدت ماذا» (the catalogue admin). */
  watchers: () => ["help-videos", "watchers"] as const,
};

// ─── Support contact (AF-026) ───────────────────────────────────────────

export const supportKeys = {
  contact: () => ["support", "contact"] as const,
};

// ─── Google Calendar / Meet (AF-009) ────────────────────────────────────

export const googleKeys = {
  all: ["google"] as const,
  calendarStatus: () => ["google", "calendar-status"] as const,
  /** AF-035: `GET /api/google/status` (Calendar and Meet). */
  status: () => ["google", "status"] as const,
  admin: () => ["google", "admin"] as const,
  publicConfig: () => ["google", "public-config"] as const,
};

// ─── Certificates (AF-018) ──────────────────────────────────────────────

export const certificateKeys = {
  all: ["certificates"] as const,
  templates: () => ["certificates", "templates"] as const,
  templateList: () => ["certificates", "templates", "list"] as const,
  template: (id: string) => ["certificates", "templates", "detail", id] as const,
  fonts: () => ["certificates", "fonts"] as const,
  assets: () => ["certificates", "assets"] as const,
  candidates: (templateId: string, roomId: string | null) =>
    ["certificates", "candidates", templateId, roomId] as const,
  lists: () => ["certificates", "list"] as const,
  list: (filters: {
    page: number;
    status?: string;
    templateId?: string;
    roomId?: string;
    q?: string;
    scope?: string;
    /** AF-047: "true" handed over, "false" held. */
    released?: string;
    courseId?: string;
    perPage?: number;
  }) => ["certificates", "list", filters] as const,
  mine: () => ["certificates", "mine"] as const,
  verify: (serial: string) => ["certificates", "verify", serial] as const,
};

// ─── AF-024: courses (المقررات), series, places ──────────────────────────

export const courseKeys = {
  all: ["courses"] as const,
  current: () => ["courses", "current"] as const,
  adminList: () => ["courses", "admin", "list"] as const,
  adminDetail: (id: string) => ["courses", "admin", "detail", id] as const,
  teachers: (id: string) => ["courses", "admin", "teachers", id] as const,
  series: (courseId: string, teacherId?: string | null) =>
    ["courses", "series", courseId, teacherId ?? null] as const,
  seriesSessions: (roomId: string) => ["courses", "series-sessions", roomId] as const,
  places: (institution?: string | null) => ["courses", "places", institution ?? null] as const,
  /** AF-024 phase C: «اختاري حلقتك» with its filters (the query string).
   * AF-046: per مقرر (`null` = the current one, `courses/current/series-choice`). */
  choice: (params: Record<string, string>, courseId: string | null = null) =>
    ["courses", "choice", courseId ?? "current", new URLSearchParams(params).toString()] as const,
  /** AF-046: `GET /api/courses/open` (every signed-in user). */
  open: () => ["courses", "open"] as const,
  /** AF-046: `GET /api/admin/academic-years`. */
  years: () => ["courses", "admin", "years"] as const,
  /** AF-046: `GET /api/admin/course-settings`. */
  settings: () => ["courses", "admin", "settings"] as const,
};

// ─── AF-024 phase D: attendance, teaching banners, in-app notifications ──

export const attendanceKeys = {
  all: ["attendance"] as const,
  sheet: (sessionId: string) => ["attendance", "sheet", sessionId] as const,
  open: () => ["attendance", "open"] as const,
  overview: (courseId: string | null) => ["attendance", "overview", courseId] as const,
  teachingReminders: () => ["attendance", "teaching-reminders"] as const,
};

export const inboxKeys = {
  all: ["inbox"] as const,
  list: () => ["inbox", "list"] as const,
  unread: () => ["inbox", "unread"] as const,
};

/** AF-024 phase E: change requests (hers, and the ones she decides). */
export const changeRequestKeys = {
  all: ["change-requests"] as const,
  mine: () => ["change-requests", "mine"] as const,
  toDecide: (status: string) => ["change-requests", "decide", status] as const,
  /** AF-024 fix pass 2 (finding 5): what approving one would do now. */
  preview: (id: string) => ["change-requests", "preview", id] as const,
};
