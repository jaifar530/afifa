// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 phase W1 (contract 9.8): the audit log names `course_surah_changed`
// (B1) and shows its details in words: «من سورة مريم إلى سورة الملك», the
// سورة set or removed, and the series renamed with it.

import { describe, expect, it } from "vitest";
import type { TFunction } from "i18next";
import { auditDetails } from "./AuditLogPage";
import { AUDIT_ACTIONS, courseSurahChangedDetails, type AuditEntry } from "../../data/auditLog";
import ar from "../../i18n/locales/ar.json";
import en from "../../i18n/locales/en.json";
import fr from "../../i18n/locales/fr.json";

const t = ((key: string, vars?: Record<string, unknown>) =>
  vars ? `${key}(${Object.entries(vars).map(([k, v]) => `${k}=${String(v)}`).join(",")})` : key) as unknown as TFunction;

const entry = (details: Record<string, unknown>): AuditEntry => ({
  id: 1,
  at: "2026-12-17T08:30:00Z",
  actor_id: "a",
  actor_email: "a@example.com",
  actor_role: "platform_staff",
  actor_name: "Staff",
  action: "course_surah_changed",
  target_type: "course",
  target_id: "c",
  target_label: "سورة الملك",
  details,
  ip: null,
});

describe("course_surah_changed in the audit log (W1)", () => {
  it("is offered by the filter and named in every language", () => {
    expect(AUDIT_ACTIONS as readonly string[]).toContain("course_surah_changed");
    for (const dict of [ar, en, fr]) {
      expect((dict as { auditLog: { actions: Record<string, string> } }).auditLog.actions.course_surah_changed).toBeTruthy();
    }
  });

  it("from one سورة to another, with the series renamed (B1's example)", () => {
    const d = { surah: { from: 19, to: 67 }, name_ar: { from: "سورة مريم", to: "سورة الملك" }, series_renamed: 1 };
    expect(auditDetails(t, entry(d))).toBe(
      "auditLog.details.courseSurahChanged(from=مريم,to=الملك) · auditLog.details.seriesRenamed(n=1)",
    );
    expect(courseSurahChangedDetails(t, d, "en")).toBe(
      "auditLog.details.courseSurahChanged(from=Maryam,to=Al-Mulk) · auditLog.details.seriesRenamed(n=1)",
    );
  });

  it("set from none, cleared, and no series renamed", () => {
    expect(auditDetails(t, entry({ surah: { from: null, to: 18 }, series_renamed: 0 }))).toBe(
      "auditLog.details.courseSurahSet(to=الكهف)",
    );
    expect(auditDetails(t, entry({ surah: { from: 67, to: null }, series_renamed: 0 }))).toBe(
      "auditLog.details.courseSurahCleared(from=الملك)",
    );
    expect(auditDetails(t, entry({ surah: { from: 42, to: 36 } }))).toBe("auditLog.details.courseSurahChanged(from=الشورى,to=يس)");
  });

  it("odd details give an empty line, never a crash", () => {
    expect(auditDetails(t, entry({}))).toBe("");
    expect(auditDetails(t, entry({ surah: "67" }))).toBe("");
    expect(auditDetails(t, entry({ surah: { from: 0, to: 115 } }))).toBe("");
  });
});
