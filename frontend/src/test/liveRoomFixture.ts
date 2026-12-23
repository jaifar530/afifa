// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-069: a small live room for the tests of the live page: the server's
// answers (`api`), the room's own state (the WebSocket's part) and the audio
// connection's part, each changed by the test. The page, its lists and the
// query cache are the real ones.

import { useSyncExternalStore } from "react";
import type { RecitationPublic, SessionDetail } from "../types";
import type { UseSessionStateOptions } from "../hooks/useSessionState";
import type { UseLivekitConnectionOptions } from "../hooks/useLivekitConnection";

export const TEACHER = "t1";
const nothing = () => {};
const nothingAsync = async () => {};

function store<T extends object>(initial: () => T) {
  let value = initial();
  const heard = new Set<() => void>();
  const tell = () => heard.forEach((f) => f());
  return {
    get: () => value,
    set(patch: Partial<T>) {
      value = { ...value, ...patch };
      tell();
    },
    reset() {
      value = initial();
      tell();
    },
    use: () =>
      useSyncExternalStore(
        (f) => {
          heard.add(f);
          return () => heard.delete(f);
        },
        () => value,
      ),
  };
}

export const person = (userId: string, name: string, role: "teacher" | "student" | "observer" = "student") => ({
  userId,
  name,
  role,
  isMuted: true,
  joinedAt: "2026-12-23T14:00:00Z",
});

/** The room as the WebSocket tells it. */
export const roomState = store(() => ({
  me: TEACHER,
  participants: [person(TEACHER, "حنان", "teacher"), person("u1", "أمل"), person("u2", "هاجر")],
  activeReciterId: null as string | null,
  currentPage: null as number | null,
  currentAyah: null as { surah: number; ayah: number } | null,
}));
/** The audio connection. */
export const audio = store(() => ({ accessBlock: null as null | "not_live" | "forbidden", status: "connected" }));

export const calls = { reciter: [] as string[], cleared: 0, disconnected: 0, posts: [] as string[], /** The recitation each mark went to. */ marks: [] as string[] };
export const last: { ws: UseSessionStateOptions | null; audio: UseLivekitConnectionOptions | null } = { ws: null, audio: null };

const sent = {
  setReciter: (id: string) => {
    calls.reciter.push(id);
    roomState.set({ activeReciterId: id });
  },
  clearReciter: () => {
    calls.cleared += 1;
    roomState.set({ activeReciterId: null });
  },
  disconnect: () => {
    calls.disconnected += 1;
  },
  // The server sends both back to everyone in the room, her too.
  setCurrentAyah: (surah: number, ayah: number) => roomState.set({ currentAyah: { surah, ayah } }),
  setCurrentPage: (page: number) => roomState.set({ currentPage: page }),
  sendCreateAnnotation: (a: { recitation_id: string }) => {
    calls.marks.push(a.recitation_id);
  },
};

export function useSessionStateFake(options: UseSessionStateOptions) {
  last.ws = options;
  const s = roomState.use();
  const role = s.participants.find((p) => p.userId === s.me)?.role ?? "student";
  return {
    state: {
      participants: s.participants,
      activeReciterId: s.activeReciterId,
      currentAyah: s.currentAyah,
      currentPage: s.currentPage,
      contentMode: "mushaf" as const,
      sessionId: "s1",
      roomId: "r1",
    },
    wsStatus: "connected" as const,
    hasRoomState: true,
    myRole: role,
    isTeacher: role === "teacher",
    isObserver: role === "observer",
    isActiveReciter: s.activeReciterId === s.me,
    isMuted: true,
    strokes: NO_STROKES,
    raisedHands: NO_HANDS,
    toggleMute: nothing,
    clearCurrentAyah: nothing,
    setContentMode: nothing,
    replaceSurfaceStrokes: nothing,
    addLocalStroke: nothing,
    sendStrokeAdd: nothing,
    sendStrokeUndo: nothing,
    sendStrokesClear: nothing,
    raiseHand: nothing,
    lowerHand: nothing,
    sendGradeNotification: nothing,
    sendRemoveAnnotation: nothing,
    ...sent,
  };
}
const NO_STROKES: never[] = [];
const NO_HANDS: string[] = [];

export function useLivekitConnectionFake(options: UseLivekitConnectionOptions) {
  last.audio = options;
  const a = audio.use();
  return { ...AUDIO_REST, status: a.status, accessBlock: a.accessBlock };
}
const AUDIO_REST = {
  error: null,
  room: null,
  hasRemoteAudio: false,
  audioPlaybackBlocked: false,
  startAudio: nothingAsync,
  isMicEnabled: true,
  micError: null,
  clearMicError: nothing,
  setMicEnabled: nothingAsync,
  reconnect: nothingAsync,
  isScreenSharing: false,
  screenShareError: null,
  clearScreenShareError: nothing,
  screenShareInterrupted: false,
  clearScreenShareInterrupted: nothing,
  startScreenShare: nothingAsync,
  stopScreenShare: nothingAsync,
  remoteScreenShare: { track: null, trackSid: null, sharerIdentity: null, sharerName: null },
  canShareScreen: false,
  screenShareHasAudio: false,
  screenShareAudioEnabled: true,
  setScreenShareAudioEnabled: nothingAsync,
  remoteScreenShareHasAudio: false,
  remoteScreenShareAudioMuted: false,
  setRemoteScreenShareAudioMuted: nothing,
  isRecording: false,
};

/** The server: one حلقة and its recitations. */
export const server = {
  session: {} as SessionDetail & Record<string, unknown>,
  recitations: [] as RecitationPublic[],
  /** What the room is told when a recitation changes (the server's broadcast). */
  broadcast: true,
  /** The next request to an address ending in this fails, once. */
  failOnce: null as string | null,
  /** The next request to an address ending in this is done, but its answer never arrives. */
  loseOnce: null as string | null,
  /** A slow server: what is sent meanwhile is answered when this is over. */
  hold: null as Promise<void> | null,
};

export function recitation(over: Partial<RecitationPublic> & { id: string }): RecitationPublic {
  return {
    student_id: "u1",
    student_name: "أمل",
    session_id: "s1",
    room_id: "r1",
    surah: 67,
    ayah_start: 3,
    ayah_end: 5,
    grade: null,
    teacher_notes: null,
    teacher_id: TEACHER,
    riwaya: "hafs",
    turn_type: "dars",
    order_index: 0,
    plan_status: "planned",
    created_at: "2026-12-23T14:05:00Z",
    ...over,
  } as RecitationPublic;
}

export function resetLiveRoom() {
  roomState.reset();
  audio.reset();
  Object.assign(calls, { reciter: [], cleared: 0, disconnected: 0, posts: [], marks: [] });
  Object.assign(last, { ws: null, audio: null });
  server.recitations = [];
  server.broadcast = true;
  server.failOnce = null;
  server.loseOnce = null;
  server.hold = null;
  server.session = {
    id: "s1",
    room_id: "r1",
    room_name: "سورة الملك · الأحد 16:00",
    teacher_id: TEACHER,
    title: "حلقة تدريب",
    scheduled_at: "2026-12-23T13:40:00Z",
    started_at: "2026-12-23T14:00:00Z",
    duration_minutes: 60,
    status: "in_progress",
    room_timezone: "Asia/Muscat",
    venue: "livekit",
    delivery_mode: "online",
    attendance: [],
    capabilities: ["session_run", "sessions_manage", "records_write"],
  } as unknown as typeof server.session;
}

const changed = (r: RecitationPublic, active: string | null) => {
  if (server.broadcast)
    last.ws?.onPlanStatusChanged?.({
      type: "plan-status-changed",
      recitation_id: r.id,
      plan_status: r.plan_status!,
      active_reciter_id: active,
    });
};

/** `api` as `lib/api` exports it. */
export async function answer(method: string, raw: string, body?: Record<string, unknown>): Promise<{ data: unknown }> {
  const url = raw.replace(/^\//, "");
  const lost = method !== "get" && server.loseOnce != null && url.endsWith(server.loseOnce);
  if (lost) server.loseOnce = null;
  const done = await handle(method, url, body);
  if (lost) throw { isAxiosError: true, message: "Network Error" };
  return done;
}

async function handle(method: string, url: string, body?: Record<string, unknown>): Promise<{ data: unknown }> {
  if (method !== "get") {
    calls.posts.push(`${method} ${url}`);
    if (server.hold) await server.hold;
  }
  // The reference audio is not set up, as on afifa.om.
  if (url.startsWith("quran/")) throw { isAxiosError: true, response: { status: 502, data: {} } };
  if (server.failOnce && url.endsWith(server.failOnce)) {
    server.failOnce = null;
    throw { isAxiosError: true, response: { status: 500, data: {} } };
  }
  if (method === "get") {
    if (url === "sessions/s1") return { data: { ...server.session } };
    if (url === "rooms/r1")
      return { data: { id: "r1", name: server.session.room_name, teacher_id: TEACHER, riwaya: "hafs", is_active: true, halaqah_type: "hifz" } };
    if (url === "recitations") return { data: { items: server.recitations.map((r) => ({ ...r })), total: server.recitations.length } };
    return { data: [] };
  }
  if (method === "put" && url === "sessions/s1") {
    Object.assign(server.session, body);
    return { data: { ...server.session } };
  }
  if (method === "post" && url === "recitations") {
    const order_index = Math.max(-1, ...server.recitations.map((r) => r.order_index)) + 1;
    const r = recitation({ ...(body as Partial<RecitationPublic>), id: `new${server.recitations.length + 1}`, order_index, plan_status: "planned", created_at: "2026-12-23T14:20:00Z" });
    server.recitations = [...server.recitations, r];
    return { data: { ...r } };
  }
  const edited = method === "put" && /^recitations\/([^/]+)$/.exec(url);
  if (edited) {
    const r = server.recitations.find((x) => x.id === edited[1])!;
    Object.assign(r, body);
    return { data: { ...r } };
  }
  const step = /^recitations\/([^/]+)\/(start|complete|pause|skip)$/.exec(url);
  if (method === "post" && step) {
    const to = { start: "in_progress", complete: "completed", pause: "paused", skip: "skipped" }[step[2]!] as RecitationPublic["plan_status"];
    const r = server.recitations.find((x) => x.id === step[1])!;
    if (to === "in_progress") {
      for (const other of server.recitations)
        if (other !== r && other.plan_status === "in_progress") {
          other.plan_status = "paused";
          changed(other, null);
        }
      roomState.set({ activeReciterId: r.student_id });
    } else if (roomState.get().activeReciterId === r.student_id) roomState.set({ activeReciterId: null });
    Object.assign(r, { plan_status: to }, to === "completed" ? { grade: body?.grade ?? null } : {});
    changed(r, to === "in_progress" ? r.student_id : null);
    return { data: { ...r } };
  }
  return { data: {} };
}
