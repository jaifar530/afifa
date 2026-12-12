// SPDX-License-Identifier: AGPL-3.0-or-later

import { describe, expect, it } from "vitest";
import { gsiLocale, gsiScriptSrc } from "./googleAuth";

describe("AF-012 Google button language", () => {
  it("maps the app language to a GIS locale", () => {
    expect(gsiLocale("ar")).toBe("ar");
    expect(gsiLocale("ar-u-nu-latn")).toBe("ar");
    expect(gsiLocale("en-US")).toBe("en");
    expect(gsiLocale("fr")).toBe("fr");
    expect(gsiLocale("de")).toBe("en");
    expect(gsiLocale("")).toBe("en");
  });

  it("loads the GIS script with hl set to the page language", () => {
    expect(gsiScriptSrc("ar-u-nu-latn")).toBe("https://accounts.google.com/gsi/client?hl=ar");
    expect(gsiScriptSrc("en")).toBe("https://accounts.google.com/gsi/client?hl=en");
  });
});
