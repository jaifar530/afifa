// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import type { User, UserPublic } from "../types";
import type { QiraatSlug } from "../data/qiraat";
import type { SpokenLanguageCode } from "../data/languages";
import {
  DEFAULT_UNIVERSITY,
  PHONE_DIAL_CODE,
  PROFILE_COUNTRY,
  isOfferedLanguage,
  isValidOmanLocalPhone,
  omanLocalPhone,
  type GenderMode,
} from "../data/profilePolicy";

export type ProfileGender = "male" | "female";

export interface ProfileDetailsValues {
  gender: ProfileGender | "";
  birthYear: number | null;
  /** AF-020: always Oman (shown read-only). */
  country: string;
  /** AF-020: the 8 local digits; +968 is fixed. */
  phoneLocal: string;
  spokenLanguages: SpokenLanguageCode[];
  qiraatTaught: QiraatSlug[];
  /** AF-023: an institution code ("" when none is stored or chosen yet). */
  universityCode: string;
}

/** Shared year list for profile completion + optional demographics. */
export function birthYearOptions(): number[] {
  const current = new Date().getFullYear();
  const max = current - 5;
  const min = 1930;
  const years: number[] = [];
  for (let y = max; y >= min; y -= 1) years.push(y);
  return years;
}

export function toggleProfileListItem<T extends string>(list: T[], item: T): T[] {
  return list.includes(item) ? list.filter((x) => x !== item) : [...list, item];
}

/** AF-020: an Omani mobile number (+968 and 8 digits from 7 or 9). */
export function validateProfilePhone(local: string): boolean {
  return isValidOmanLocalPhone(local);
}

function birthYearFromUser(user: User | null): number | null {
  if (typeof user?.birth_year === "number") return user.birth_year;
  const fromDob = user?.date_of_birth?.slice(0, 4);
  if (fromDob && /^\d{4}$/.test(fromDob)) {
    const y = Number(fromDob);
    return Number.isFinite(y) ? y : null;
  }
  return null;
}

/**
 * Form values from the stored profile. AF-020: the country is Oman; a stored
 * phone that is not an Omani mobile number leaves the field empty; spoken
 * languages outside the offered list (older `fr`, `id`, `ru`) are left out, so
 * saving drops them.
 */
export function profileDetailsFromUser(user: User | null): ProfileDetailsValues {
  return {
    gender: user?.gender === "male" || user?.gender === "female" ? user.gender : "",
    birthYear: birthYearFromUser(user),
    country: PROFILE_COUNTRY,
    phoneLocal: omanLocalPhone(user?.phone),
    spokenLanguages: (user?.spoken_languages ?? []).filter(isOfferedLanguage),
    qiraatTaught: (user?.qiraat_taught ?? []) as QiraatSlug[],
    universityCode: user?.university_code?.trim() || "",
  };
}

export function normalizeUserFromApi(data: User): User {
  const countryCode =
    (typeof data.country_code === "string" && data.country_code.trim()) ||
    (typeof data.country === "string" && data.country.trim()) ||
    null;
  return {
    ...data,
    profile_completion_pending: Boolean(data.profile_completion_pending),
    gender: data.gender === "male" || data.gender === "female" ? data.gender : null,
    date_of_birth: data.date_of_birth ?? null,
    country: data.country ?? null,
    birth_year: typeof data.birth_year === "number" ? data.birth_year : null,
    country_code: countryCode ? countryCode.toUpperCase() : null,
    phone: data.phone ?? null,
    spoken_languages: data.spoken_languages ?? [],
    qiraat_taught: data.qiraat_taught ?? [],
    email_verified: Boolean(data.email_verified),
    preferred_language: data.preferred_language ?? "ar",
    has_password: data.has_password !== false,
    timezone: typeof data.timezone === "string" && data.timezone.trim() ? data.timezone.trim() : null,
    university_code: textOrNull(data.university_code),
    first_name: textOrNull(data.first_name),
    second_name: textOrNull(data.second_name),
    third_name: textOrNull(data.third_name),
    tribe_name: textOrNull(data.tribe_name),
    full_name: typeof data.full_name === "string" && data.full_name.trim() ? data.full_name : data.name,
    // Older servers do not send the flag: never gate on its absence.
    name_parts_pending: data.name_parts_pending === true,
    // AF-024: same rule for the university e-mail step.
    university_email_required: data.university_email_required === true,
  };
}

function textOrNull(value: unknown): string | null {
  return typeof value === "string" && value.trim() ? value : null;
}

export function normalizeUserPublic(data: UserPublic): UserPublic {
  return {
    ...normalizeUserFromApi(data),
    created_at: data.created_at,
  };
}

/** The gender sent: fixed by the mode, or the user's choice. */
export function effectiveGender(values: ProfileDetailsValues, mode: GenderMode): ProfileGender | "" {
  if (mode === "fixedFemale") return "female";
  if (mode === "fixedMale") return "male";
  return values.gender;
}

/**
 * AF-023: the institution code sent.
 * - `offered` null (the list could not be loaded): the stored code, else AF-020's default;
 * - the chosen code when there is one;
 * - otherwise the only offered one, or "" (several offered: the user must choose).
 */
export function universityToSend(chosen: string, offered: readonly string[] | null): string {
  if (offered === null) return chosen || DEFAULT_UNIVERSITY;
  if (chosen) return chosen;
  return offered.length === 1 ? offered[0]! : "";
}

/**
 * AF-065: is an empty «القراءات» refused (server `user_response::qiraat_required`)?
 * For a مشرفة المنصة the field is shown, and optional until she teaches a group.
 */
export function mustNameQiraat(user: Pick<User, "role" | "qiraat_required"> | null | undefined): boolean {
  if (user?.role === "platform_staff") return user.qiraat_required === true;
  return user?.role === "teacher" || user?.role === "supervisor";
}

export function validateProfileDetails(
  values: ProfileDetailsValues,
  qiraatRequired: boolean,
  t: (key: string) => string,
  genderMode: GenderMode = "fixedFemale",
  offeredUniversities: readonly string[] | null = null,
): Record<string, string> {
  const next: Record<string, string> = {};
  const allowedYears = new Set(birthYearOptions());

  if (!effectiveGender(values, genderMode)) next.gender = t("profile.errRequired");
  if (values.birthYear == null) {
    next.birthYear = t("profile.errRequired");
  } else if (!allowedYears.has(values.birthYear)) {
    next.birthYear = t("profile.errDob");
  }
  if (!values.phoneLocal) {
    next.phone = t("profile.errRequired");
  } else if (!validateProfilePhone(values.phoneLocal)) {
    next.phone = t("profile.oman.errPhone");
  }
  // AF-020: spoken languages are optional.
  if (qiraatRequired && values.qiraatTaught.length === 0) next.qiraat = t("profile.errQiraat");
  // AF-023: several institutions offered and none chosen.
  if (!universityToSend(values.universityCode, offeredUniversities)) {
    next.university = t("institutions.form.errRequired");
  }

  return next;
}

export function profileDetailsPayload(
  values: ProfileDetailsValues,
  isTeacher: boolean,
  genderMode: GenderMode = "fixedFemale",
  offeredUniversities: readonly string[] | null = null,
) {
  const year = values.birthYear;
  return {
    gender: effectiveGender(values, genderMode),
    birth_year: year,
    // Back-compat: older servers still require date_of_birth (year-only as Jan 1).
    ...(year != null ? { date_of_birth: `${year}-01-01` } : {}),
    country: PROFILE_COUNTRY,
    phone: `${PHONE_DIAL_CODE}${values.phoneLocal}`,
    spoken_languages: values.spokenLanguages.filter(isOfferedLanguage),
    qiraat_taught: isTeacher ? values.qiraatTaught : [],
    university_code: universityToSend(values.universityCode, offeredUniversities),
  };
}
