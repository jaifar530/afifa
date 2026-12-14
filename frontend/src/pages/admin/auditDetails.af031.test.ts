// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from "vitest";
import type { TFunction } from "i18next";
import { auditDetails } from "./AuditLogPage";
import type { AuditEntry } from "../../data/auditLog";

const t = ((key: string, o?: Record<string, unknown>) => `${key}${o ? JSON.stringify(o) : ""}`) as unknown as TFunction;
const entry = (details: Record<string, unknown>, label: string | null = "SQU") =>
  ({ action: "institution_changed", details, target_label: label }) as unknown as AuditEntry;

describe("AF-031 audit details for institutions (build notes B4)", () => {
  it("names the institutions card's operation and code", () => {
    expect(auditDetails(t, entry({ op: "created", code: "SQU" }))).toBe('auditLog.details.institution_created{"code":"SQU"}');
    expect(auditDetails(t, entry({ op: "deleted", from: { name: "x" } }))).toBe(
      'auditLog.details.institution_deleted{"code":"SQU"}',
    );
  });

  it("keeps a user's institution move as from / to", () => {
    expect(auditDetails(t, entry({ from: "A", to: "B" }, null))).toBe(
      'auditLog.details.emailChanged{"from":"A","to":"B"}',
    );
  });
});
