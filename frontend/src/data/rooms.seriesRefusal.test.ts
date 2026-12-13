// SPDX-License-Identifier: AGPL-3.0-or-later
import { describe, expect, it } from "vitest";
import { seriesOfRefusal } from "./rooms";

describe("seriesOfRefusal (AF-024 phase C, the pointer to «نقل»)", () => {
  it("returns her series for already_in_series", () => {
    const err = { response: { data: { code: "already_in_series", series_id: "r1", enrollment_id: "e1" } } };
    expect(seriesOfRefusal(err)).toBe("r1");
  });

  it("returns null for anything else", () => {
    expect(seriesOfRefusal({ response: { data: { code: "series_full" } } })).toBeNull();
    expect(seriesOfRefusal(new Error("x"))).toBeNull();
    expect(seriesOfRefusal(null)).toBeNull();
  });
});
