// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 phase R: the audit page lists and names the five actions of the
// approval and the year tools (server `audit::Action::ALL`), in every
// language, with their details in words, and the three settings of
// «إعدادات المقررات» by name.

import { describe, expect, it } from "vitest";
import type { TFunction } from "i18next";
import { auditDetails } from "./AuditLogPage";
import { AUDIT_ACTIONS, type AuditEntry } from "../../data/auditLog";
import ar from "../../i18n/locales/ar.json";
import en from "../../i18n/locales/en.json";
import fr from "../../i18n/locales/fr.json";

const t = ((key: string, vars?: Record<string, unknown>) =>
  vars ? `${key}(${Object.entries(vars).map(([k, v]) => `${k}=${String(v)}`).join(",")})` : key) as unknown as TFunction;

const entry = (action: string, details: Record<string, unknown>): AuditEntry =>
  ({
    id: 1,
    at: "2026-12-16T08:30:00Z",
    actor_id: "a",
    actor_email: "a@example.com",
    actor_role: "supervisor",
    action,
    target_type: "room",
    target_id: "r",
    target_label: "x",
    details,
    ip: null,
  }) as unknown as AuditEntry;

const ACTIONS = [
  "series_approved",
  "series_returned",
  "series_approved_all",
  "academic_year_copied",
  "academic_year_merged",
];

describe("AF-046 audit actions", () => {
  it("are listed and labelled in Arabic, English and French", () => {
    for (const action of ACTIONS) {
      expect(AUDIT_ACTIONS as readonly string[]).toContain(action);
      for (const [lang, dict] of Object.entries({ ar, en, fr })) {
        const actions = (dict as { auditLog: { actions: Record<string, string> } }).auditLog.actions;
        expect(actions[action], `${lang}: ${action}`).toBeTruthy();
      }
    }
  });

  it("say what was decided, approved, copied or merged", () => {
    expect(auditDetails(t, entry("series_returned", { course_id: "c", teacher_id: "t", note: "غيّري الوقت" }))).toBe(
      "auditLog.details.approvalNote(note=غيّري الوقت)",
    );
    expect(auditDetails(t, entry("series_approved", { course_id: "c", teacher_id: "t", note: null }))).toBe("");
    expect(auditDetails(t, entry("series_approved_all", { count: 4 }))).toBe("auditLog.details.approvedAll(n=4)");
    expect(
      auditDetails(t, entry("academic_year_copied", { source_year_id: "y1", weeks: 52, courses: 3, drafts: 11 })),
    ).toBe("auditLog.details.yearCopied(courses=3,drafts=11,weeks=52)");
    expect(auditDetails(t, entry("academic_year_merged", { from_id: "y0", from_name: "١٤٤٨هـ", courses: 2 }))).toBe(
      "auditLog.details.yearMerged(from=١٤٤٨هـ,courses=2)",
    );
  });

  it("name the course settings in a setting change", () => {
    expect(auditDetails(t, entry("setting_changed", { key: "courses.series_approval", from: false, to: true }))).toBe(
      "auditLog.details.settingOn(name=courses.settings.approval)",
    );
    expect(auditDetails(t, entry("setting_changed", { key: "courses.teacher_course_limit", from: 1, to: 2 }))).toBe(
      "auditLog.details.settingValue(name=courses.settings.limit,from=1,to=2)",
    );
    // AF-049 W5 (brief item 3): «عدد المقررات في العام»: من عدة مقررات إلى مقرر واحد.
    expect(auditDetails(t, entry("setting_changed", { key: "courses.parallel", from: true, to: false }))).toBe(
      "auditLog.details.settingValue(name=courses.settings.perYear,from=auditLog.details.perYearSeveral,to=auditLog.details.perYearOne)",
    );
  });
});
