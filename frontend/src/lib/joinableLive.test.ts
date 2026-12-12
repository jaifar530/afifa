import { describe, expect, it } from "vitest";
import { liveEntry, liveEntryLabelKey, observerBadgeKey, primaryLiveSession } from "./joinableLive";

const s = (id: string, teacher_id: string, scheduled_at = "2026-12-13T10:00:00Z") => ({ id, teacher_id, scheduled_at });

const supervisor = { id: "sup-1", permissions: ["supervision_view", "live_observe", "session_run"] };
const admin = { id: "adm-1", permissions: ["scope_all", "live_observe", "session_run"] };
const teacher = { id: "t-1", permissions: ["session_run"] };
const student = { id: "st-1", permissions: ["room_join"] };

// Phase 4 kept only a supervisor's own sessions (`joinableLiveSessions`);
// phase 5 lists her teachers' sessions too, with «استماع».
describe("liveEntry (AF-019 phase 5)", () => {
  const list = [s("own", "sup-1"), s("her-teacher", "t-1")];

  it("a supervisor joins her own halaqah and listens to her teacher's", () => {
    expect(list.map((x) => liveEntry(x, supervisor))).toEqual(["join", "listen"]);
    expect(liveEntryLabelKey(list[0]!, supervisor)).toBe("liveSession.banner.join");
    expect(liveEntryLabelKey(list[1]!, supervisor)).toBe("liveSession.listen");
  });

  it("the admin listens, except in her own halaqah", () => {
    expect(liveEntry(s("x", "t-1"), admin)).toBe("listen");
    expect(liveEntry(s("y", "adm-1"), admin)).toBe("join");
  });

  it("teachers and students join, as before", () => {
    expect(liveEntry(s("x", "t-1"), teacher)).toBe("join");
    expect(liveEntry(s("x", "t-1"), student)).toBe("join");
    expect(liveEntry(s("x", "t-1"), null)).toBe("join");
  });
});

describe("primaryLiveSession", () => {
  it("prefers a session she joins over an earlier one she listens to", () => {
    const list = [s("teacher-early", "t-1", "2026-12-13T09:00:00Z"), s("own-late", "sup-1", "2026-12-13T10:00:00Z")];
    expect(primaryLiveSession(list, supervisor)?.id).toBe("own-late");
  });

  it("falls back to the earliest one she listens to", () => {
    const list = [s("b", "t-2", "2026-12-13T10:00:00Z"), s("a", "t-1", "2026-12-13T09:00:00Z")];
    expect(primaryLiveSession(list, supervisor)?.id).toBe("a");
    expect(primaryLiveSession([], supervisor)).toBeNull();
  });
});

describe("observerBadgeKey", () => {
  it("«مشرفة» for a supervisor, «الإدارة · استماع» for the admin, none for the class", () => {
    expect(observerBadgeKey({ role: "observer", accountRole: "supervisor" })).toBe("liveSession.supervisorBadge");
    expect(observerBadgeKey({ role: "observer", accountRole: "admin" })).toBe("liveSession.observerBadge");
    expect(observerBadgeKey({ role: "observer" })).toBe("liveSession.observerBadge");
    expect(observerBadgeKey({ role: "teacher", accountRole: "supervisor" })).toBeNull();
    expect(observerBadgeKey({ role: "student", accountRole: "student" })).toBeNull();
  });
});
