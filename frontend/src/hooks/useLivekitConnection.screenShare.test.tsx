// SPDX-License-Identifier: AGPL-3.0-or-later

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { act, renderHook, waitFor } from "@testing-library/react";

type Handler = (...args: unknown[]) => void;

// Minimal stand-in for livekit-client's Room: an event emitter plus the
// local-participant calls the hook makes.
const rooms: FakeRoom[] = [];
let nextSources: number[] = [];

class FakeRoom {
  handlers = new Map<string, Handler[]>();
  state = "connected";
  canPlaybackAudio = true;
  remoteParticipants = new Map();
  screenPub: { track: { stop: () => void } } | undefined;
  localParticipant = {
    identity: "teacher",
    permissions: { canPublish: true, canPublishSources: nextSources },
    isMicrophoneEnabled: false,
    get isScreenShareEnabled() {
      return !!owner().screenPub;
    },
    getTrackPublication: (source: string) =>
      source === "screen_share" ? owner().screenPub : undefined,
    setMicrophoneEnabled: vi.fn(async () => undefined),
    createScreenTracks: vi.fn(async () => [{ source: "screen_share", stop: vi.fn(), isMuted: false }]),
    publishTrack: vi.fn(async (track: { stop: () => void }) => {
      owner().screenPub = { track };
      owner().emit("localTrackPublished", { source: "screen_share" });
    }),
    unpublishTrack: vi.fn(async () => {
      owner().screenPub = undefined;
      owner().emit("localTrackUnpublished", { source: "screen_share" });
    }),
    setScreenShareEnabled: vi.fn(async (enabled: boolean) => {
      if (!enabled && owner().screenPub) {
        owner().screenPub = undefined;
        owner().emit("localTrackUnpublished", { source: "screen_share" });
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

import { RemoteVideoTrack } from "livekit-client";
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
