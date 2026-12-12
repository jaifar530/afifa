// SPDX-License-Identifier: AGPL-3.0-or-later

/**
 * AF-020: the profile rules of this deployment, mirrored from the backend
 * (`backend/src/profile_policy.rs`, which is the authority). To widen later
 * (more countries, universities or languages), edit both files.
 * The only rule an admin can switch at run time is `male_registration_open`
 * (`/admin/settings`, exposed in `GET /api/config`).
 */

/** The only country offered; shown read-only. */
export const PROFILE_COUNTRY = "OM";

/**
 * Phone rule per allowed country: dial code, a clearly fake example for the
 * placeholder, the number of local digits and the pattern they must match.
 * The form's prefix, placeholder, length and validation all read this entry,
 * so a country added later brings its own example and rule.
 */
export interface PhoneRule {
  dialCode: string;
  /** Fake example number shown as the placeholder. */
  example: string;
  digits: number;
  pattern: RegExp;
}

export const PHONE_RULES: Record<string, PhoneRule> = {
  // Oman mobile: 8 digits starting with 7 or 9.
  OM: { dialCode: "+968", example: "91234567", digits: 8, pattern: /^[79]\d{7}$/ },
};

/** The phone rule for a country (the profile country by default). */
export function phoneRule(country: string = PROFILE_COUNTRY): PhoneRule {
  return PHONE_RULES[country] ?? PHONE_RULES[PROFILE_COUNTRY]!;
}

/** Fixed phone prefix; the user types the local digits. */
export const PHONE_DIAL_CODE = phoneRule().dialCode;

/** Spoken languages offered (ISO 639): Arabic, English, Swahili, Balochi. */
export const OFFERED_LANGUAGE_CODES = ["ar", "en", "sw", "bal"] as const;

export type OfferedLanguageCode = (typeof OFFERED_LANGUAGE_CODES)[number];

/** Codes from before AF-020: still labelled where stored values are shown. */
export const LEGACY_LANGUAGE_CODES = ["fr", "id", "ru"] as const;

/** University codes; labels are `profile.universities.<code>`. */
export const UNIVERSITY_CODES = ["a_sharqiyah"] as const;

export type UniversityCode = (typeof UNIVERSITY_CODES)[number];

export const DEFAULT_UNIVERSITY: UniversityCode = "a_sharqiyah";

export function isOfferedLanguage(code: string): code is OfferedLanguageCode {
  return (OFFERED_LANGUAGE_CODES as readonly string[]).includes(code);
}

export function isUniversityCode(code: string | null | undefined): code is UniversityCode {
  return typeof code === "string" && (UNIVERSITY_CODES as readonly string[]).includes(code);
}

/** 8 digits starting with 7 or 9 (Oman mobile ranges). */
export function isValidOmanLocalPhone(local: string): boolean {
  return phoneRule("OM").pattern.test(local);
}

/** Digits only, at most 8: what the local phone field keeps of the typed text. */
export function cleanOmanLocalPhone(raw: string): string {
  return raw.replace(/\D/g, "").slice(0, phoneRule("OM").digits);
}

/**
 * The 8 local digits of a stored Omani mobile number, or "" for anything else
 * (a stored non-Omani phone is not shown: the user enters an Omani one).
 */
export function omanLocalPhone(stored: string | null | undefined): string {
  const compact = (stored ?? "").replace(/[\s-]/g, "");
  const match = /^(?:\+968|00968)([79]\d{7})$/.exec(compact);
  return match ? match[1] : "";
}

/** How the gender appears on the profile forms. */
export type GenderMode = "choice" | "fixedFemale" | "fixedMale";

/**
 * - Admins, or the switch on: the male/female choice.
 * - Switch off and the account already has `male`: shown read-only, sent unchanged.
 * - Otherwise: fixed to female, with the "female students only" note.
 * While the config is loading (`maleRegistrationOpen` null) the switch counts as off.
 */
export function genderModeFor(
  user: { role: string; gender: string | null } | null,
  maleRegistrationOpen: boolean | null,
): GenderMode {
  if (user?.role === "admin" || maleRegistrationOpen === true) return "choice";
  if (user?.gender === "male") return "fixedMale";
  return "fixedFemale";
}
