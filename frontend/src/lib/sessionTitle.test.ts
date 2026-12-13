// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import i18n from "../i18n";
import { sessionTitle } from "./sessionTitle";

describe("sessionTitle (AF-024 D7)", () => {
  const t = i18n.getFixedT("ar");

  it("keeps her own title", () => {
    expect(sessionTitle(t, { title: "  حلقة أنس ", sequence_no: 3 })).toBe("حلقة أنس");
  });

  it("shows «الحلقة N» for an untitled course حلقة", () => {
    expect(sessionTitle(t, { title: null, sequence_no: 3 })).toBe(t("courses.sessionN", { n: 3 }));
    expect(sessionTitle(t, { title: "   ", sequence_no: 12 })).toContain("12");
  });

  it("keeps the generic label outside a course", () => {
    expect(sessionTitle(t, { title: null })).toBe(t("sessions.untitledTitle"));
    expect(sessionTitle(t, { title: "", sequence_no: null })).toBe(t("sessions.untitledTitle"));
  });
});
