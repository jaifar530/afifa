// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-053: the owner's words (2026-12-18). The weekly group a أميرة teaches is
// «الحلقات» and one meeting is «الحلقة». No Arabic text says «سلسلة / سلاسل»
// (in any form) or «حصة / حصص». «الحصاد» (harvest) and «إحصاء» are other words
// and stay allowed. French is off and keeps its own texts, so fr.json is not
// checked here.

import ts from "typescript";
import { describe, expect, it } from "vitest";
import ar from "./locales/ar.json";

/** «سلسلة», «السلسلة», «سلسلتكِ», «سلاسل», «لسلاسلهن»… */
const SERIES = /سلسل|سلاسل/;
/** «حصة», «الحصة», «حصّة», «حصص», «حصتكِ»; not «الحصاد», «إحصاء», «حصل». */
const HISSA = /حصّ?[ةصت]/;
/** The group's name in front of the meetings' name, which reads twice. */
const DOUBLED = /حلقات (?:ال)?حلقات/;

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

// `import.meta.glob` needs its options written inline (Vite reads them at build time).
/** Every website source outside the tests and the test helpers, as text. */
const sources = import.meta.glob<string>(["../**/*.{ts,tsx}", "!../**/*.test.{ts,tsx}", "!../test/**"], {
  query: "?raw",
  import: "default",
  eager: true,
});

/** The string literals, template parts and JSX text of one source file (comments left out). */
function literals(file: string, text: string): string[] {
  const kind = file.endsWith(".tsx") ? ts.ScriptKind.TSX : ts.ScriptKind.TS;
  const source = ts.createSourceFile(file, text, ts.ScriptTarget.Latest, false, kind);
  const out: string[] = [];
  const visit = (node: ts.Node): void => {
    if (
      ts.isStringLiteral(node) ||
      ts.isNoSubstitutionTemplateLiteral(node) ||
      ts.isTemplateHead(node) ||
      ts.isTemplateMiddle(node) ||
      ts.isTemplateTail(node)
    ) {
      out.push(node.text);
    } else if (ts.isJsxText(node)) {
      out.push(node.getText(source));
    }
    ts.forEachChild(node, visit);
  };
  visit(source);
  return out;
}

describe("AF-053: «الحلقات» for the group, «الحلقة» for one meeting", () => {
  const all = strings(ar, "");

  it("the patterns tell the words apart", () => {
    for (const word of ["سلسلة", "السلسلة", "سلسلتكِ", "سلاسل", "لسلاسلهن"]) expect(SERIES.test(word), word).toBe(true);
    for (const word of ["حصة", "الحصة", "حصّة", "الحصص", "حصتكِ"]) expect(HISSA.test(word), word).toBe(true);
    for (const word of ["الحصاد", "إحصاءات", "حصل", "الحلقات"]) {
      expect(HISSA.test(word), word).toBe(false);
      expect(SERIES.test(word), word).toBe(false);
    }
  });

  it("no Arabic text says «سلسلة / سلاسل»", () => {
    expect(all.length).toBeGreaterThan(3000);
    expect(all.filter(([, v]) => SERIES.test(v)).map(([k]) => k)).toEqual([]);
  });

  it("no Arabic text says «حصة / حصص»", () => {
    expect(all.filter(([, v]) => HISSA.test(v)).map(([k]) => k)).toEqual([]);
  });

  it("never «حلقات الحلقات» or «حلقات حلقات»", () => {
    expect(all.filter(([, v]) => DOUBLED.test(v)).map(([k]) => k)).toEqual([]);
  });

  it("the menu has «الحلقات» once: the groups, and «جدول الحلقات» for the calendar", () => {
    expect(lookup(ar, "nav.rooms")).toBe("الحلقات");
    expect(lookup(ar, "nav.sessions")).toBe("جدول الحلقات");
    expect(lookup(ar, "nav.rooms")).not.toBe(lookup(ar, "nav.sessions"));
    expect(lookup(ar, "nav.archivedRooms")).toBe("الحلقات المؤرشفة");
    expect(lookup(ar, "rooms.title")).toBe("الحلقات");
    expect(lookup(ar, "rooms.tabMyRooms")).toBe("حلقاتي");
    expect(lookup(ar, "rooms.archivedRoomsPageTitle")).toBe("الحلقات المؤرشفة");
  });

  it("words the brief's table", () => {
    const named: Record<string, string> = {
      "rooms.teacher": "أميرة الحلقات",
      "rooms.roomName": "اسم الحلقات",
      "rooms.deleteConfirm":
        "هل أنتِ متأكدة من حذف «{{name}}» نهائيًا؟ ستُحذف كل حلقاتها مع التسجيلات والسجل. لا يمكن التراجع عن هذا الإجراء.",
      "help.groups.series": "الحلقات وجدولها",
      "home.studentEmptyTitle": "اختاري حلقاتكِ لتبدئي",
      "home.studentEmptyCta": "اختاري حلقاتكِ",
      "courses.nav.choose": "اختاري حلقاتكِ",
      "courses.choose.title": "اختاري حلقاتكِ",
      "courses.choose.home.title": "اختاري حلقاتكِ",
      "courses.choose.home.cta": "اختاري حلقاتكِ",
      "courses.choose.home.pickTitle": "اختاري مقرركِ وحلقاتكِ",
      "guidance.steps.student.choose.title": "اختاري حلقاتكِ",
      "guidance.steps.student.choose.action": "اختاري حلقاتكِ",
      "guidance.steps.student.attend.locked": "بعد اختيار حلقاتكِ.",
      "join.mySeries": "حلقاتي",
      "users.communication.firstSessionGuide.description":
        "إرسال دليل مختصر يوضّح الفرق بين «الحلقات» و«الحلقة» وكيفية إنشاء أول حلقة.",
    };
    for (const [key, text] of Object.entries(named)) expect(lookup(ar, key), key).toBe(text);
  });

  it("quotes the student's page by its new name «اختاري حلقاتكِ»", () => {
    expect(all.filter(([, v]) => /«اختاري حلقتك/.test(v)).map(([k]) => k)).toEqual([]);
  });

  it("a meeting is «حلقة», never «جلسة» (the owner rejected it); only the sign-in «جلسة الدخول» stays", () => {
    const meeting = /(?<!\p{L})(?:ال|و|ب|ل|ف)*جلس(?:ة|ات|تها|تكِ|تك)(?!\p{L})/u;
    const offenders = all.filter(([, v]) => meeting.test(v.replace(/جلسة الدخول/g, ""))).map(([k]) => k);
    expect(offenders).toEqual([]);
  });

  it("where groups and meetings share a screen, the meetings read «جدول الحلقات» or are counted, never a bare «الحلقات»", () => {
    expect(lookup(ar, "roomTabs.sessions")).toBe("جدول الحلقات");
    expect(lookup(ar, "supervision.teacher.tabs.sessions")).toBe("جدول الحلقات");
    expect(lookup(ar, "supervision.teacher.tabs.rooms")).toBe("الحلقات");
    expect(lookup(ar, "courses.series.sessions")).toBe("عدد الحلقات");
    expect(lookup(ar, "courses.admin.allSeries")).toBe("حلقات الأميرات ({{n}})");
    expect(lookup(ar, "admin.dashboard.kpi.sessions_completed")).toBe("حلقات انعقدت");
    // The أميرات table counts every meeting, held or not (admin/queries.rs).
    expect(lookup(ar, "admin.dashboard.teachers.sessions")).toBe("عدد الحلقات");
    expect(lookup(ar, "admin.dashboard.tabs.sessions")).not.toBe(lookup(ar, "admin.dashboard.halaqat.title"));
    // The home card shows «{n} {label}» after the heading «حلقاتي»: the label must not be «الحلقات».
    expect(lookup(ar, "home.stats.rooms")).toBe("نشطة");
    expect(lookup(ar, "tz.roomTime")).toBe("بتوقيت {{city}}");
  });

  it("help-video groups have distinct names", () => {
    const groups = Object.values(lookup(ar, "help.groups") as Record<string, string>);
    expect(new Set(groups).size).toBe(groups.length);
  });

  it("no string in the website code says «سلسلة / سلاسل» or «حصة / حصص»", () => {
    expect(Object.keys(sources).length).toBeGreaterThan(200);
    const offenders: string[] = [];
    for (const [file, text] of Object.entries(sources)) {
      for (const literal of literals(file, text)) {
        if (SERIES.test(literal) || HISSA.test(literal) || DOUBLED.test(literal)) offenders.push(`${file}: ${literal}`);
      }
    }
    expect(offenders).toEqual([]);
  });
});
