// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase C: «اختاري حلقتك» (study D22, D23) and the student's seat.
// `GET /api/courses/current/series-choice` filters on the server and answers
// her own state in the same reply. `POST /api/series/{id}/subscribe|switch|
// leave` take, move or free her one seat (C3, D12, D16).

import axios from "axios";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { courseKeys, roomKeys, sessionKeys } from "../lib/queryKeys";
import { useApiMutation } from "../lib/useApiMutation";
import type { CourseState, DeliveryMode } from "./courses";

export type RegistrationWindow = "not_open" | "open" | "closed";
export type TimeBand = "morning" | "afternoon" | "evening";

export interface ChoiceSeries {
  id: string;
  name: string;
  teacher_id: string;
  /** The أميرة's full display name. */
  teacher_name: string;
  /** 0 = Monday … 6 = Sunday. */
  weekday: number;
  /** Minute of the day in the course zone. */
  start_minute: number;
  duration_minutes: number;
  timezone: string;
  delivery_mode: DeliveryMode;
  institution_code: string | null;
  institution_name: string | null;
  place_name: string | null;
  max_students: number;
  enrolled_count: number;
  next_session_at: string | null;
  first_session_at: string | null;
  seats_left: number;
  full: boolean;
  /**
   * AF-030: the join link code (`k7m2-p9xd`). Only on her own series (`mine`)
   * once her seat is approved; never on the list she chooses from.
   */
  join_code?: string | null;
}

export interface ChoiceCourse {
  id: string;
  name_ar: string;
  name_en: string | null;
  academic_year: string;
  timezone: string;
  registration_opens_at: string;
  registration_closes_at: string;
  teaching_starts_on: string;
  teaching_ends_on: string;
  state: CourseState;
}

export interface SeriesChoice {
  course: ChoiceCourse | null;
  window: RegistrationWindow | null;
  is_student: boolean;
  university_email_required: boolean;
  /** Walk fix: no institution while the university check is on. */
  institution_required?: boolean;
  /** Her series, pinned at the top (filters do not hide it). */
  mine: ChoiceSeries | null;
  my_status: "approved" | "pending" | null;
  can_subscribe: boolean;
  can_switch: boolean;
  can_leave: boolean;
  series: ChoiceSeries[];
  /** Before the filters. */
  total: number;
  institutions: { code: string; name_ar: string; name_en: string | null }[];
  now: string;
}

export interface ChoiceFilters {
  /** API weekdays (0 = Monday). */
  days: number[];
  band: TimeBand | "";
  /** «HH:MM» in the course zone; both empty = no from-to. */
  from: string;
  to: string;
  mode: DeliveryMode | "";
  institution: string;
  q: string;
  hideFull: boolean;
}

export const EMPTY_FILTERS: ChoiceFilters = {
  days: [],
  band: "",
  from: "",
  to: "",
  mode: "",
  institution: "",
  q: "",
  hideFull: false,
};

/** The query string of the filters (only what is set; band and from-to never together). */
export function choiceParams(f: ChoiceFilters): Record<string, string> {
  const p: Record<string, string> = {};
  if (f.days.length > 0) p.days = [...f.days].sort((a, b) => a - b).join(",");
  if (f.band) p.band = f.band;
  else {
    if (f.from) p.from = f.from;
    if (f.to) p.to = f.to;
  }
  if (f.mode) p.mode = f.mode;
  if (f.institution) p.institution = f.institution;
  const q = f.q.trim();
  if (q) p.q = q;
  if (f.hideFull) p.hide_full = "true";
  return p;
}

export function hasFilters(f: ChoiceFilters): boolean {
  return Object.keys(choiceParams(f)).length > 0;
}

export function useSeriesChoice(filters: ChoiceFilters, enabled = true) {
  const params = choiceParams(filters);
  return useQuery({
    queryKey: courseKeys.choice(params),
    queryFn: async ({ signal }) =>
      (await api.get<SeriesChoice>("courses/current/series-choice", { params, signal })).data,
    enabled,
    placeholderData: (prev) => prev,
    staleTime: 15_000,
  });
}

/** The refusal codes the page explains (`courses.choose.errors.<code>`). */
export const SEAT_ERROR_CODES = [
  "already_in_series",
  "already_enrolled",
  "registration_not_open",
  "registration_closed",
  "series_full",
  "not_in_series",
  "university_email_required",
  "institution_required",
  "not_found",
  "students_only",
  // Fix pass 1 (finding 2): six seat changes a Muscat day.
  "too_many_seat_changes",
] as const;

export function seatErrorKey(err: unknown): string | null {
  if (!axios.isAxiosError(err)) return null;
  const data = err.response?.data as { code?: unknown } | undefined;
  const code = typeof data?.code === "string" ? data.code : null;
  if (code && (SEAT_ERROR_CODES as readonly string[]).includes(code)) return `courses.choose.errors.${code}`;
  return null;
}

type OnError = (message: string, err: unknown) => void;

const AFTER_SEAT = [courseKeys.all, roomKeys.all, sessionKeys.all];

export function useSubscribeSeries(onSuccess?: () => void, onError?: OnError) {
  return useApiMutation<unknown, string>({
    mutationFn: async (roomId) => (await api.post(`series/${roomId}/subscribe`, {})).data,
    invalidates: AFTER_SEAT,
    onSuccess: () => onSuccess?.(),
    onError: (m, e) => onError?.(m, e),
  });
}

export function useSwitchSeries(onSuccess?: () => void, onError?: OnError) {
  return useApiMutation<unknown, string>({
    mutationFn: async (roomId) => (await api.post(`series/${roomId}/switch`, {})).data,
    invalidates: AFTER_SEAT,
    onSuccess: () => onSuccess?.(),
    onError: (m, e) => onError?.(m, e),
  });
}

export function useLeaveSeries(onSuccess?: () => void, onError?: OnError) {
  return useApiMutation<unknown, string>({
    mutationFn: async (roomId) => (await api.post(`series/${roomId}/leave`, {})).data,
    invalidates: AFTER_SEAT,
    onSuccess: () => onSuccess?.(),
    onError: (m, e) => onError?.(m, e),
  });
}
