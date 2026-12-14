// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-009: join window and Meet navigation rules (mirror the backend).

import { describe, expect, it } from "vitest";
import { isMeetSession, meetJoinWindowOpen } from "./google";
import { sessionNavigatePath } from "../lib/sessionNav";
import ar from "../i18n/locales/ar.json";
import en from "../i18n/locales/en.json";
import fr from "../i18n/locales/fr.json";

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

describe("Meet series and the calendar connection (AF-030)", () => {
  it("no longer warn that Meet series go back to the audio room", () => {
    // A Meet series now has a pasted link and keeps its mode when the calendar goes.
    for (const [lang, dict] of Object.entries({ ar, en, fr })) {
      const g = (dict as { googleCalendar: { errorBannerMeet?: string; disconnectDialog: { meet?: string } } })
        .googleCalendar;
      expect(g.errorBannerMeet, `${lang}: errorBannerMeet`).toBeUndefined();
      expect(g.disconnectDialog.meet, `${lang}: disconnectDialog.meet`).toBeUndefined();
    }
  });
});
