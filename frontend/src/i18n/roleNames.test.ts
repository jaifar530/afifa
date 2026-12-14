// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-031 (plan 3.6): the bare «المشرفة» / «مشرفة» / «مشرفات» no longer names a
// role. Two roles carry the word now, so every Arabic string names the one it
// means in full: «مشرفة الأميرات» (the teachers' supervisor) or «مشرفة المنصة»
// (platform staff). The only bare forms left are possessives, where an أميرة
// reads about her own مشرفة («مشرفتكِ», «مشرفتها» ...): they can mean nothing
// else.

import { describe, expect, it } from "vitest";
import ar from "./locales/ar.json";
import en from "./locales/en.json";
import fr from "./locales/fr.json";

/**
 * Keys kept on purpose with a bare form. Each needs a reason; keep it short.
 * (Empty today: every string could be named in full or is a possessive.)
 */
const ALLOWED_KEYS: Record<string, string> = {};

/** Every string of a locale file with its dotted key. */
function strings(dict: unknown, prefix = ""): [string, string][] {
  if (typeof dict === "string") return [[prefix, dict]];
  if (!dict || typeof dict !== "object") return [];
  return Object.entries(dict as Record<string, unknown>).flatMap(([k, v]) => strings(v, prefix ? `${prefix}.${k}` : k));
}

/** Diacritics and the tatweel do not change the word. */
function bare(word: string): string {
  return word.replace(/[ً-ٰٟـ]/g, "");
}

/** Punctuation around a word (Arabic and Latin). */
function trimPunctuation(word: string): string {
  return word.replace(/^[«»"'“”()[\]{}:;,.!?،؛؟…\-–—]+|[«»"'“”()[\]{}:;,.!?،؛؟…\-–—]+$/g, "");
}

/** Words that may follow the role word to name a role in full. */
const FULL_NAME_NEXT = new Set(["الأميرات", "المنصة", "أميرات"]);

/**
 * The bare uses of the role word in one string. A use is fine when it is
 * followed by «الأميرات» / «المنصة» (or the indefinite «أميرات»: «مشرفة أميرات
 * أخرى»), or when it carries a possessive suffix (مشرفتكِ، مشرفتها، مشرفاتها).
 */
function bareRoleWords(text: string): string[] {
  const words = text.split(/\s+/).map((w) => bare(trimPunctuation(w)));
  const found: string[] = [];
  words.forEach((word, i) => {
    if (!word.includes("مشرف")) return;
    // Prefixes: و ف ب ل ك and the article, in any usual order (والمشرفة، لمشرفات، بالمشرفة).
    const core = word.replace(/^(?:[وف]?[بلك]?(?:ال)?|[وف]?ل(?:ل)?)(?=مشرف)/, "");
    if (/^مشرف(?:ت|ات)(?:ك|كم|كن|ها|هم|هن|ي|نا)$/.test(core)) return; // possessive
    const next = words[i + 1] ?? "";
    if ((core === "مشرفة" || core === "مشرفات") && FULL_NAME_NEXT.has(next)) return;
    found.push(word);
  });
  return found;
}

describe("AF-031 role names in Arabic", () => {
  it("recognises the forms it allows and the ones it refuses", () => {
    expect(bareRoleWords("مشرفة الأميرات")).toEqual([]);
    expect(bareRoleWords("مشرفات المنصة")).toEqual([]);
    expect(bareRoleWords("إلى مشرفة أميرات أخرى")).toEqual([]);
    expect(bareRoleWords("أُبلغت مشرفتكِ")).toEqual([]);
    expect(bareRoleWords("تقرّر مشرفتك")).toEqual([]);
    expect(bareRoleWords("أميراتها ومشرفاتها")).toEqual([]);
    expect(bareRoleWords("لمشرفات الأميرات")).toEqual([]);
    expect(bareRoleWords("«مشرفة المنصة»")).toEqual([]);
    expect(bareRoleWords("المشرفة")).toEqual(["المشرفة"]);
    expect(bareRoleWords("الإدارة أو المشرفة.")).toEqual(["المشرفة"]);
    expect(bareRoleWords("بلا مشرفة")).toEqual(["مشرفة"]);
    expect(bareRoleWords("للمشرفات")).toEqual(["للمشرفات"]);
    expect(bareRoleWords("مشرفة {{name}}")).toEqual(["مشرفة"]);
  });

  it("names every role in full: no bare «المشرفة» / «مشرفة» / «مشرفات» in ar.json", () => {
    const offenders = strings(ar)
      .filter(([key]) => !(key in ALLOWED_KEYS))
      .map(([key, text]) => [key, bareRoleWords(text)] as const)
      .filter(([, words]) => words.length > 0)
      .map(([key, words]) => `${key}: ${words.join(", ")}`);
    expect(offenders).toEqual([]);
  });

  it("allow-list entries exist and still need it", () => {
    const all = new Map(strings(ar));
    for (const key of Object.keys(ALLOWED_KEYS)) {
      expect(all.has(key), key).toBe(true);
      expect(bareRoleWords(all.get(key) ?? "").length, key).toBeGreaterThan(0);
    }
  });

  it("uses the names of plan 3.6 for the five roles", () => {
    const labels = { ar, en, fr } as unknown as Record<string, { auth: Record<string, string> }>;
    expect(labels.ar.auth.admin).toBe("مدير النظام");
    expect(labels.ar.auth.platformStaff).toBe("مشرفة المنصة");
    expect(labels.ar.auth.supervisor).toBe("مشرفة الأميرات");
    expect(labels.en.auth.admin).toBe("Super admin");
    expect(labels.en.auth.platformStaff).toBe("Platform staff");
    expect(labels.en.auth.supervisor).toBe("Teachers' supervisor");
    expect(labels.fr.auth.admin).toBe("Super administrateur");
    expect(labels.fr.auth.platformStaff).toBe("Équipe de la plateforme");
    expect(labels.fr.auth.supervisor).toBe("Superviseure des enseignantes");
  });

  it("has the same keys in Arabic, English and French", () => {
    // Plural forms differ by language (Arabic has six): compare the base keys.
    const keys = (dict: unknown) =>
      [...new Set(strings(dict).map(([k]) => k.replace(/_(?:zero|one|two|few|many|other)$/, "")))].sort();
    const arKeys = keys(ar);
    expect(keys(en)).toEqual(arKeys);
    expect(keys(fr)).toEqual(arKeys);
  });

  it("English names the supervisor role in full", () => {
    // "Supervisor" alone as a label was the teachers' supervisor; now both
    // roles exist, the label says which.
    const offenders = strings(en)
      .filter(([, text]) => /^(?:the )?supervisors?$/i.test(text.trim()))
      .map(([key]) => key);
    expect(offenders).toEqual([]);
  });
});
