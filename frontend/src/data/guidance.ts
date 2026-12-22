// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-050: the facts behind «ابدئي من هنا» and the menu (`GET /api/me/guidance`,
// plan section 4.2). Counts and dates only, scoped to the signed-in user by the
// server. The website turns them into steps (`lib/firstSteps.ts`) and menu
// states (`lib/menuGuidance.ts`). No facts (first load, an error) means today's
// menu and home pages: the callers fail open.

import { useMemo } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { guidanceKeys } from "../lib/queryKeys";
import { useAuthStore } from "../stores/authStore";

export type GuidanceCourseState = "draft" | "preparing" | "registration" | "running" | "finished";

export interface GuidanceCourse {
  id: string;
  name_ar: string;
  name_en: string | null;
  academic_year_id: string | null;
  academic_year: string | null;
  state: GuidanceCourseState;
  registration_opens_at: string;
  registration_closes_at: string;
  /** The first teaching day, `YYYY-MM-DD`. */
  teaching_starts_on: string | null;
  /** The أميرة's last day to add a series, `YYYY-MM-DD`. */
  last_day_to_add: string | null;
}

export interface GuidanceSeat {
  status: "pending" | "approved";
  room_id: string;
  room_name: string;
  course_id: string;
}

export interface GuidanceStudent {
  seat: GuidanceSeat | null;
  ever_seated: boolean;
  attended: number;
  rooms: number;
  recitations: number;
  certificates: number;
}

export interface GuidanceTeaching {
  series_confirmed: number;
  series_draft: number;
  series_pending: number;
  series_returned: number;
  series_offered: number;
  course_students: number;
  /** حلقات of the open مقررات whose time is over and that were not cancelled (as the attendance page counts them). */
  course_sessions_held: number;
  ever_series: boolean;
  rooms: number;
  students: number;
  sessions: number;
  sessions_upcoming: number;
  recitations: number;
  change_requests: number;
}

export interface GuidanceScope {
  teachers_with_series: number;
  series_offered: number;
  series_pending: number;
  course_sessions_held: number;
  ever_series: boolean;
  teachers: number;
  /** AF-065 phase 2: the أميرات assigned to her, whatever her role; absent on older servers. */
  assigned_teachers?: number;
  rooms: number;
  students: number;
  sessions: number;
  sessions_held: number;
  recitations: number;
  change_requests: number;
}

export interface GuidancePlatform {
  courses_draft: number;
  draft_course_id: string | null;
  teachers: number;
  supervisors: number;
  students: number;
  teachers_unassigned: number;
  certificate_templates: number;
}

export interface GuidanceFacts {
  now: string;
  open_courses: number;
  series_approval: boolean;
  help_videos: number;
  course: GuidanceCourse | null;
  student: GuidanceStudent | null;
  teaching: GuidanceTeaching | null;
  /**
   * AF-065 phase 2: the open مقرر of the groups a مشرفة المنصة teaches herself
   * (`course` keeps her staff focus); null otherwise, absent on older servers.
   */
  teaching_course?: GuidanceCourse | null;
  scope: GuidanceScope | null;
  platform: GuidancePlatform | null;
}

const STORE_PREFIX = "afifa.guidance.v1.";

/** The last facts seen on this device for this user (plan D20), or undefined. */
export function readStoredGuidance(userId: string): GuidanceFacts | undefined {
  try {
    const raw = localStorage.getItem(STORE_PREFIX + userId);
    if (!raw) return undefined;
    const parsed = JSON.parse(raw) as GuidanceFacts;
    return parsed && typeof parsed === "object" && typeof parsed.open_courses === "number" ? parsed : undefined;
  } catch {
    return undefined;
  }
}

export function storeGuidance(userId: string, facts: GuidanceFacts): void {
  try {
    localStorage.setItem(STORE_PREFIX + userId, JSON.stringify(facts));
  } catch {
    // Private mode or a full store: the copy is only a placeholder.
  }
}

export async function fetchGuidance(userId: string, signal?: AbortSignal): Promise<GuidanceFacts> {
  const { data } = await api.get<GuidanceFacts>("me/guidance", { signal });
  storeGuidance(userId, data);
  return data;
}

/**
 * The signed-in user's facts. The layout and the home pages share one cache
 * entry. Refreshed after every successful change (`lib/queryClient.ts`), on
 * window focus, and every five minutes (registration opens by the clock).
 */
export function useGuidance() {
  const userId = useAuthStore((s) => s.user?.id ?? null);
  const stored = useMemo(() => (userId ? readStoredGuidance(userId) : undefined), [userId]);
  return useQuery<GuidanceFacts>({
    queryKey: guidanceKeys.mine(userId ?? "anon"),
    queryFn: ({ signal }) => fetchGuidance(userId!, signal),
    enabled: !!userId,
    staleTime: 60_000,
    refetchInterval: 5 * 60_000,
    placeholderData: stored,
  });
}
