import { describe, expect, it } from "vitest";
import { joinableLiveSessions } from "./joinableLive";

const s = (id: string, teacher_id: string) => ({ id, teacher_id });

describe("joinableLiveSessions (AF-019 phase 4)", () => {
  const list = [s("own", "sup-1"), s("her-teacher", "t-1")];

  it("keeps only her own halaqat's sessions for a supervisor (no listening before phase 5)", () => {
    expect(joinableLiveSessions(list, { id: "sup-1", role: "supervisor" }).map((x) => x.id)).toEqual(["own"]);
  });

  it("leaves the list unchanged for the other roles", () => {
    for (const role of ["admin", "teacher", "student"] as const) {
      expect(joinableLiveSessions(list, { id: "x", role })).toHaveLength(2);
    }
  });

  it("handles no user", () => {
    expect(joinableLiveSessions(list, null)).toHaveLength(2);
  });
});
