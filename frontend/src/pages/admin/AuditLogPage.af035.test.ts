// SPDX-License-Identifier: AGPL-3.0-or-later
// AF-039 / AF-035 / AF-036: audit lines for the automatic end, the rooms made
// by Afifa and the new settings.

import { beforeAll, describe, expect, it } from "vitest";
import i18n from "../../i18n";
import { AUDIT_ACTIONS, type AuditEntry } from "../../data/auditLog";
import { auditActor, auditDetails } from "./AuditLogPage";

function entry(action: string, details: Record<string, unknown>): AuditEntry {
  return {
    id: 1,
    at: "2026-12-14T10:00:00Z",
    actor_id: null,
    actor_email: "a@example.com",
    actor_role: "admin",
    actor_name: null,
    action,
    target_type: null,
    target_id: null,
    target_label: null,
    details,
  } as AuditEntry;
}

beforeAll(async () => {
  await i18n.changeLanguage("ar");
});

describe("audit lines (AF-039, AF-035, AF-036)", () => {
  const t = i18n.t.bind(i18n);

  it("session_auto_completed is a filter choice with its reason and the people still connected", () => {
    expect(AUDIT_ACTIONS as readonly string[]).toContain("session_auto_completed");
    expect(t("auditLog.actions.session_auto_completed")).toBe("إنهاء حلقة تلقائيًا");
    expect(auditDetails(t, entry("session_auto_completed", { reason: "next_started", connected: 2 }))).toBe(
      "انتهى وقتها وبدأت الأميرة حلقة أخرى · متصلات عند الإنهاء: 2",
    );
  });

  it("a room made by Afifa, written as venue_changed with link_source google", () => {
    expect(auditDetails(t, entry("venue_changed", { scope: "room", link_changed: true, link_source: "google", replaced: false }))).toBe(
      "إنشاء غرفة Meet · للحلقات كلها",
    );
    expect(auditDetails(t, entry("venue_changed", { scope: "session", link_changed: true, link_source: "google", replaced: true }))).toBe(
      "استبدال غرفة Meet · لحلقة واحدة",
    );
  });

  it("labels exist for the brief's action names", () => {
    for (const a of ["meet_space_created", "meet_space_replaced", "meet_space_retired", "google_connected", "google_disconnected"]) {
      expect(i18n.exists(`auditLog.actions.${a}`), a).toBe(true);
    }
  });

  it("settings in words: modes, numbers, the testers list", () => {
    expect(auditDetails(t, entry("setting_changed", { key: "meet_auto_mode", from: "off", to: "testers" }))).toContain(
      "إنشاء رابط Meet تلقائيًا",
    );
    expect(auditDetails(t, entry("setting_changed", { key: "meet_auto_mode", from: "off", to: "testers" }))).toContain(
      "حسابات الاختبار",
    );
    const minutes = auditDetails(t, entry("setting_changed", { key: "reminder_a_minutes", from: 180, to: 120 }));
    expect(minutes).toContain("180");
    expect(minutes).toContain("120");
    const hours = auditDetails(t, entry("setting_changed", { key: "meet_attendance_auto_close_hours", from: 48, to: 0 }));
    expect(hours).toContain("0");
    expect(hours).not.toBe(t("auditLog.details.settingOff", { name: t("adminGoogleSettings.autoCloseHours") }));
    expect(auditDetails(t, entry("setting_changed", { key: "google_testers", from: [], to: ["a", "b"] }))).toContain("2");
    expect(auditDetails(t, entry("setting_changed", { key: "google_verified", to: true }))).toBe(
      t("auditLog.details.settingOn", { name: t("adminGoogleSettings.verified") }),
    );
  });

  it("W3: session_auto_started (B2) is a filter choice, with how her account was known, written by the server", () => {
    expect(AUDIT_ACTIONS as readonly string[]).toContain("session_auto_started");
    expect(t("auditLog.actions.session_auto_started")).toBe("بدأت الحلقة تلقائيًا");
    const details = { reason: "teacher_in_meet", teacher_id: "t1" };
    expect(auditDetails(t, entry("session_auto_started", { ...details, matched_by: "owner" }))).toBe(
      "كانت الأميرة في Google Meet بالحساب الذي أنشأ الغرفة",
    );
    expect(auditDetails(t, entry("session_auto_started", { ...details, matched_by: "identity" }))).toBe(
      "كانت الأميرة في Google Meet بحساب أكّدت أنه حسابها («هذه أنا»)",
    );
    expect(auditDetails(t, entry("session_auto_started", details))).toBe("كانت الأميرة في Google Meet");
    const system = { ...entry("session_auto_started", details), actor_email: "system", actor_role: "system", actor_id: null };
    expect(auditActor(t, system)).toBe("عفيفة (تلقائيًا)");
    expect(auditActor(t, { ...system, actor_email: "cli" })).toBe(t("auditLog.cli"));
    expect(auditActor(t, { ...system, actor_id: "u1", actor_email: "a@example.com", actor_name: "Amal" })).toBe("Amal");
  });

  it("W3: a room the server replaced (lost) or made for a new أميرة, from venue_changed's reason", () => {
    const made = { scope: "room", link_changed: true, link_source: "google", replaced: true };
    expect(auditDetails(t, entry("venue_changed", { ...made, reason: "lost" }))).toBe(
      "استُبدلت غرفة Meet لأن Google لم يعد يجدها · للحلقات كلها",
    );
    expect(auditDetails(t, entry("venue_changed", { ...made, scope: "session", reason: "lost" }))).toBe(
      "استُبدلت غرفة Meet لأن Google لم يعد يجدها · لحلقة واحدة",
    );
    expect(auditDetails(t, entry("venue_changed", { ...made, reason: "teacher_changed" }))).toBe(
      "أُنشئت غرفة Meet للأميرة الجديدة · للحلقات كلها",
    );
    // «رابط جديد» by a person has no reason: unchanged.
    expect(auditDetails(t, entry("venue_changed", made))).toBe("استبدال غرفة Meet · للحلقات كلها");
  });
});
