import { describe, expect, it } from "vitest";
import { shouldOpenSetupWizard } from "./setupRedirect";

const room = (over: Partial<{ teacher_id: string; setup_completed_at: string | null }> = {}) => ({
  teacher_id: "t-1",
  setup_completed_at: null as string | null,
  ...over,
});

describe("shouldOpenSetupWizard (AF-019 phase 5)", () => {
  it("sends the halaqah's own teacher to an unfinished setup", () => {
    expect(shouldOpenSetupWizard({ id: "t-1" }, room(), true)).toBe(true);
  });

  it("does not force a supervisor or the admin who only opens her teacher's halaqah", () => {
    expect(shouldOpenSetupWizard({ id: "sup-1" }, room(), true)).toBe(false);
  });

  it("never once the setup is finished, or for someone who cannot manage", () => {
    expect(shouldOpenSetupWizard({ id: "t-1" }, room({ setup_completed_at: "2026-12-13T00:00:00Z" }), true)).toBe(false);
    expect(shouldOpenSetupWizard({ id: "t-1" }, room(), false)).toBe(false);
    expect(shouldOpenSetupWizard(null, room(), true)).toBe(false);
  });
});
