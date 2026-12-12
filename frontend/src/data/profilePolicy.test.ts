// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from "vitest";
import {
  PHONE_DIAL_CODE,
  cleanOmanLocalPhone,
  isValidOmanLocalPhone,
  phoneRule,
} from "./profilePolicy";

describe("phone rule per country (AF-020)", () => {
  it("gives Oman its own dial code, 8-digit example and pattern", () => {
    const om = phoneRule("OM");
    expect(om.dialCode).toBe("+968");
    expect(PHONE_DIAL_CODE).toBe("+968");
    expect(om.digits).toBe(8);
    expect(om.example).toHaveLength(om.digits);
    expect(om.pattern.test(om.example)).toBe(true);
    // Not the old Saudi example.
    expect(om.example).not.toBe("500000000");
  });

  it("drives length and validation from the same entry", () => {
    expect(cleanOmanLocalPhone("9123 4567 99")).toBe("91234567");
    expect(isValidOmanLocalPhone("91234567")).toBe(true);
    expect(isValidOmanLocalPhone("71234567")).toBe(true);
    expect(isValidOmanLocalPhone("51234567")).toBe(false);
    expect(isValidOmanLocalPhone("9123456")).toBe(false);
  });

  it("falls back to the profile country for an unknown one", () => {
    expect(phoneRule("XX")).toBe(phoneRule("OM"));
  });
});
