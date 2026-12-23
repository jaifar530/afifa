// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 fix 1 (F1): when the support button shows, and the room a bar stuck
// to the bottom of the screen leaves for it on its inline-end side.

import { describe, expect, it } from "vitest";
import { SUPPORT_BUTTON_CLEARANCE, SUPPORT_CARD_CLEARANCE, supportButtonShownOn, supportClearanceClass } from "./supportButtonShown";

describe("supportButtonShownOn", () => {
  it("shows with a WhatsApp number or an e-mail, on an ordinary page", () => {
    expect(supportButtonShownOn("/admin/courses/setup", { whatsapp: "96890000000", email: null })).toBe(true);
    expect(supportButtonShownOn("/admin/courses/setup", { whatsapp: null, email: "support@example.org" })).toBe(true);
  });

  it("hides with no contact (switch off, both empty, or not loaded)", () => {
    expect(supportButtonShownOn("/admin/courses/setup", { whatsapp: null, email: null })).toBe(false);
    expect(supportButtonShownOn("/admin/courses/setup", { whatsapp: "", email: "" })).toBe(false);
    expect(supportButtonShownOn("/admin/courses/setup", undefined)).toBe(false);
    expect(supportButtonShownOn("/admin/courses/setup", null)).toBe(false);
  });

  it("hides in a live room and the demo room, as before", () => {
    const contact = { whatsapp: "96890000000", email: "support@example.org" };
    expect(supportButtonShownOn("/sessions/s1/live", contact)).toBe(false);
    expect(supportButtonShownOn("/demo", contact)).toBe(false);
    expect(supportButtonShownOn("/sessions/s1", contact)).toBe(true);
  });
});

describe("supportClearanceClass", () => {
  it("reserves room on the inline-end side (left in Arabic, right in English) below xl", () => {
    expect(supportClearanceClass(true)).toBe(SUPPORT_BUTTON_CLEARANCE);
    // Logical padding (pe-*), so one class serves RTL and LTR: the button is
    // `end-4`, on the same side as the bar's last button («التالي» / "Next").
    expect(SUPPORT_BUTTON_CLEARANCE).toMatch(/(^| )pe-\[4\.5rem\]( |$)/);
    expect(SUPPORT_BUTTON_CLEARANCE).not.toMatch(/(^| )(pl|pr|ps)-/);
    expect(SUPPORT_BUTTON_CLEARANCE).toMatch(/(^| )xl:pe-1( |$)/);
  });

  it("leaves the bar as it was while the button is not shown", () => {
    expect(supportClearanceClass(false)).toBe("");
  });

  it("clears the button: 4.5rem from the bar's edge passes the button's far side", () => {
    // Phone layout: page content 1rem in, the bar 0.25rem past it (-mx-1).
    const barEdge = 1 - 0.25;
    // Button: 1rem from the edge, 3.5rem wide, 4px (0.25rem) ring.
    const buttonFarSide = 1 + 3.5 + 0.25;
    expect(barEdge + 4.5).toBeGreaterThan(buttonFarSide);
  });
});

describe("SUPPORT_CARD_CLEARANCE (AF-069)", () => {
  it("clears the button beside «حفظ ومتابعة» in the card of a set-up page", () => {
    const rem = Number(/^max-sm:px-(\d+)$/.exec(SUPPORT_CARD_CLEARANCE)![1]) / 4;
    // px-4 of the page and p-6 of the card; the button's far side with its ring.
    expect(1 + 1.5 + rem).toBeGreaterThan(1 + 3.5 + 0.25);
  });
});
