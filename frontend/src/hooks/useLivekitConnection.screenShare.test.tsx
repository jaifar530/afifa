// SPDX-License-Identifier: AGPL-3.0-or-later

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, renderHook, waitFor } from "@testing-library/react";

type Handler = (...args: unknown[]) => void;

// Minimal stand-in for livekit-client's Room: an event emitter plus the
// local-participant calls the hook makes.
const rooms: FakeRoom[] = [];
let nextSources: number[] = [];

type FakeTrack = { source: string; stop: () => void; isMuted: boolean };
type FakePub = { track: FakeTrack; isMuted: boolean; mute: () => Promise<void>; unmute: () => Promise<void> };
let nextScreenTracks: () => FakeTrack[] = () => [{ source: "screen_share", stop: vi.fn(), isMuted: false }];
// AF-007: the room's recording flag when the next room is created.
let nextIsRecording = false;

class FakeRoom {
  handlers = new Map<string, Handler[]>();
  state = "connected";
  canPlaybackAudio = true;
  isRecording = nextIsRecording;
  remoteParticipants = new Map();
  pubs = new Map<string, FakePub>();
  get screenPub() {
    return this.pubs.get("screen_share");
  }
  localParticipant = {
    identity: "teacher",
    permissions: { canPublish: true, canPublishSources: nextSources },
    isMicrophoneEnabled: false,
    get isScreenShareEnabled() {
      return !!owner().pubs.get("screen_share");
    },
    getTrackPublication: (source: string) => owner().pubs.get(source),
    setMicrophoneEnabled: vi.fn(async () => undefined),
    // The parameter types `mock.calls[0][0]` below.
    // eslint-disable-next-line @typescript-eslint/no-unused-vars
    createScreenTracks: vi.fn(async (_opts?: unknown) => nextScreenTracks()),
    publishTrack: vi.fn(async (track: FakeTrack) => {
      const pub: FakePub = {
        track,
        isMuted: false,
        mute: vi.fn(async () => {
          pub.isMuted = true;
        }),
        unmute: vi.fn(async () => {
          pub.isMuted = false;
        }),
      };
      owner().pubs.set(track.source, pub);
      owner().emit("localTrackPublished", { source: track.source });
      return pub;
    }),
    unpublishTrack: vi.fn(async (track: FakeTrack) => {
      owner().pubs.delete(track.source);
      owner().emit("localTrackUnpublished", { source: track.source });
    }),
    setScreenShareEnabled: vi.fn(async (enabled: boolean) => {
      if (enabled) return;
      for (const src of ["screen_share", "screen_share_audio"]) {
        if (owner().pubs.delete(src)) owner().emit("localTrackUnpublished", { source: src });
      }
    }),
  };
  constructor() {
    rooms.push(this);
  }
  on(event: string, fn: Handler) {
    this.handlers.set(event, [...(this.handlers.get(event) ?? []), fn]);
    return this;
  }
  emit(event: string, ...args: unknown[]) {
    for (const fn of this.handlers.get(event) ?? []) fn(...args);
  }
  connect = vi.fn(async () => undefined);
  disconnect = vi.fn(async () => undefined);
}

let current: FakeRoom;
function owner() {
  return current;
}

vi.mock("livekit-client", async (importOriginal) => {
  const actual = await importOriginal<typeof import("livekit-client")>();
  return {
    ...actual,
    Room: vi.fn(function (this: unknown) {
      current = new FakeRoom();
      return current;
    }),
  };
});

vi.mock("@/lib/api", () => ({
  api: { post: vi.fn(async () => ({ data: { token: "t", ws_url: "ws://x", room: "r", identity: "i" } })) },
}));

import { RemoteAudioTrack, RemoteVideoTrack } from "livekit-client";
import { classifyScreenShareError, useLivekitConnection } from "./useLivekitConnection";

function remoteScreenTrack(sid: string) {
  const track = Object.create(RemoteVideoTrack.prototype) as RemoteVideoTrack;
  Object.defineProperty(track, "kind", { value: "video" });
  Object.defineProperty(track, "sid", { value: sid });
  return track;
}

function remotePub(sid: string) {
  return { source: "screen_share", kind: "video", trackSid: sid };
}

const student = { identity: "teacher-1", name: "Teacher" };

async function connected() {
  const hook = renderHook(() => useLivekitConnection({ sessionId: "s1", canPublish: false }));
  await waitFor(() => expect(hook.result.current.status).toBe("connected"));
  return hook;
}

describe("useLivekitConnection screen sharing", () => {
  beforeEach(() => {
    rooms.length = 0;
    nextSources = [];
    nextScreenTracks = () => [{ source: "screen_share", stop: vi.fn(), isMuted: false }];
    sessionStorage.clear();
    Object.defineProperty(navigator, "mediaDevices", {
      value: { getDisplayMedia: vi.fn() },
      configurable: true,
    });
  });
  afterEach(() => {
    vi.clearAllMocks();
  });

  it("shows the newest remote share and falls back when it ends", async () => {
    const { result } = await connected();
    act(() => {
      current.emit("trackSubscribed", remoteScreenTrack("A"), remotePub("A"), student);
    });
    expect(result.current.remoteScreenShare.trackSid).toBe("A");
    act(() => {
      current.emit("trackSubscribed", remoteScreenTrack("B"), remotePub("B"), student);
    });
    expect(result.current.remoteScreenShare.trackSid).toBe("B");
    act(() => {
      current.emit("trackUnsubscribed", remoteScreenTrack("B"), remotePub("B"));
    });
    expect(result.current.remoteScreenShare.trackSid).toBe("A");
    act(() => {
      current.emit("trackUnpublished", remotePub("A"));
    });
    expect(result.current.remoteScreenShare.track).toBeNull();
  });

  it("clears the share when the sharer leaves", async () => {
    const { result } = await connected();
    act(() => {
      current.emit("trackSubscribed", remoteScreenTrack("A"), remotePub("A"), student);
    });
    act(() => {
      current.emit("participantDisconnected", student);
    });
    expect(result.current.remoteScreenShare.track).toBeNull();
  });

  it("starts, replaces and stops the local share", async () => {
    const { result } = await connected();
    expect(result.current.canShareScreen).toBe(true);
    await act(() => result.current.startScreenShare());
    expect(result.current.isScreenSharing).toBe(true);
    await act(() => result.current.startScreenShare());
    expect(current.localParticipant.unpublishTrack).toHaveBeenCalledTimes(1);
    expect(current.localParticipant.publishTrack).toHaveBeenCalledTimes(2);
    expect(result.current.isScreenSharing).toBe(true);
    await act(() => result.current.stopScreenShare());
    expect(result.current.isScreenSharing).toBe(false);
    expect(result.current.screenShareInterrupted).toBe(false);
  });

  it("stays silent when the teacher cancels the picker", async () => {
    const { result } = await connected();
    const cancel = Object.assign(new Error("Permission denied"), { name: "NotAllowedError" });
    current.localParticipant.createScreenTracks.mockRejectedValueOnce(cancel);
    await act(() => result.current.startScreenShare());
    expect(result.current.screenShareError).toBeNull();
    expect(result.current.isScreenSharing).toBe(false);
  });

  it("marks the share interrupted when the room drops while sharing", async () => {
    const { result } = await connected();
    await act(() => result.current.startScreenShare());
    act(() => {
      current.state = "disconnected";
      current.emit("disconnected");
    });
    expect(result.current.isScreenSharing).toBe(false);
    expect(result.current.screenShareInterrupted).toBe(true);
    expect(result.current.remoteScreenShare.track).toBeNull();
  });

  it("hides sharing when the token excludes screen share", async () => {
    nextSources = [2]; // microphone only
    const hook = renderHook(() => useLivekitConnection({ sessionId: "s2" }));
    await waitFor(() => expect(hook.result.current.status).toBe("connected"));
    expect(hook.result.current.canShareScreen).toBe(false);
  });
});

function withAudio() {
  nextScreenTracks = () => [
    { source: "screen_share", stop: vi.fn(), isMuted: false },
    { source: "screen_share_audio", stop: vi.fn(), isMuted: false },
  ];
}

function remoteAudioTrack(sid: string) {
  const track = Object.create(RemoteAudioTrack.prototype) as RemoteAudioTrack;
  Object.defineProperty(track, "kind", { value: "audio" });
  Object.defineProperty(track, "sid", { value: sid });
  Object.defineProperty(track, "attach", { value: () => document.createElement("audio") });
  Object.defineProperty(track, "detach", { value: () => [] });
  return track;
}

describe("useLivekitConnection screen sound", () => {
  beforeEach(() => {
    rooms.length = 0;
    nextSources = [];
    nextScreenTracks = () => [{ source: "screen_share", stop: vi.fn(), isMuted: false }];
    sessionStorage.clear();
    Object.defineProperty(navigator, "mediaDevices", {
      value: { getDisplayMedia: vi.fn() },
      configurable: true,
    });
  });
  afterEach(() => {
    vi.clearAllMocks();
    document.querySelectorAll("audio").forEach((el) => el.remove());
  });

  it("asks the browser for sound and publishes it unmuted by default", async () => {
    withAudio();
    const { result } = await connected();
    expect(result.current.screenShareAudioEnabled).toBe(true);
    await act(() => result.current.startScreenShare());
    const opts = current.localParticipant.createScreenTracks.mock.calls[0][0] as Record<string, unknown>;
    expect(opts.audio).toBeTruthy();
    expect(opts.systemAudio).toBe("include");
    expect(result.current.screenShareHasAudio).toBe(true);
    expect(current.pubs.get("screen_share_audio")?.isMuted).toBe(false);
  });

  it("mutes and unmutes the screen sound without restarting the share", async () => {
    withAudio();
    const { result } = await connected();
    await act(() => result.current.startScreenShare());
    await act(() => result.current.setScreenShareAudioEnabled(false));
    expect(current.pubs.get("screen_share_audio")?.isMuted).toBe(true);
    expect(result.current.isScreenSharing).toBe(true);
    expect(current.localParticipant.createScreenTracks).toHaveBeenCalledTimes(1);
    expect(sessionStorage.getItem("afifa.screenShareAudio")).toBe("off");
    await act(() => result.current.setScreenShareAudioEnabled(true));
    expect(current.pubs.get("screen_share_audio")?.isMuted).toBe(false);
  });

  it("remembers an off choice for the next share in this session", async () => {
    withAudio();
    sessionStorage.setItem("afifa.screenShareAudio", "off");
    const { result } = await connected();
    expect(result.current.screenShareAudioEnabled).toBe(false);
    await act(() => result.current.startScreenShare());
    expect(current.pubs.get("screen_share_audio")?.isMuted).toBe(true);
  });

  it("reports a share without sound", async () => {
    const { result } = await connected();
    await act(() => result.current.startScreenShare());
    expect(result.current.isScreenSharing).toBe(true);
    expect(result.current.screenShareHasAudio).toBe(false);
  });

  it("plays the teacher's screen sound for viewers, who can mute it apart from the mic", async () => {
    const { result } = await connected();
    act(() => {
      current.emit("trackSubscribed", remoteAudioTrack("MIC"), { source: "microphone", kind: "audio", trackSid: "MIC" }, student);
      current.emit("trackSubscribed", remoteAudioTrack("SA"), { source: "screen_share_audio", kind: "audio", trackSid: "SA" }, student);
    });
    expect(result.current.remoteScreenShareHasAudio).toBe(true);
    const els = Array.from(document.querySelectorAll("audio"));
    expect(els).toHaveLength(2);
    const screenEl = els.find((el) => el.dataset.screenShareAudio === "true")!;
    const micEl = els.find((el) => el !== screenEl)!;
    act(() => result.current.setRemoteScreenShareAudioMuted(true));
    expect(screenEl.muted).toBe(true);
    expect(micEl.muted).toBe(false);
    act(() => {
      current.emit("trackUnsubscribed", remoteAudioTrack("SA"), { source: "screen_share_audio", kind: "audio", trackSid: "SA" });
    });
    expect(result.current.remoteScreenShareHasAudio).toBe(false);
  });
});

describe("classifyScreenShareError", () => {
  it("treats a closed picker as no error", () => {
    expect(classifyScreenShareError(Object.assign(new Error("Permission denied"), { name: "NotAllowedError" }))).toBeNull();
    expect(classifyScreenShareError(Object.assign(new Error("x"), { name: "AbortError" }))).toBeNull();
  });
  it("classifies real failures", () => {
    expect(
      classifyScreenShareError(Object.assign(new Error("Permission denied by system"), { name: "NotAllowedError" })),
    ).toBe("browser_denied");
    expect(classifyScreenShareError(new Error("insufficient permissions"))).toBe("publish_denied");
    expect(classifyScreenShareError(Object.assign(new Error("x"), { name: "NotSupportedError" }))).toBe("not_supported");
    expect(classifyScreenShareError(new Error("boom"))).toBe("failed");
  });
});

describe("useLivekitConnection recording flag (AF-007)", () => {
  beforeEach(() => {
    rooms.length = 0;
    nextIsRecording = false;
  });
  afterEach(() => {
    vi.clearAllMocks();
    nextIsRecording = false;
  });

  it("follows RecordingStatusChanged", async () => {
    const { result } = await connected();
    expect(result.current.isRecording).toBe(false);
    act(() => current.emit("recordingStatusChanged", true));
    expect(result.current.isRecording).toBe(true);
    act(() => current.emit("recordingStatusChanged", false));
    expect(result.current.isRecording).toBe(false);
  });

  it("reads the flag on connect, for people who join late", async () => {
    nextIsRecording = true;
    const { result } = await connected();
    expect(result.current.isRecording).toBe(true);
  });

  it("clears the flag when the room is lost", async () => {
    nextIsRecording = true;
    const { result } = await connected();
    expect(result.current.isRecording).toBe(true);
    act(() => current.emit("disconnected"));
    expect(result.current.isRecording).toBe(false);
  });
});
