// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030: the audit page names the new join-link and delivery-mode actions in
// words, in every language, and never shows a Meet link.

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
    at: "2026-12-14T08:30:00Z",
    actor_id: "a",
    actor_email: "a@example.com",
    actor_role: "teacher",
    action,
    target_type: "session",
    target_id: "s",
    target_label: "x",
    details,
    ip: null,
  }) as unknown as AuditEntry;

describe("AF-030 audit actions", () => {
  it("are listed and labelled in Arabic, English and French", () => {
    for (const action of ["venue_changed", "join_code_regenerated", "session_venue_switched"]) {
      expect(AUDIT_ACTIONS as readonly string[]).toContain(action);
      for (const [lang, dict] of Object.entries({ ar, en, fr })) {
        const actions = (dict as { auditLog: { actions: Record<string, string> } }).auditLog.actions;
        expect(actions[action], `${lang}: ${action}`).toBeTruthy();
      }
    }
  });

  it("describe a switch with mode names only", () => {
    const line = auditDetails(t, entry("session_venue_switched", { from: "livekit", to: "google_meet", apply_to_series: true }));
    expect(line).toBe("auditLog.details.venueChanged(from=delivery.afifa,to=delivery.meet) · auditLog.details.venueWholeSeries");
    expect(line).not.toMatch(/meet\.google\.com/);
  });

  it("describe a series change, a session that follows its series and a new Meet link", () => {
    expect(
      auditDetails(t, entry("venue_changed", { scope: "session", from: "google_meet", to: null, link_changed: true })),
    ).toBe("auditLog.details.venueChanged(from=delivery.meet,to=auditLog.details.venueFollowSeries) · auditLog.details.meetLinkChanged");
  });

  it("name the Meet switch in a setting change", () => {
    expect(auditDetails(t, entry("setting_changed", { key: "meet_delivery_enabled", to: false }))).toBe(
      "auditLog.details.settingOff(name=adminSettings.meetSwitch)",
    );
  });
});
