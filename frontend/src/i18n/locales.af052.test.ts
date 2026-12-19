// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-052 fix 6: the live room, the حلقة / series pages and the home cards
// that lead to them address a woman, and name her students as women. The
// strings the brief names are pinned word for word; the swept namespaces are
// checked for the masculine forms the sweep removed. English and French keep
// their texts.

import { describe, expect, it } from "vitest";
import ar from "./locales/ar.json";
import en from "./locales/en.json";

function lookup(dict: unknown, key: string): unknown {
  return key.split(".").reduce<unknown>((node, k) => (node as Record<string, unknown> | undefined)?.[k], dict);
}

function strings(node: unknown, path: string, out: [string, string][] = []): [string, string][] {
  if (typeof node === "string") out.push([path, node]);
  else if (node && typeof node === "object") {
    for (const [k, v] of Object.entries(node as Record<string, unknown>)) strings(v, path ? `${path}.${k}` : k, out);
  }
  return out;
}

describe("AF-052 fix 6: feminine texts in the live room and the حلقة screens", () => {
  it("words the strings the brief names", () => {
    const named: Record<string, string> = {
      "instant.start": "ابدئي حلقة الآن",
      "newSession.now": "ابدئي حلقة الآن",
      "rooms.maxStudentsShort": "الحد الأقصى للطالبات: {{count}}",
      "rooms.enrolledFraction": "الطالبات: {{enrolled}} من {{max}}",
      "rooms.enrolledStudents": "الطالبات المسجلات",
      "enrollment.headerCount": "الطالبات المسجلات (\u2066{{count}}/{{max}}\u2069)",
      "enrollment.enrollStudent": "تسجيل طالبة",
      "enrollment.enrollModalTitle": "تسجيل طالبة",
      "enrollment.removeStudent": "إزالة الطالبة",
      "enrollment.removeTitle": "إزالة طالبة",
      "profile.completeTitle": "أكملي ملفكِ الشخصي",
      "liveSession.grading.openAnnotationsNote_one": "ملاحظة مفتوحة واحدة ستُحفظ واجبًا للطالبة",
      "liveSession.grading.openAnnotationsNote_two": "ملاحظتان مفتوحتان ستُحفظان واجبًا للطالبة",
      "liveSession.grading.openAnnotationsNote_few": "{{count}} ملاحظات مفتوحة ستُحفظ واجبًا للطالبة",
      "liveSession.grading.openAnnotationsNote_many": "{{count}} ملاحظة مفتوحة ستُحفظ واجبًا للطالبة",
      "liveSession.grading.openAnnotationsNote_other": "{{count}} ملاحظة مفتوحة ستُحفظ واجبًا للطالبة",
      "liveSession.userJoinedAnnounce": "انضمت {{name}} إلى الحلقة",
      "liveSession.userLeftAnnounce": "غادرت {{name}} الحلقة",
      "liveSession.notConnectedBadge": "غائبة",
      "liveSession.zoneNotConnected": "غير متصلات",
      "invite.status.joined": "انضمّت",
      "invite.inviteStudents": "دعوة الطالبات",
      "invite.adminDirectAdd": "إضافة طالبة مباشرة",
      "invite.joinsViaLink": "انضممن عبر الرابط: {{count}}",
    };
    for (const [key, text] of Object.entries(named)) expect(lookup(ar, key), key).toBe(text);
  });

  it("leaves no masculine address or «طالب / الطلاب» in the swept screens", () => {
    const namespaces = [
      "liveSession",
      "livePage",
      "sessions",
      "instant",
      "newSession",
      "roomDetail",
      "roomTabs",
      "rooms",
      "enrollment",
      "memory",
      "cockpit",
      "activation",
      "home",
      "studentHome",
      "agenda",
      "invite",
    ];
    const masculine =
      /(^|[^\u0621-\u064A])(ابدأ|أضف|اختر|اضغط|أكمل|اكتب|شارك|استخدم|اسمح|سجّل|حدّد|أنشئ|ادعُ|انضم|غيّر|جرّب|ابحث|حرّك|صحّح|فعّل|طالب|الطالب|للطالب|الطلاب|طلاب|طلابك|المسجلون|أنت|يمكنك|لديك|ملفك|حلقتك|صفحتك|تريد)(?!\u0650)[\u064B-\u064F\u0651\u0652]*(?=[^\u0621-\u0652]|$)/;
    const left = namespaces.flatMap((n) => strings(lookup(ar, n), n)).filter(([, v]) => masculine.test(v));
    // `rooms.forbiddenRoom` keeps the unvocalized «يمكنك» (gender-neutral in
    // writing; pinned by the AF-024 vocabulary test).
    expect(left.map(([k]) => k)).toEqual(["rooms.forbiddenRoom"]);
  });

  it("keeps the English texts", () => {
    expect(lookup(en, "instant.start")).toBe("Start a session now");
    expect(lookup(en, "enrollment.enrollStudent")).toBe("Enroll student");
  });
});
