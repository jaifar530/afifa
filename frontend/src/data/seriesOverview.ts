// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 (build notes 1.7, W2): «حلقات الأميرات». A مشرفة sees her أميرات; the
// admin and مشرفة المنصة see every أميرة (optional `supervisor_id`). The year
// defaults on the server to the year of the first open مقرر.
// `GET /api/supervision/series-overview?academic_year_id=&supervisor_id=`.

import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { supervisionKeys } from "../lib/queryKeys";
import type { CourseState, Series } from "./courses";

export interface OverviewCourse {
  id: string;
  name_ar: string;
  state: CourseState;
}

/** A series view with the fields the overview needs (1.7). */
export type OverviewSeries = Pick<
  Series,
  | "id"
  | "name"
  | "course_id"
  | "course_name"
  | "weekday"
  | "start_minute"
  | "duration_minutes"
  | "approval"
  | "approval_note"
  | "enrolled_count"
  | "max_students"
> &
  Partial<Pick<Series, "can_approve" | "series_state" | "submitted_at" | "timezone" | "teacher_id">>;

export interface OverviewTeacher {
  id: string;
  name: string;
  supervisor_name: string | null;
  courses_count: number;
  series: OverviewSeries[];
}

export interface SeriesOverview {
  year: { id: string; name: string } | null;
  courses: OverviewCourse[];
  teachers: OverviewTeacher[];
  gaps: { no_series: string[]; pending: number; returned: number };
}

/** The answer read defensively (missing arrays and counts become empty). */
export function readOverview(data: unknown): SeriesOverview {
  const d = (data && typeof data === "object" ? data : {}) as Partial<SeriesOverview>;
  const gaps = (d.gaps && typeof d.gaps === "object" ? d.gaps : {}) as Partial<SeriesOverview["gaps"]>;
  return {
    year: d.year && typeof d.year === "object" ? d.year : null,
    courses: Array.isArray(d.courses) ? d.courses : [],
    teachers: Array.isArray(d.teachers)
      ? d.teachers.map((t) => ({ ...t, series: Array.isArray(t.series) ? t.series : [] }))
      : [],
    gaps: {
      no_series: Array.isArray(gaps.no_series) ? gaps.no_series : [],
      pending: typeof gaps.pending === "number" ? gaps.pending : 0,
      returned: typeof gaps.returned === "number" ? gaps.returned : 0,
    },
  };
}

export function useSeriesOverview(yearId: string | null, supervisorId: string | null = null, enabled = true) {
  return useQuery({
    queryKey: supervisionKeys.seriesOverview(yearId, supervisorId),
    queryFn: async ({ signal }) => {
      const params: Record<string, string> = {};
      if (yearId) params.academic_year_id = yearId;
      if (supervisorId) params.supervisor_id = supervisorId;
      const { data } = await api.get<SeriesOverview>("supervision/series-overview", {
        signal,
        ...(Object.keys(params).length > 0 ? { params } : {}),
      });
      return readOverview(data);
    },
    enabled,
  });
}

/** A pending series of a مقرر whose teaching has begun is marked red (1.6). */
export function overdueApproval(s: Pick<OverviewSeries, "approval">, course: OverviewCourse | undefined): boolean {
  return s.approval === "pending" && course?.state === "running";
}
