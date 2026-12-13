// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: every `certificates.*` string exists in Arabic, English and French
// (plural forms compared by their base key), and every code the screens look
// up has its string.

import { describe, expect, it } from "vitest";
import ar from "./locales/ar.json";
import en from "./locales/en.json";
import fr from "./locales/fr.json";
import { CERTIFICATE_ERROR_CODES, CERTIFICATE_GENERIC_ERRORS } from "../lib/certificateErrors";
import { CERTIFICATE_KINDS, PAGE_PRESET_KEYS, PLACEHOLDER_KEYS, STARTER_KEYS } from "../lib/certificates";

const PLURAL = /_(zero|one|two|few|many|other)$/;

function leaves(node: unknown, path: string[] = []): [string, string][] {
  if (typeof node === "string") return [[path.join("."), node]];
  if (node && typeof node === "object") {
    return Object.entries(node as Record<string, unknown>).flatMap(([k, v]) => leaves(v, [...path, k]));
  }
  return [];
}

function lookup(dict: unknown, key: string): unknown {
  return key.split(".").reduce<unknown>(
    (node, part) => (node && typeof node === "object" ? (node as Record<string, unknown>)[part] : undefined),
    dict,
  );
}

/** A key exists when it is a string, or when its plural forms exist. */
function has(dict: unknown, key: string): boolean {
  const direct = lookup(dict, key);
  if (typeof direct === "string" && direct.length > 0) return true;
  return typeof lookup(dict, `${key}_other`) === "string";
}

const dicts = { ar, en, fr } as const;
const baseKeys = (dict: unknown) =>
  new Set(leaves((dict as { certificates: unknown }).certificates).map(([k]) => k.replace(PLURAL, "")));

describe("certificates.* strings", () => {
  it("has the same keys in Arabic, English and French", () => {
    const [a, e, f] = [baseKeys(ar), baseKeys(en), baseKeys(fr)];
    expect(a.size).toBeGreaterThan(250);
    const missing = (from: Set<string>, to: Set<string>) => [...from].filter((k) => !to.has(k));
    expect(missing(a, e), "in ar, not en").toEqual([]);
    expect(missing(a, f), "in ar, not fr").toEqual([]);
    expect(missing(e, a), "in en, not ar").toEqual([]);
    expect(missing(f, a), "in fr, not ar").toEqual([]);
  });

  it("has no empty value, and every plural has its forms", () => {
    for (const [lang, dict] of Object.entries(dicts)) {
      const all = leaves((dict as { certificates: unknown }).certificates);
      expect(all.filter(([, v]) => v.trim() === "").map(([k]) => k), lang).toEqual([]);
      const plurals = new Set(all.filter(([k]) => PLURAL.test(k)).map(([k]) => k.replace(PLURAL, "")));
      const forms = lang === "ar" ? ["zero", "one", "two", "few", "many", "other"] : ["one", "other"];
      for (const base of plurals) {
        for (const form of forms) {
          expect(typeof lookup(dict, `certificates.${base}_${form}`), `${lang}: ${base}_${form}`).toBe("string");
        }
      }
    }
  });

  it("has a string for every code the screens look up", () => {
    const keys = [
      ...CERTIFICATE_ERROR_CODES.map((c) => `certificates.errors.${c}`),
      ...CERTIFICATE_GENERIC_ERRORS.map((c) => `certificates.errors.${c}`),
      ...CERTIFICATE_KINDS.map((k) => `certificates.kinds.${k}`),
      ...PLACEHOLDER_KEYS.map((k) => `certificates.builder.placeholders.${k}`),
      ...STARTER_KEYS.flatMap((k) => [`certificates.starters.${k}.title`, `certificates.starters.${k}.description`]),
      ...PAGE_PRESET_KEYS.map((k) => `certificates.builder.props.presets.${k}`),
      ...["issued", "revoked", "replaced"].map((s) => `certificates.status.${s}`),
      ...["draft", "published", "archived"].map((s) => `certificates.templateStatus.${s}`),
      ...Array.from({ length: 12 }, (_, i) => `certificates.hijriMonths.m${i + 1}`),
      "nav.certificates",
      "nav.myCertificates",
      "nav.certificatesUnseen",
    ];
    for (const [lang, dict] of Object.entries(dicts)) {
      for (const key of keys) expect(has(dict, key), `${lang}: ${key}`).toBe(true);
    }
  });

  it("uses the wording of the plan in Arabic", () => {
    expect(lookup(ar, "nav.certificates")).toBe("الشهادات");
    expect(lookup(ar, "nav.myCertificates")).toBe("شهاداتي");
    expect(lookup(ar, "certificates.admin.tabTemplates")).toBe("القوالب");
    expect(lookup(ar, "certificates.admin.tabIssued")).toBe("الشهادات الصادرة");
    expect(lookup(ar, "certificates.issue.namePending")).toBe("لم تُكمل الاسم الرباعي بعد");
    expect(lookup(ar, "certificates.issue.duplicateBody")).toBe("صدرت شهادة مماثلة اليوم، إصدار أخرى؟");
    expect(lookup(ar, "certificates.issue.noEmail")).toBe("إصدار دون إرسال بريد");
    expect(lookup(ar, "certificates.issue.emailCount_many")).toBe("سيُرسل {{count}} بريدًا");
    expect(lookup(ar, "certificates.issued.nameChanged")).toBe("تغيّر الاسم");
    expect(lookup(ar, "certificates.builder.narrow")).toBe("مصمّم الشهادات يعمل على الحاسوب");
    expect(lookup(ar, "certificates.builder.props.insertField")).toBe("إدراج حقل");
    expect(lookup(ar, "certificates.builder.props.centre")).toBe("توسيط أفقي");
    expect(lookup(ar, "certificates.builder.props.fullWidth")).toBe("بعرض الصفحة");
    expect(lookup(ar, "certificates.builder.toolbar.longName")).toBe("اسم طويل");
    expect(lookup(ar, "certificates.builder.toolbar.realStudent")).toBe("طالبة حقيقية");
    expect(lookup(ar, "certificates.builder.props.verseNote")).toBe("انسخي الآية من مصحف موثوق، وتأكدي من مطابقتها.");
    expect(lookup(ar, "certificates.mine.tabIssued")).toBe("ما أصدرتُه");
    expect(lookup(ar, "certificates.verify.valid")).toBe("شهادة صحيحة ✓");
    expect(lookup(ar, "certificates.verify.replaced")).toBe("استُبدلت هذه الشهادة بنسخة مصحّحة");
    expect(lookup(ar, "certificates.verify.revoked")).toBe("هذه الشهادة ملغاة");
    expect(lookup(ar, "certificates.verify.unknown")).toBe("لا توجد شهادة بهذا الرقم");
    expect(lookup(ar, "certificates.verify.notIjazah")).toBe("هذه شهادة صادرة عن منصة عفيفة، وليست إجازة قرآنية بالسند.");
    expect(lookup(en, "certificates.verify.notIjazah")).toBe(
      "This certificate is issued by the Afifa platform. It is not a Quranic ijazah.",
    );
  });

  it("extends the AF-017 name note with the verification page", () => {
    expect(lookup(ar, "nameParts.certificateNote")).toContain("ويظهر في صفحة التحقق من الشهادة");
    expect(lookup(en, "nameParts.certificateNote")).toContain("verification page");
    expect(lookup(fr, "nameParts.certificateNote")).toContain("page de vérification");
  });

  it("never calls a starter or kind an ijazah", () => {
    const words = /إجاز|اجاز|سند|ijaz|sanad/i;
    for (const dict of Object.values(dicts)) {
      const d = dict as unknown as { certificates: { kinds: unknown; starters: unknown; templates: unknown } };
      for (const [, v] of [...leaves(d.certificates.kinds), ...leaves(d.certificates.starters)]) {
        expect(words.test(v), v).toBe(false);
      }
    }
  });
});
