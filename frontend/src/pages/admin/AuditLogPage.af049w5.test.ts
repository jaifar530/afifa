// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 W5 (brief item 3): a change of the setting `courses.parallel` reads
// «"عدد المقررات في العام": من عدة مقررات إلى مقرر واحد» in the audit log, not
// «"المقررات المتوازية" متوقف». The other course settings read as before.

import { describe, expect, it } from "vitest";
import type { TFunction } from "i18next";
import { auditDetails } from "./AuditLogPage";
import type { AuditEntry } from "../../data/auditLog";
import ar from "../../i18n/locales/ar.json";
import en from "../../i18n/locales/en.json";

function lookup(dict: unknown, key: string): unknown {
  return key.split(".").reduce<unknown>(
    (node, part) => (node && typeof node === "object" ? (node as Record<string, unknown>)[part] : undefined),
    dict,
  );
}

/** The real texts with `{{x}}` filled in, as i18next would. */
const tOf = (dict: unknown) =>
  ((key: string, vars?: Record<string, unknown>) =>
    String(lookup(dict, key) ?? key).replace(/{{(\w+)}}/g, (_, k: string) => String(vars?.[k] ?? ""))) as unknown as TFunction;

const entry = (details: Record<string, unknown>): AuditEntry =>
  ({
    id: 1,
    at: "2026-12-17T08:30:00Z",
    actor_id: "a",
    actor_email: "a@example.com",
    actor_role: "admin",
    action: "setting_changed",
    target_type: "setting",
    target_id: null,
    target_label: null,
    details,
    ip: null,
  }) as unknown as AuditEntry;

describe("the setting «عدد المقررات في العام» in the audit log (AF-049 W5)", () => {
  it("names the setting by its new label and the values in words", () => {
    const t = tOf(ar);
    expect(auditDetails(t, entry({ key: "courses.parallel", from: true, to: false }))).toBe(
      "«عدد المقررات في العام»: من عدة مقررات إلى مقرر واحد",
    );
    expect(auditDetails(t, entry({ key: "courses.parallel", from: false, to: true }))).toBe(
      "«عدد المقررات في العام»: من مقرر واحد إلى عدة مقررات",
    );
    expect(auditDetails(tOf(en), entry({ key: "courses.parallel", from: false, to: true }))).toMatch(/One course.+Several courses/);
  });

  it("an older row without `from` shows a dash; the other course settings are unchanged", () => {
    const t = tOf(ar);
    expect(auditDetails(t, entry({ key: "courses.parallel", to: false }))).toBe("«عدد المقررات في العام»: من — إلى مقرر واحد");
    expect(auditDetails(t, entry({ key: "courses.series_approval", from: false, to: true }))).toBe(
      `«${String(lookup(ar, "courses.settings.approval"))}» مفعّل`,
    );
    expect(auditDetails(t, entry({ key: "courses.teacher_course_limit", from: 1, to: 2 }))).toBe(
      `«${String(lookup(ar, "courses.settings.limit"))}»: من 1 إلى 2`,
    );
  });
});
