// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-009: join window and Meet navigation rules (mirror the backend).

import { describe, expect, it } from "vitest";
import { isMeetSession, meetJoinWindowOpen } from "./google";
import { sessionNavigatePath } from "../lib/sessionNav";

const START = Date.parse("2026-12-12T15:00:00Z");
const min = (m: number) => START + m * 60_000;

function session(status: "scheduled" | "in_progress" | "completed" | "cancelled") {
  return { status, scheduled_at: new Date(START).toISOString(), duration_minutes: 60 } as const;
}

describe("meetJoinWindowOpen", () => {
  it("opens 15 minutes before the start and closes 30 minutes after the end", () => {
    expect(meetJoinWindowOpen(session("scheduled"), min(-16))).toBe(false);
    expect(meetJoinWindowOpen(session("scheduled"), min(-15))).toBe(true);
    expect(meetJoinWindowOpen(session("scheduled"), min(59))).toBe(true);
    expect(meetJoinWindowOpen(session("scheduled"), min(90))).toBe(true);
    expect(meetJoinWindowOpen(session("scheduled"), min(91))).toBe(false);
  });

  it("follows the session status", () => {
    expect(meetJoinWindowOpen(session("in_progress"), min(-300))).toBe(true);
    expect(meetJoinWindowOpen(session("cancelled"), min(10))).toBe(false);
    expect(meetJoinWindowOpen(session("completed"), min(10))).toBe(false);
  });
});

describe("Meet sessions", () => {
  it("are recognised by venue", () => {
    expect(isMeetSession({ venue: "google_meet" })).toBe(true);
    expect(isMeetSession({ venue: "livekit" })).toBe(false);
    expect(isMeetSession({})).toBe(false);
  });

  it("never navigate into the audio room", () => {
    expect(sessionNavigatePath({ id: "s1", status: "in_progress", venue: "google_meet" })).toBe("/sessions/s1");
    expect(sessionNavigatePath({ id: "s1", status: "in_progress", venue: "livekit" })).toBe("/sessions/s1/live");
    expect(sessionNavigatePath({ id: "s1", status: "in_progress" })).toBe("/sessions/s1/live");
    expect(sessionNavigatePath({ id: "s1", status: "scheduled", venue: "google_meet" })).toBe("/sessions/s1");
  });
});
