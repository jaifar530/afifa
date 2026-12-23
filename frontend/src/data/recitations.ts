// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useCallback, useMemo, useRef } from "react";
import {
  keepPreviousData,
  useQueries,
  useQuery,
  useQueryClient,
  type QueryClient,
  type QueryKey,
} from "@tanstack/react-query";
import { api } from "../lib/api";
import { recitationKeys, sessionKeys, userKeys, roomKeys } from "../lib/queryKeys";
import { openRecitationOf } from "../lib/openRecitation";
import { useApiMutation } from "../lib/useApiMutation";
import type { Paginated, RecitationPublic, RecitationStats } from "../types";

interface RecitationsListParams {
  surah?: number;
  grade?: string;
  from?: string;
  to?: string;
  student?: string;
  session?: string;
  room?: string;
  riwaya?: string;
  /** Max rows (the server accepts 1–100), newest first. AF-057: a real
   * `limit`; `from` is a date and "limit:N" there was a 400. */
  limit?: number;
}

export function useRecitationsFeed(
  keyRole: string,
  options?: { limit?: number; sessionId?: string; enabled?: boolean; staleTime?: number },
) {
  const limit = options?.limit;
  const sessionId = options?.sessionId;
  return useQuery({
    queryKey: recitationKeys.list({
      ...(sessionId ? { session: sessionId } : {}),
      ...(limit ? { from: `limit:${limit}` } : {}),
      turnType: keyRole,
    }),
    queryFn: async ({ signal }) => {
      const params: Record<string, string | number> = {};
      if (limit != null) params.limit = limit;
      if (sessionId) params.session_id = sessionId;
      const { data } = await api.get<Paginated<RecitationPublic>>("recitations", { signal, params });
      return data.items;
    },
    enabled: options?.enabled ?? true,
    staleTime: options?.staleTime,
  });
}

export function useSessionRecitations(sessionId: string | undefined, limit?: number, enabled = true) {
  return useRecitationsFeed(
    "session-recitations",
    { sessionId: sessionId ?? undefined, limit, enabled: enabled && !!sessionId, staleTime: 0 },
  );
}

export function useStudentsLastGrades(
  studentIds: string[],
  roomId: string | undefined,
  enabled = true,
) {
  const gradeQueries = useQueries({
    queries: studentIds.map((studentId) => ({
      queryKey: [...recitationKeys.lists(), { studentLastGrade: { studentId, roomId } }] as const,
      queryFn: async ({ signal }: { signal: AbortSignal }) => {
        const { data } = await api.get<Paginated<RecitationPublic>>("recitations", {
          signal,
          params: { student_id: studentId, room_id: roomId, limit: 1 },
        });
        const first = data.items[0];
        return first?.grade ?? "none";
      },
      enabled: enabled && !!roomId,
      staleTime: 60_000,
    })),
  });

  return useMemo(() => {
    const result: Record<string, RecitationPublic["grade"] | "none"> = {};
    studentIds.forEach((studentId, index) => {
      result[studentId] = gradeQueries[index]?.data ?? "none";
    });
    return result;
  }, [gradeQueries, studentIds]);
}

export function useRecitationsList(
  params: RecitationsListParams,
  extraKey?: Record<string, unknown>,
  enabled = true,
) {
  return useQuery({
    queryKey: [...recitationKeys.list(params), ...(extraKey ? [extraKey] : [])] as const,
    queryFn: async ({ signal }) => {
      const query: Record<string, string> = {};
      if (params.surah != null) query.surah = String(params.surah);
      if (params.grade) query.grade = params.grade;
      if (params.from) query.from = params.from;
      if (params.to) query.to = params.to;
      if (params.student) query.student_id = params.student;
      if (params.session) query.session_id = params.session;
      if (params.room) query.room_id = params.room;
      if (params.riwaya) query.riwaya = params.riwaya;
      if (params.limit != null) query.limit = String(params.limit);
      const { data } = await api.get<Paginated<RecitationPublic>>("recitations", { signal, params: query });
      return data.items;
    },
    placeholderData: keepPreviousData,
    enabled,
  });
}

export function useRecitationsStats() {
  return useQuery({
    queryKey: recitationKeys.stats(),
    queryFn: async ({ signal }) => {
      const { data } = await api.get<RecitationStats>("recitations/stats", { signal });
      return data;
    },
    staleTime: 60_000,
  });
}

export function useDeleteRecitation(onSuccess?: () => void) {
  const qc = useQueryClient();
  return useApiMutation<void, RecitationPublic>({
    mutationFn: (rec) => api.request({ method: "delete", url: `recitations/${rec.id}` }).then(() => undefined),
    invalidates: [recitationKeys.lists(), recitationKeys.stats()],
    onSuccess: async (_data, rec) => {
      if (rec.student_id) {
        await Promise.all([
          qc.invalidateQueries({ queryKey: userKeys.studentRecitations(rec.student_id) }),
          qc.invalidateQueries({ queryKey: userKeys.studentProgress(rec.student_id) }),
        ]);
      }
      onSuccess?.();
    },
  });
}

/**
 * AF-069: changes a حلقة's recitations in every list already loaded. Each
 * reader has its own key (its limit and purpose are part of it), all of them
 * under `list({ session })`; written to that key alone, a change reached no
 * screen. A list still loading is left to its own answer.
 */
function patchSessionLists(
  qc: QueryClient,
  sessionId: string | undefined,
  patch: (prev: RecitationPublic[]) => RecitationPublic[] | undefined,
) {
  if (!sessionId) return;
  qc.setQueriesData<RecitationPublic[]>({ queryKey: recitationKeys.list({ session: sessionId }) }, (prev) =>
    prev ? patch(prev) : undefined,
  );
}

const withRow = (row: RecitationPublic) => (prev: RecitationPublic[]) =>
  prev.some((p) => p.id === row.id) ? prev.map((p) => (p.id === row.id ? row : p)) : [row, ...prev];

type PlanAction = "start" | "pause" | "skip" | "reopen";
interface TransitionInput {
  planId: string;
  action: PlanAction;
  body?: object;
}
interface TransitionContext {
  previous: [QueryKey, RecitationPublic[] | undefined][];
}

export function usePlanTransitions(sessionId: string) {
  const qc = useQueryClient();
  const key = recitationKeys.list({ session: sessionId });
  const transitionMutation = useApiMutation<RecitationPublic, TransitionInput, TransitionContext>({
    mutationFn: async ({ planId, action, body }) => {
      const { data } = await api.request<RecitationPublic>({
        method: "post",
        url: `recitations/${planId}/${action}`,
        data: body ?? {},
      });
      return data;
    },
    onMutate: async ({ planId, action }) => {
      await qc.cancelQueries({ queryKey: key });
      const previous = qc.getQueriesData<RecitationPublic[]>({ queryKey: key });
      const optimisticStatus: RecitationPublic["plan_status"] | null =
        action === "start" ? "in_progress" : action === "pause" ? "paused" : action === "skip" ? "skipped" : "planned";
      patchSessionLists(qc, sessionId, (prev) =>
        prev.map((p) => (p.id === planId ? { ...p, plan_status: optimisticStatus } : p)),
      );
      return { previous };
    },
    onSuccess: (data) => {
      patchSessionLists(qc, sessionId, (prev) => prev.map((p) => (p.id === data.id ? data : p)));
      // The server's own list has the last word (a start also pauses another turn).
      void qc.invalidateQueries({ queryKey: key });
    },
    onError: (_message, _err, _vars, context) => {
      for (const [k, rows] of context?.previous ?? []) qc.setQueryData(k, rows);
      void qc.invalidateQueries({ queryKey: key });
    },
  });

  const transition = useCallback(
    async (planId: string, action: PlanAction, body?: object) => {
      await transitionMutation.mutateAsync({ planId, action, body });
    },
    [transitionMutation],
  );
  const start = useCallback((planId: string) => transition(planId, "start"), [transition]);
  const pause = useCallback((planId: string) => transition(planId, "pause"), [transition]);
  const skip = useCallback((planId: string) => transition(planId, "skip"), [transition]);
  const reopen = useCallback((planId: string, clearGrade = true) => transition(planId, "reopen", { clear_grade: clearGrade }), [transition]);
  return { start, pause, skip, reopen, transition };
}

export function useSaveRecitationTurn(sessionId: string, studentId: string, onSuccess?: () => void, onError?: (m: string) => void) {
  const qc = useQueryClient();
  type SaveTurnInput =
    | { kind: "create"; body: Record<string, unknown> }
    | { kind: "update"; id: string; body: Record<string, unknown> };
  return useApiMutation({
    mutationFn: async (input: SaveTurnInput) => {
      if (input.kind === "create") {
        return api.request({ method: "post", url: "/recitations", data: input.body });
      }
      return api.request({ method: "put", url: `/recitations/${input.id}`, data: input.body });
    },
    invalidates: [
      recitationKeys.lists(),
      recitationKeys.stats(),
      recitationKeys.list({ session: sessionId }),
      sessionKeys.detail(sessionId),
    ],
    onSuccess: async () => {
      await Promise.all([
        qc.invalidateQueries({ queryKey: userKeys.studentRecitations(studentId) }),
        qc.invalidateQueries({ queryKey: userKeys.studentProgress(studentId) }),
      ]);
      onSuccess?.();
    },
    onError: (m) => onError?.(m),
  });
}

type RecitedRange = { surah: number; ayah_start: number; ayah_end: number };
type CompletePlanInput = {
  planId: string;
  grade: string;
  notes: string;
  /** AF-069: the آيات as she corrected them in the panel, when they differ from the recitation's. */
  range?: RecitedRange;
};
export function useCompletePlanRecitation(
  sessionId: string,
  onSuccess?: (data: RecitationPublic) => void,
  onError?: (m: string) => void,
) {
  const qc = useQueryClient();
  return useApiMutation<RecitationPublic, CompletePlanInput>({
    mutationFn: async ({ planId, grade, notes, range }) => {
      if (range) await api.request({ method: "put", url: `recitations/${planId}`, data: range });
      const { data } = await api.request<RecitationPublic>({
        method: "post",
        url: `recitations/${planId}/complete`,
        data: { grade, teacher_notes: notes.trim() || undefined },
      });
      return data;
    },
    invalidates: [recitationKeys.stats()],
    onSuccess: async (data) => {
      patchSessionLists(qc, sessionId, withRow(data));
      void qc.invalidateQueries({ queryKey: recitationKeys.list({ session: sessionId }) });
      if (data.student_id) {
        await Promise.all([
          qc.invalidateQueries({ queryKey: userKeys.studentRecitations(data.student_id) }),
          qc.invalidateQueries({ queryKey: userKeys.studentProgress(data.student_id) }),
        ]);
      }
      onSuccess?.(data);
    },
    onError: (m) => onError?.(m),
  });
}

type CreateAndGradeInput = NewRecitation & { grade: string; teacher_notes?: string };

type NewRecitation = RecitedRange & { student_id: string; room_id: string; session_id: string; riwaya: string };
/**
 * AF-069: (حلقة:طالبة) pairs whose recitation was sent while the network or the
 * server broke off: it may be recorded although no answer said so. Outside the
 * panel, which she may close and open again before she presses once more.
 */
const unanswered = new Set<string>();
const pairOf = (input: NewRecitation) => `${input.session_id}:${input.student_id}`;
function noteBrokenOff(input: NewRecitation, error: unknown) {
  const status = (error as { response?: { status?: number } } | null)?.response?.status;
  if (!status || status >= 500) unanswered.add(pairOf(input));
}
/** Records what a طالبة recites in a حلقة; after a lost answer, finds what was recorded instead. */
async function recordRecitation(input: NewRecitation): Promise<RecitationPublic> {
  try {
    if (unanswered.has(pairOf(input))) {
      const { data } = await api.get<Paginated<RecitationPublic>>("recitations", {
        params: { session_id: input.session_id, limit: 100 },
      });
      unanswered.delete(pairOf(input));
      const found = openRecitationOf(data.items, input.student_id);
      if (found) return found;
    }
    const { data } = await api.request<RecitationPublic>({ method: "post", url: "recitations", data: input });
    return data;
  } catch (error) {
    noteBrokenOff(input, error);
    throw error;
  }
}

/**
 * Records and grades what a طالبة has just recited in a حلقة where she had no
 * recitation yet. AF-069: the server files a new recitation of a حلقة as
 * planned, even with a grade on it, so it is graded as any other is: by
 * completing it, which also ends her turn. However often a press breaks off
 * halfway, there is one recitation in the end.
 */
export function useCreateAndGradeRecitation(
  sessionId: string,
  onSuccess?: (data: RecitationPublic) => void,
  onError?: (m: string) => void,
  /** It is recorded; its grade is on the way. */
  onRecorded?: (row: RecitationPublic) => void,
) {
  const qc = useQueryClient();
  /** Recorded, but the grade did not go through: the next press grades this one. */
  const recorded = useRef<RecitationPublic | null>(null);
  return useApiMutation<RecitationPublic, CreateAndGradeInput>({
    mutationFn: async ({ grade, teacher_notes, ...input }) => {
      const { surah, ayah_start, ayah_end } = input;
      try {
        const row = (recorded.current ??= await recordRecitation(input));
        // On the page at once: closed and opened again, the panel finds it.
        patchSessionLists(qc, sessionId, withRow(row));
        onRecorded?.(row);
        if (row.surah !== surah || row.ayah_start !== ayah_start || row.ayah_end !== ayah_end) {
          await api.request({ method: "put", url: `recitations/${row.id}`, data: { surah, ayah_start, ayah_end } });
        }
        const { data } = await api.request<RecitationPublic>({
          method: "post",
          url: `recitations/${row.id}/complete`,
          data: { grade, teacher_notes },
        });
        recorded.current = null;
        unanswered.delete(pairOf(input));
        return data;
      } catch (error) {
        noteBrokenOff(input, error);
        throw error;
      }
    },
    invalidates: [recitationKeys.stats()],
    onSuccess: async (data) => {
      patchSessionLists(qc, sessionId, withRow(data));
      void qc.invalidateQueries({ queryKey: recitationKeys.lists() });
      if (data.student_id) {
        await Promise.all([
          qc.invalidateQueries({ queryKey: userKeys.studentRecitations(data.student_id) }),
          qc.invalidateQueries({ queryKey: userKeys.studentProgress(data.student_id) }),
        ]);
      }
      onSuccess?.(data);
    },
    onError: (m) => onError?.(m),
  });
}

export function useCreateRecitation(
  sessionId: string,
  onSuccess?: (data: RecitationPublic) => void,
  onError?: (m: string) => void,
) {
  const qc = useQueryClient();
  return useApiMutation<RecitationPublic, NewRecitation>({
    mutationFn: recordRecitation,
    invalidates: [recitationKeys.lists(), recitationKeys.stats()],
    onSuccess: (data) => {
      patchSessionLists(qc, sessionId, withRow(data));
      onSuccess?.(data);
    },
    onError: (m) => onError?.(m),
  });
}

export function usePatchSessionRecitationsCache(sessionId: string | undefined) {
  const qc = useQueryClient();
  return (patch: (prev: RecitationPublic[]) => RecitationPublic[] | undefined) =>
    patchSessionLists(qc, sessionId, patch);
}

type CreateAndStartInput = {
  studentId: string;
  roomId: string;
  sessionId: string;
  surahNum: number;
  ayahStart: number;
  ayahEnd: number;
  turnType: string;
  riwaya: string;
  maxAyah: number;
};
export function useCreateAndStartRecitation(
  onSuccess?: (data: RecitationPublic, studentId: string) => void,
  onError?: (m: string) => void,
) {
  const qc = useQueryClient();
  return useApiMutation<RecitationPublic, CreateAndStartInput>({
    mutationFn: async (input) => {
      const { data: created } = await api.request<RecitationPublic>({
        method: "post",
        url: "recitations",
        data: {
          student_id: input.studentId,
          room_id: input.roomId,
          session_id: input.sessionId,
          surah: input.surahNum,
          ayah_start: Math.min(Math.max(1, input.ayahStart), input.maxAyah),
          ayah_end: Math.min(Math.max(1, input.ayahEnd, input.ayahStart), input.maxAyah),
          turn_type: input.turnType,
          riwaya: input.riwaya,
        },
      });
      const { data: started } = await api.request<RecitationPublic>({
        method: "post",
        url: `recitations/${created.id}/start`,
        data: {},
      });
      return started;
    },
    invalidates: [recitationKeys.lists(), sessionKeys.details()],
    onSuccess: async (started, vars) => {
      await Promise.all([
        qc.invalidateQueries({ queryKey: userKeys.studentRecitations(vars.studentId) }),
        qc.invalidateQueries({ queryKey: userKeys.studentProgress(vars.studentId) }),
      ]);
      onSuccess?.(started, vars.studentId);
    },
    onError: (m) => onError?.(m),
  });
}

type CreateRecitationFormInput = {
  student_id: string;
  room_id: string | null;
  session_id: string | null;
  surah: number;
  ayah_start: number;
  ayah_end: number;
  grade: null;
  teacher_notes: null;
  riwaya: string;
};

/** Create a planned next-target row (`plan_status=planned`, no grade). */
export function useCreatePlannedTarget(
  sessionId: string | undefined,
  onSuccess?: (data: RecitationPublic) => void,
  onError?: (m: string) => void,
) {
  const qc = useQueryClient();
  return useApiMutation<
    RecitationPublic,
    {
      student_id: string;
      room_id: string;
      session_id?: string;
      surah: number;
      ayah_start: number;
      ayah_end: number;
      riwaya: string;
    }
  >({
    mutationFn: async (input) => {
      const { data } = await api.request<RecitationPublic>({
        method: "post",
        url: "recitations",
        data: { ...input, plan_status: "planned" },
      });
      return data;
    },
    invalidates: [recitationKeys.lists(), recitationKeys.stats()],
    onSuccess: async (data) => {
      if (sessionId) {
        patchSessionLists(qc, sessionId, withRow(data));
        await qc.invalidateQueries({ queryKey: sessionKeys.plans(sessionId) });
      }
      if (data.room_id) {
        await qc.invalidateQueries({ queryKey: roomKeys.studentMemory(data.room_id) });
      }
      if (data.student_id) {
        await qc.invalidateQueries({ queryKey: userKeys.studentRecitations(data.student_id) });
      }
      onSuccess?.(data);
    },
    onError: (m) => onError?.(m),
  });
}

/** Earliest planned recitation for the current student (next target). */
export function useMyNextTarget(enabled = true) {
  return useQuery({
    queryKey: [...recitationKeys.lists(), { minePlanned: true }] as const,
    queryFn: async ({ signal }) => {
      const { data } = await api.get<Paginated<RecitationPublic>>("recitations", {
        signal,
        params: { plan_status: "planned", limit: 20 },
      });
      const planned = [...data.items].sort((a, b) => a.order_index - b.order_index);
      return planned[0] ?? null;
    },
    enabled,
    staleTime: 60_000,
  });
}

export function useCreateRecitationFromForm(onSuccess?: () => void, onError?: (m: string) => void) {
  const qc = useQueryClient();
  return useApiMutation<RecitationPublic, CreateRecitationFormInput>({
    mutationFn: async (input) => {
      const { data } = await api.request<RecitationPublic>({ method: "post", url: "recitations", data: input });
      return data;
    },
    invalidates: [recitationKeys.lists(), recitationKeys.stats()],
    onSuccess: async (_rec, vars) => {
      await Promise.all([
        qc.invalidateQueries({ queryKey: userKeys.studentRecitations(vars.student_id) }),
        qc.invalidateQueries({ queryKey: userKeys.studentProgress(vars.student_id) }),
      ]);
      onSuccess?.();
    },
    onError: (m) => onError?.(m),
  });
}

type UpdateRecitationFormInput = {
  id: string;
  surah: number;
  ayah_start: number;
  ayah_end: number;
  grade: string | null;
  teacher_notes: string | null;
  studentId: string | null;
};
export function useUpdateRecitationFromForm(onSuccess?: () => void, onError?: (m: string) => void) {
  const qc = useQueryClient();
  return useApiMutation<unknown, UpdateRecitationFormInput>({
    mutationFn: ({ id, studentId, ...rest }) => {
      void studentId;
      return api.put(`recitations/${id}`, rest);
    },
    invalidates: [recitationKeys.lists(), recitationKeys.stats()],
    onSuccess: async (_data, vars) => {
      if (vars.studentId) {
        await Promise.all([
          qc.invalidateQueries({ queryKey: userKeys.studentRecitations(vars.studentId) }),
          qc.invalidateQueries({ queryKey: userKeys.studentProgress(vars.studentId) }),
          qc.invalidateQueries({ queryKey: recitationKeys.detail(vars.id) }),
        ]);
      }
      onSuccess?.();
    },
    onError: (m) => onError?.(m),
  });
}
