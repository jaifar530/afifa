// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: document defaults (new elements centred), placeholder insertion at
// the cursor, and serial normalisation.

import { describe, expect, it } from "vitest";
import {
  docIsVerifiable,
  docNeeds,
  elementBox,
  emptyDoc,
  insertAtCursor,
  isVerseBlock,
  MARGIN_MM,
  newImageElement,
  newLineElement,
  newQrElement,
  newTextElement,
  normalizeSerial,
  pagePresetOf,
  placeholdersIn,
  placeholderToken,
  recommendedBackgroundPx,
  contrastRatio,
  type CertificateDoc,
} from "./certificates";

function centreX(doc: CertificateDoc, el: Parameters<typeof elementBox>[0]): number {
  const b = elementBox(el);
  return b.x + b.w / 2 - doc.page.width_mm / 2;
}

describe("new elements are centred by default", () => {
  const doc = emptyDoc();

  it("a text block spans the page width minus 20 mm margins, centred, centre-aligned and RTL", () => {
    const t = newTextElement(doc, "نص");
    expect(t.x).toBe(MARGIN_MM);
    expect(t.w).toBe(297 - 2 * MARGIN_MM);
    expect(t.align).toBe("center");
    expect(t.direction).toBe("rtl");
    expect(centreX(doc, t)).toBeCloseTo(0, 5);
  });

  it("an image, a QR code and a line are centred horizontally", () => {
    const img = newImageElement(doc, "signature", { id: "a1", width_px: 1000, height_px: 400 });
    expect(img.w).toBe(50);
    expect(img.h).toBe(20);
    expect(centreX(doc, img)).toBeCloseTo(0, 5);
    const qr = newQrElement(doc);
    expect(qr.size).toBeGreaterThanOrEqual(18);
    expect(centreX(doc, qr)).toBeCloseTo(0, 5);
    expect(centreX(doc, newLineElement(doc))).toBeCloseTo(0, 5);
  });

  it("works on a portrait page too", () => {
    const portrait = { ...doc, page: { ...doc.page, width_mm: 210, height_mm: 297 } };
    const t = newTextElement(portrait, "x");
    expect(t.w).toBe(170);
    expect(centreX(portrait, t)).toBeCloseTo(0, 5);
  });

  it("gives unique ids", () => {
    const t1 = newTextElement(doc, "a");
    const withT1 = { ...doc, elements: [t1] };
    expect(newTextElement(withT1, "b").id).toBe("t2");
  });
});

describe("placeholders", () => {
  it("inserts the token at the cursor", () => {
    expect(insertAtCursor("تشهد بأن  أتمّت", 9, 9, placeholderToken("student_full_name"))).toEqual({
      text: "تشهد بأن {{student_full_name}} أتمّت",
      cursor: 9 + "{{student_full_name}}".length,
    });
  });

  it("replaces a selection, and appends when there is no cursor", () => {
    expect(insertAtCursor("abcdef", 2, 4, "{{grade}}").text).toBe("ab{{grade}}ef");
    expect(insertAtCursor("abc", null, null, "{{serial}}")).toEqual({ text: "abc{{serial}}", cursor: 13 });
    expect(insertAtCursor("abc", 99, 120, "X").text).toBe("abcX");
  });

  it("finds the placeholders a document uses and what the issue form must ask for", () => {
    expect(placeholdersIn("{{room_name}} و {{ grade }} و {{room_name}}")).toEqual(["room_name", "grade"]);
    const doc = emptyDoc();
    const withText = { ...doc, elements: [newTextElement(doc, "{{teacher_name}} {{achievement}}")] };
    expect(docNeeds(withText)).toEqual({ room: true, achievement: true, grade: false });
    expect(docIsVerifiable(withText)).toBe(false);
    expect(docIsVerifiable({ ...doc, elements: [newTextElement(doc, "{{serial}}")] })).toBe(true);
    expect(docIsVerifiable({ ...doc, elements: [newQrElement(doc)] })).toBe(true);
  });

  it("marks verse blocks by font or Quranic marks", () => {
    const doc = emptyDoc();
    expect(isVerseBlock(newTextElement(doc, "نص عادي"))).toBe(false);
    expect(isVerseBlock(newTextElement(doc, "x", { font: "Amiri Quran" }))).toBe(true);
    expect(isVerseBlock(newTextElement(doc, "﴿ إِنَّا أَعْطَيْنَاكَ الْكَوْثَرَ ﴾"))).toBe(true);
  });
});

describe("serials and pages", () => {
  it("normalises a typed serial", () => {
    expect(normalizeSerial("af-k7qxm-2pd4t")).toBe("AF-K7QXM-2PD4T");
    expect(normalizeSerial(" AF K7QXM 2PD4T ")).toBe("AF-K7QXM-2PD4T");
    expect(normalizeSerial("K7QXMOPDIL")).toBe("AF-K7QXM-0PD11");
    expect(normalizeSerial("abc")).toBe("ABC");
  });

  it("knows the presets and the recommended background size", () => {
    expect(pagePresetOf({ width_mm: 297, height_mm: 210 })).toBe("a4_landscape");
    expect(pagePresetOf({ width_mm: 210, height_mm: 148 })).toBe("a5_landscape");
    expect(pagePresetOf({ width_mm: 300, height_mm: 200 })).toBe("custom");
    expect(recommendedBackgroundPx({ width_mm: 297, height_mm: 210 })).toEqual({ w: 3508, h: 2480 });
  });

  it("measures colour contrast", () => {
    expect(contrastRatio("#000000", "#FFFFFF")).toBeCloseTo(21, 0);
    expect(contrastRatio("#FFFFFF", "#FFFFFF")).toBeCloseTo(1, 5);
  });
});
