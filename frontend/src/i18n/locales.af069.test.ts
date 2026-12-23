// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-069: the site speaks to a woman and about طالبات. No Arabic text tells
// her «حاول» or calls her students «الطلاب».

import { describe, expect, it } from "vitest";
import ar from "./locales/ar.json";

function entries(node: object, path = ""): [string, string][] {
  return Object.entries(node).flatMap(([k, v]) =>
    typeof v === "string" ? [[path + k, v] as [string, string]] : entries(v as object, `${path}${k}.`),
  );
}

/** Left as they are, for the owner to decide (AF-069 report). */
const LEFT = [
  "auth.errors.adminPasswordOnly", // to «مدير النظام»
  "liveSession.screenShare.errors.failed",
  "demo.introPoint1", // «أنس», the invented reciter of the demo
  "demo.step1",
  "demo.showStudentView",
];

/** Without the vowel signs, and without passives («أُوقف», «استُخدم»), which are no orders. */
const strip = (s: string) => s.replace(/(أُ|استُ)[\u0621-\u0652]*/g, "").replace(/[\u064b-\u0652]/g, "");
const word = (list: string) => new RegExp(`(^|[^\\u0621-\\u0652])[وف]?(${list})(?![\\u0621-\\u0652])`);
const TO_HIM = word("حاول|اختر|أدخل|اكتب|ابحث|اضغط|افتح|انتظر|استخدم|أكمل|ابدأ|جرب|شارك|تأكد|أعد|أوقف|راجع|متأكد|اتركه|اتركها|اكتبه|اكتبها");
const THE_BOYS = word("طلاب|الطلاب|للطلاب|طلابي|طلابك|طالب|الطالب|طالبا|سأدعوهم");

/** Orders told from a noun only by their shadda, so read before it is stripped. */
const TO_HIM_SHADDA = word("فعّل|سجّل|حدّد|حدّث|غيّر|ذكّر|عبّئ|بدّل|صحّح|تحقّق من");

describe("Arabic texts are feminine (AF-069)", () => {
  it("«سأدعوهن لاحقًا»", () => {
    expect(ar.instant.inviteLater).toBe("سأدعوهن لاحقًا");
  });

  it("no masculine order, and no «طلاب»", () => {
    const wrong = entries(ar)
      .filter(([key, text]) => !LEFT.includes(key) && (TO_HIM_SHADDA.test(text) || TO_HIM.test(strip(text)) || THE_BOYS.test(strip(text))))
      .map(([key, text]) => `${key}: ${text}`);
    expect(wrong).toEqual([]);
  });
});
