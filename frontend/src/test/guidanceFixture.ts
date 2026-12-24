// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-050: facts of `GET /api/me/guidance` and role users for the website tests.

import type {
  GuidanceCourse,
  GuidanceFacts,
  GuidancePlatform,
  GuidanceScope,
  GuidanceStudent,
  GuidanceTeaching,
} from "../data/guidance";
import type { Role, User } from "../types";
import { PLATFORM_STAFF_PERMISSIONS, SUPER_ADMIN_PERMISSIONS, testUser } from "./af031Users";

export const STUDENT_PERMISSIONS = ["room_join"];
export const TEACHER_PERMISSIONS = [
  "room_create",
  "room_edit",
  "sessions_manage",
  "session_instant",
  "session_run",
  "records_write",
  "series_manage",
  "change_request_create",
  "invite",
];
export const SUPERVISOR_PERMISSIONS = [
  ...TEACHER_PERMISSIONS,
  "supervision_view",
  "places_manage",
  "change_request_decide",
  "certificates_issue",
  "certificates_release",
  "attendance_supervise",
];

export function roleUser(role: Role): User {
  switch (role) {
    case "student":
      return testUser("student", STUDENT_PERMISSIONS);
    case "teacher":
      return testUser("teacher", TEACHER_PERMISSIONS);
    case "supervisor":
      return testUser("supervisor", SUPERVISOR_PERMISSIONS);
    case "platform_staff":
      return testUser("platform_staff", PLATFORM_STAFF_PERMISSIONS);
    default:
      return testUser("admin", SUPER_ADMIN_PERMISSIONS);
  }
}

export function course(over: Partial<GuidanceCourse> = {}): GuidanceCourse {
  return {
    id: "c1",
    name_ar: "مقرر سورة الملك",
    name_en: null,
    academic_year_id: "y1",
    academic_year: "1448",
    state: "preparing",
    registration_opens_at: "2027-01-10T04:00:00Z",
    registration_closes_at: "2027-01-20T04:00:00Z",
    teaching_starts_on: "2027-01-24",
    last_day_to_add: "2027-01-09",
    ...over,
  };
}

export const zeroStudent = (): GuidanceStudent => ({
  seat: null,
  ever_seated: false,
  attended: 0,
  rooms: 0,
  recitations: 0,
  certificates: 0,
});

export const zeroTeaching = (): GuidanceTeaching => ({
  series_confirmed: 0,
  series_draft: 0,
  series_pending: 0,
  series_returned: 0,
  series_offered: 0,
  course_students: 0,
  course_sessions_held: 0,
  ever_series: false,
  rooms: 0,
  students: 0,
  sessions: 0,
  sessions_upcoming: 0,
  recitations: 0,
  change_requests: 0,
});

export const zeroScope = (): GuidanceScope => ({
  teachers_with_series: 0,
  series_offered: 0,
  series_pending: 0,
  course_sessions_held: 0,
  ever_series: false,
  teachers: 0,
  assigned_teachers: 0,
  rooms: 0,
  students: 0,
  sessions: 0,
  sessions_held: 0,
  recitations: 0,
  change_requests: 0,
});

export const zeroPlatform = (): GuidancePlatform => ({
  courses_draft: 0,
  draft_course_id: null,
  teachers: 0,
  supervisors: 0,
  students: 0,
  teachers_unassigned: 0,
  certificate_templates: 0,
});

/** An empty platform as this role sees it (no مقرر, nothing in reach). */
export function emptyFacts(role: Role, over: Partial<GuidanceFacts> = {}): GuidanceFacts {
  const staff = role === "admin" || role === "platform_staff";
  return {
    now: "2026-12-16T10:00:00Z",
    open_courses: 0,
    series_approval: false,
    help_videos: 0,
    course: null,
    student: role === "student" ? zeroStudent() : null,
    teaching: role === "teacher" || role === "supervisor" ? zeroTeaching() : null,
    teaching_course: null,
    scope: role === "supervisor" || staff ? zeroScope() : null,
    platform: staff ? zeroPlatform() : null,
    ...over,
  };
}
