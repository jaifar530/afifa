// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-017: the four parts of a person's name (first, second, third, tribe).
// `user.name` is the short name (first + tribe) once the parts are saved; the
// full name joins all four. Validation mirrors backend/src/name_parts.rs.

import type { User } from "../types";

export const NAME_PART_FIELDS = ["first_name", "second_name", "third_name", "tribe_name"] as const;
export type NamePartField = (typeof NAME_PART_FIELDS)[number];
export type NamePartsValues = Record<NamePartField, string>;

export type NamePartErrorCode =
  | "name_part_required"
  | "name_part_too_short"
  | "name_part_too_long"
  | "name_part_invalid";

export const MIN_PART_CHARS = 2;
export const MAX_PART_CHARS = 20;

const TATWEEL = "ـ";

type NameSource = Partial<Pick<User, "name" | NamePartField>> | null | undefined;

export function emptyNameParts(): NamePartsValues {
  return { first_name: "", second_name: "", third_name: "", tribe_name: "" };
}

/** Trims, collapses runs of white space into one space and drops tatweel. */
export function normalizePart(raw: string): string {
  return raw
    .split(/\s+/u)
    .map((w) => w.split(TATWEEL).join(""))
    .filter((w) => w.length > 0)
    .join(" ");
}

/** Combining marks accepted inside a part: Arabic harakat and Latin accents. */
function isNameMark(c: string): boolean {
  const u = c.codePointAt(0) ?? 0;
  return (
    (u >= 0x0300 && u <= 0x036f) ||
    (u >= 0x0610 && u <= 0x061a) ||
    (u >= 0x064b && u <= 0x065f) ||
    u === 0x0670 ||
    (u >= 0x06d6 && u <= 0x06dc) ||
    (u >= 0x06df && u <= 0x06e4) ||
    (u >= 0x06e7 && u <= 0x06e8) ||
    (u >= 0x06ea && u <= 0x06ed)
  );
}

function isNameLetter(c: string): boolean {
  return /^\p{Alphabetic}$/u.test(c) && c !== TATWEEL && !isNameMark(c);
}

function isAllowedChar(c: string): boolean {
  return isNameLetter(c) || isNameMark(c) || c === " " || c === "'" || c === "’" || c === "-";
}

/** Error code for one part, or null when it is accepted. */
export function validatePart(raw: string | null | undefined): NamePartErrorCode | null {
  const part = normalizePart(raw ?? "");
  if (!part) return "name_part_required";
  const chars = Array.from(part);
  if (!isNameLetter(chars[0]!) || !chars.every(isAllowedChar) || part.toLowerCase().includes("http")) {
    return "name_part_invalid";
  }
  if (chars.length < MIN_PART_CHARS) return "name_part_too_short";
  if (chars.length > MAX_PART_CHARS) return "name_part_too_long";
  return null;
}

/** Error codes by field; empty when all four parts are accepted. */
export function validateNameParts(values: NamePartsValues): Partial<Record<NamePartField, NamePartErrorCode>> {
  const errors: Partial<Record<NamePartField, NamePartErrorCode>> = {};
  for (const field of NAME_PART_FIELDS) {
    const code = validatePart(values[field]);
    if (code) errors[field] = code;
  }
  return errors;
}

/** The request body for `PUT /api/profile/name` (normalized parts). */
export function namePartsPayload(values: NamePartsValues): NamePartsValues {
  return {
    first_name: normalizePart(values.first_name),
    second_name: normalizePart(values.second_name),
    third_name: normalizePart(values.third_name),
    tribe_name: normalizePart(values.tribe_name),
  };
}

function storedParts(user: NameSource): string[] | null {
  if (!user) return null;
  const parts = NAME_PART_FIELDS.map((f) => (typeof user[f] === "string" ? user[f]!.trim() : ""));
  return parts.every((p) => p.length > 0) ? parts : null;
}

/** True when the user has all four parts. */
export function hasNameParts(user: NameSource): boolean {
  return storedParts(user) !== null;
}

/** First name + tribe, or the stored name while a part is missing. */
export function shortName(user: NameSource): string {
  const parts = storedParts(user);
  return parts ? `${parts[0]} ${parts[3]}` : (user?.name ?? "");
}

/** All four parts, or the stored name while a part is missing. */
export function fullName(user: NameSource): string {
  const parts = storedParts(user);
  return parts ? parts.join(" ") : (user?.name ?? "");
}

function isArabicOrLatinLetter(c: string): boolean {
  const u = c.codePointAt(0) ?? 0;
  const arabic =
    (u >= 0x0600 && u <= 0x06ff) ||
    (u >= 0x0750 && u <= 0x077f) ||
    (u >= 0x08a0 && u <= 0x08ff) ||
    (u >= 0xfb50 && u <= 0xfdff) ||
    (u >= 0xfe70 && u <= 0xfeff);
  const latin = /^[A-Za-z]$/.test(c) || (u >= 0x00c0 && u <= 0x024f) || (u >= 0x1e00 && u <= 0x1eff);
  return (arabic || latin) && (isNameLetter(c) || isNameMark(c));
}

/**
 * Pre-fill split of a single name (the Google profile name for Google sign-ups):
 * first word → first, last word → tribe, middle words → second and third (one
 * middle word: second; three or more: the first → second, the rest → third).
 * Only words made of Arabic or Latin letters are used. Nothing is saved from this.
 */
export function splitSingleName(name: string | null | undefined): NamePartsValues {
  const words = (name ?? "")
    .split(/\s+/u)
    .map((w) => w.split(TATWEEL).join(""))
    .filter((w) => w.length > 0 && Array.from(w).every(isArabicOrLatinLetter));
  const out = emptyNameParts();
  if (words.length === 0) return out;
  out.first_name = words[0]!;
  if (words.length === 1) return out;
  out.tribe_name = words[words.length - 1]!;
  const middle = words.slice(1, -1);
  if (middle.length >= 1) out.second_name = middle[0]!;
  if (middle.length >= 2) out.third_name = middle.slice(1).join(" ");
  return out;
}

/** Form values: the stored parts, or a split of the stored name when none is stored. */
export function namePartsFromUser(user: NameSource): NamePartsValues {
  if (!user) return emptyNameParts();
  const anyStored = NAME_PART_FIELDS.some((f) => typeof user[f] === "string" && user[f]!.trim());
  if (anyStored) {
    return {
      first_name: user.first_name ?? "",
      second_name: user.second_name ?? "",
      third_name: user.third_name ?? "",
      tribe_name: user.tribe_name ?? "",
    };
  }
  return splitSingleName(user.name);
}

/** True when all four form fields have text (the admin form sends parts only then). */
export function allPartsFilled(values: NamePartsValues): boolean {
  return NAME_PART_FIELDS.every((f) => normalizePart(values[f]).length > 0);
}

/** True when at least one form field has text. */
export function anyPartFilled(values: NamePartsValues): boolean {
  return NAME_PART_FIELDS.some((f) => normalizePart(values[f]).length > 0);
}
