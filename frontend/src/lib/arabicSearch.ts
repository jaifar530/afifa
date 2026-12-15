// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042: search over Arabic text that may carry diacritics.
// Titles carry tashkeel («المُقرَّر»), so a plain search for «المقرر» would
// find nothing. Both the text and the query go through `normalizeArabic`.

/** Tashkeel, Quranic marks, superscript alef and tatweel. */
const MARKS = /[ؐ-ًؚ-ٰٟۖ-ۭـ]/g;

const LETTERS: Record<string, string> = {
  "أ": "ا",
  "إ": "ا",
  "آ": "ا",
  "ٱ": "ا",
  "ى": "ي",
  "ة": "ه",
  "ؤ": "و",
  "ئ": "ي",
  "ء": "",
};

/**
 * Lower-case Latin, drop tashkeel and tatweel, unify أ إ آ ٱ to ا, ى to ي,
 * ة to ه, ؤ to و, ئ to ي, drop a lone ء, Arabic-Indic and Persian digits to
 * Latin, and collapse spaces and punctuation to single spaces.
 */
export function normalizeArabic(text: string): string {
  return text
    .toLowerCase()
    .replace(MARKS, "")
    .replace(/[أإآٱىةؤئء]/g, (c) => LETTERS[c] ?? c)
    .replace(/[٠-٩]/g, (d) => String(d.charCodeAt(0) - 0x0660))
    .replace(/[۰-۹]/g, (d) => String(d.charCodeAt(0) - 0x06f0))
    .replace(/[«»"'“”،,.:;!?؟()[\]{}\-_/\\|·]+/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

/** Every word of the query appears (as a substring) somewhere in the haystack. */
export function matchesQuery(haystack: string, query: string): boolean {
  const q = normalizeArabic(query);
  if (!q) return true;
  const h = normalizeArabic(haystack);
  return q.split(" ").every((word) => h.includes(word));
}
