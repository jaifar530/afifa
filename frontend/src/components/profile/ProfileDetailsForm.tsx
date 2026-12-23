// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useEffect, useMemo, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { getCountryName } from "../../data/countries";
import { SPOKEN_LANGUAGE_CODES } from "../../data/languages";
import {
  DEFAULT_UNIVERSITY,
  PHONE_DIAL_CODE,
  phoneRule,
  cleanOmanLocalPhone,
  genderModeFor,
  type GenderMode,
} from "../../data/profilePolicy";
import {
  groupByKind,
  institutionLabel,
  kindGroupKey,
  usePublicInstitutions,
  type Institution,
} from "../../data/institutions";
import { usePublicConfig } from "../../lib/publicConfig";
import { QIRAAT_OPTIONS, QIRAAT_VISIBLE_COUNT } from "../../data/qiraat";
import { cn } from "@/lib/utils";
import { intlLocaleForAppLanguage } from "../../lib/intlLocale";
import { isTeachingRole } from "../../lib/roleLabels";
import type { User } from "../../types";
import {
  birthYearOptions,
  effectiveGender,
  mustNameQiraat,
  profileDetailsFromUser,
  profileDetailsPayload,
  toggleProfileListItem,
  type ProfileDetailsValues,
  validateProfileDetails,
} from "../../lib/profileDetails";

interface ProfileDetailsFormProps {
  user: User;
  fieldErrors: Record<string, string>;
  values: ProfileDetailsValues;
  onChange: (values: ProfileDetailsValues) => void;
}

function hasCollapsedQiraatSelection(selected: readonly string[]): boolean {
  const collapsed = new Set<string>(
    QIRAAT_OPTIONS.slice(QIRAAT_VISIBLE_COUNT).map((q) => q.slug),
  );
  return selected.some((slug) => collapsed.has(slug));
}

export function ProfileDetailsForm({
  user,
  fieldErrors,
  values,
  onChange,
}: ProfileDetailsFormProps) {
  const { t, i18n } = useTranslation();
  const locale = intlLocaleForAppLanguage(i18n.language);
  const isTeacher = isTeachingRole(user.role);
  const genderMode = useGenderMode(user);
  const shownGender = effectiveGender(values, genderMode);
  const university = useUniversityOptions(user);
  const years = useMemo(() => birthYearOptions(), []);
  const [qiraatExpanded, setQiraatExpanded] = useState(() =>
    hasCollapsedQiraatSelection(values.qiraatTaught),
  );

  const countryLabel = useMemo(() => getCountryName(values.country, locale), [values.country, locale]);
  const visibleQiraat = useMemo(
    () =>
      qiraatExpanded ? QIRAAT_OPTIONS : QIRAAT_OPTIONS.slice(0, QIRAAT_VISIBLE_COUNT),
    [qiraatExpanded],
  );
  const hiddenQiraatCount = QIRAAT_OPTIONS.length - QIRAAT_VISIBLE_COUNT;

  function patch(partial: Partial<ProfileDetailsValues>) {
    onChange({ ...values, ...partial });
  }

  return (
    <div className="space-y-5">
      <fieldset data-testid="profile-gender" data-gender-mode={genderMode}>
        <legend className="mb-2 block text-sm font-medium text-[var(--color-text)]">
          {t("profile.gender")}
        </legend>
        {genderMode === "choice" ? (
          <div className="flex flex-wrap gap-2">
            {(["male", "female"] as const).map((g) => (
              <button
                key={g}
                type="button"
                aria-pressed={values.gender === g}
                onClick={() => patch({ gender: g })}
                className={cn(
                  "rounded-full border px-4 py-2 text-sm font-medium transition",
                  values.gender === g
                    ? "border-[var(--color-primary)] bg-[var(--color-primary)] text-white"
                    : "border-gray-200 bg-white text-[var(--color-text)] hover:border-[var(--color-primary)]/40",
                )}
              >
                {t(g === "male" ? "profile.male" : "profile.female")}
              </button>
            ))}
          </div>
        ) : (
          <div
            className="inline-flex rounded-full border border-gray-200 bg-gray-50 px-4 py-2 text-sm font-medium text-[var(--color-text)]"
            data-testid="profile-gender-fixed"
          >
            {t(shownGender === "male" ? "profile.male" : "profile.female")}
          </div>
        )}
        {genderMode === "fixedFemale" ? (
          <p className="mt-1 text-sm text-[var(--color-text-muted)]" data-testid="profile-female-only-note">
            {t("profile.oman.femaleOnlyNote")}
          </p>
        ) : null}
        {fieldErrors.gender ? <p className="mt-1 text-sm text-red-600">{fieldErrors.gender}</p> : null}
      </fieldset>

      <div>
        <label htmlFor="profile-birth-year" className="mb-1 block text-sm font-medium text-[var(--color-text)]">
          {t("profile.dateOfBirth")}
        </label>
        <select
          id="profile-birth-year"
          value={values.birthYear ?? ""}
          onChange={(e) => {
            const raw = e.target.value;
            patch({ birthYear: raw ? Number(raw) : null });
          }}
          className="w-full rounded-xl border border-gray-200 bg-white px-3 py-2.5 text-sm text-[var(--color-text)]"
        >
          <option value="">{t("profile.demographics.select_placeholder")}</option>
          {years.map((y) => (
            <option key={y} value={y}>
              {y}
            </option>
          ))}
        </select>
        {fieldErrors.birthYear ? (
          <p className="mt-1 text-sm text-red-600">{fieldErrors.birthYear}</p>
        ) : null}
      </div>

      <div>
        <label htmlFor="profile-country" className="mb-1 block text-sm font-medium text-[var(--color-text)]">
          {t("profile.country")}
        </label>
        <input
          id="profile-country"
          type="text"
          readOnly
          aria-readonly="true"
          value={countryLabel}
          className="w-full rounded-xl border border-gray-200 bg-gray-50 px-3 py-2.5 text-sm text-[var(--color-text)]"
        />
        {fieldErrors.country ? <p className="mt-1 text-sm text-red-600">{fieldErrors.country}</p> : null}
      </div>

      <div>
        <label htmlFor="profile-phone" className="mb-1 block text-sm font-medium text-[var(--color-text)]">
          {t("profile.phone")}
        </label>
        <div className="flex gap-2" dir="ltr">
          <div
            className="flex shrink-0 items-center rounded-xl border border-gray-200 bg-gray-50 px-3 py-2.5 text-sm font-medium text-[var(--color-text)]"
            aria-hidden
          >
            {PHONE_DIAL_CODE}
          </div>
          <input
            id="profile-phone"
            name="phone"
            type="tel"
            inputMode="numeric"
            autoComplete="tel-national"
            maxLength={phoneRule().digits}
            value={values.phoneLocal}
            onChange={(e) => patch({ phoneLocal: cleanOmanLocalPhone(e.target.value) })}
            placeholder={phoneRule().example}
            className="min-w-0 flex-1 rounded-xl border border-gray-200 bg-white px-3 py-2.5 text-start text-sm text-[var(--color-text)]"
          />
        </div>
        {fieldErrors.phone ? <p className="mt-1 text-sm text-red-600">{fieldErrors.phone}</p> : null}
      </div>

      <fieldset>
        <legend className="mb-2 block text-sm font-medium text-[var(--color-text)]">
          {t("profile.languages")}{" "}
          <span className="font-normal text-[var(--color-text-muted)]">{t("profile.oman.optional")}</span>
        </legend>
        <div className="flex flex-wrap gap-2">
          {SPOKEN_LANGUAGE_CODES.map((code) => {
            const selected = values.spokenLanguages.includes(code);
            return (
              <button
                key={code}
                type="button"
                aria-pressed={selected}
                onClick={() =>
                  patch({
                    spokenLanguages: toggleProfileListItem(values.spokenLanguages, code),
                  })
                }
                className={cn(
                  "rounded-full border px-3 py-1.5 text-sm font-medium transition",
                  selected
                    ? "border-[var(--color-primary)] bg-[var(--color-primary)] text-white"
                    : "border-gray-200 bg-white text-[var(--color-text)]",
                )}
              >
                {t(`profile.lang.${code}`)}
              </button>
            );
          })}
        </div>
        {fieldErrors.languages ? (
          <p className="mt-1 text-sm text-red-600">{fieldErrors.languages}</p>
        ) : null}
      </fieldset>

      <UniversityField
        options={university}
        value={values.universityCode}
        error={fieldErrors.university}
        onChange={(code) => patch({ universityCode: code })}
      />

      {isTeacher ? (
        <fieldset>
          <legend className="mb-2 block text-sm font-medium text-[var(--color-text)]">
            {t("profile.qiraat.title")}
            {mustNameQiraat(user) ? null : (
              <>
                {" "}
                <span className="font-normal text-[var(--color-text-muted)]">{t("profile.oman.optional")}</span>
              </>
            )}
          </legend>
          <div className="flex flex-wrap gap-2 rounded-xl border border-gray-100 p-3">
            {visibleQiraat.map(({ slug, ar }) => {
              const selected = values.qiraatTaught.includes(slug);
              return (
                <button
                  key={slug}
                  type="button"
                  onClick={() =>
                    patch({
                      qiraatTaught: toggleProfileListItem(values.qiraatTaught, slug),
                    })
                  }
                  className={cn(
                    "rounded-full border px-3 py-1.5 text-sm font-medium transition",
                    selected
                      ? "border-primary bg-primary text-white"
                      : "border-gray-200 bg-white text-[#6B7280]",
                  )}
                >
                  {ar}
                </button>
              );
            })}
          </div>
          {hiddenQiraatCount > 0 ? (
            <button
              type="button"
              onClick={() => setQiraatExpanded((open) => !open)}
              className="mt-2 text-sm font-medium text-primary hover:underline"
            >
              {qiraatExpanded
                ? t("profile.qiraat.showLess")
                : t("profile.qiraat.showMore", { count: hiddenQiraatCount })}
            </button>
          ) : null}
          {fieldErrors.qiraat ? (
            <p className="mt-1 text-sm text-red-600">{fieldErrors.qiraat}</p>
          ) : null}
        </fieldset>
      ) : null}
    </div>
  );
}

/** AF-023: the institutions offered to this user, or why there is no list. */
export interface UniversityOptions {
  /** `fallback`: the list could not be loaded (AF-020's read-only default). */
  status: "loading" | "ready" | "fallback";
  /** When ready: the enabled ones plus the user's own stored one. */
  offered: Institution[];
}

/**
 * The enabled institutions, plus the user's stored one: the public list
 * includes it when disabled; when it is missing (removed), it is added with an
 * empty name so it is labelled by the old locale key, then by its code.
 */
export function offeredInstitutions(list: readonly Institution[], stored: string | null): Institution[] {
  const offered = [...list];
  if (stored && !offered.some((i) => i.code === stored)) {
    offered.push({ code: stored, name_ar: "", name_en: null, kind: "university", enabled: false });
  }
  return offered;
}

export function useUniversityOptions(user: User | null): UniversityOptions {
  const stored = user?.university_code?.trim() || null;
  const query = usePublicInstitutions(stored, Boolean(user));
  if (query.data) {
    const offered = offeredInstitutions(query.data, stored);
    if (offered.length > 0) return { status: "ready", offered };
    return { status: "fallback", offered: [] };
  }
  if (query.isError) return { status: "fallback", offered: [] };
  return { status: "loading", offered: [] };
}

function UniversityField({
  options,
  value,
  error,
  onChange,
}: {
  options: UniversityOptions;
  value: string;
  error?: string;
  onChange: (code: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const label = (inst: Institution) =>
    inst.name_ar
      ? institutionLabel(inst, i18n.language)
      : t(`profile.universities.${inst.code}`, { defaultValue: inst.code });
  const allUniversities = options.offered.every((i) => i.kind === "university");
  const fieldLabel = allUniversities ? t("profile.oman.university") : t("institutions.form.label");
  const readOnlyClass =
    "w-full rounded-xl border border-gray-200 bg-gray-50 px-3 py-2.5 text-sm text-[var(--color-text)]";

  let control: ReactNode;
  if (options.status === "ready" && options.offered.length > 1) {
    control = (
      <select
        id="profile-university"
        value={value}
        onChange={(e) => onChange(e.target.value)}
        aria-invalid={error ? true : undefined}
        className="w-full rounded-xl border border-gray-200 bg-white px-3 py-2.5 text-sm text-[var(--color-text)]"
      >
        {value === "" ? (
          <option value="" disabled>
            {t("institutions.form.placeholder")}
          </option>
        ) : null}
        {groupByKind(options.offered).map((group) => (
          <optgroup key={group.kind} label={t(kindGroupKey(group.kind))}>
            {group.items.map((inst) => (
              <option key={inst.code} value={inst.code}>
                {label(inst)}
              </option>
            ))}
          </optgroup>
        ))}
      </select>
    );
  } else {
    let shown: string;
    if (options.status === "loading") {
      shown = t("institutions.form.loading");
    } else if (options.status === "ready") {
      shown = label(options.offered[0]!);
    } else {
      const code = value || DEFAULT_UNIVERSITY;
      shown = t(`profile.universities.${code}`, { defaultValue: code });
    }
    control = (
      <input
        id="profile-university"
        type="text"
        readOnly
        aria-readonly="true"
        aria-busy={options.status === "loading" ? true : undefined}
        value={shown}
        className={readOnlyClass}
      />
    );
  }

  return (
    <div data-testid="profile-university" data-university-status={options.status}>
      <label htmlFor="profile-university" className="mb-1 block text-sm font-medium text-[var(--color-text)]">
        {fieldLabel}
      </label>
      {control}
      {error ? <p className="mt-1 text-sm text-red-600">{error}</p> : null}
      <p className="mt-1 text-sm text-[var(--color-text-muted)]" data-testid="profile-university-notice">
        {t("profile.oman.universityNotice")}
      </p>
    </div>
  );
}

/** Hook: profile details state synced from the auth user. */
export function useProfileDetailsState(user: User | null) {
  const [values, setValues] = useState<ProfileDetailsValues>(() => profileDetailsFromUser(user));
  const userId = user?.id ?? null;

  useEffect(() => {
    setValues(profileDetailsFromUser(user));
    // Re-hydrate when the signed-in user identity changes — not on every user object reference.
    // eslint-disable-next-line react-hooks/exhaustive-deps -- intentional: only reset on user id change
  }, [userId]);

  return [values, setValues] as const;
}

/** AF-020: how the gender appears for this user (admin switch from `/api/config`). */
export function useGenderMode(user: User | null): GenderMode {
  const config = usePublicConfig();
  return genderModeFor(user, config ? config.male_registration_open : null);
}

export function useProfileDetailsValidation(user: User | null, values: ProfileDetailsValues) {
  const { t } = useTranslation();
  const isTeacher = isTeachingRole(user?.role);
  const genderMode = useGenderMode(user);
  const university = useUniversityOptions(user);
  // AF-023: null when the list could not be loaded (AF-020's default is sent).
  const offeredCodes = university.status === "ready" ? university.offered.map((i) => i.code) : null;
  /** False while the institutions list loads: saving waits (no silent default). */
  const ready = university.status !== "loading";

  function validate(): Record<string, string> {
    if (!user) return { form: t("profile.errRequired") };
    if (!ready) return { form: t("institutions.form.loading") };
    return validateProfileDetails(values, mustNameQiraat(user), t, genderMode, offeredCodes);
  }

  /** The `PUT /api/profile` body (gender as the mode fixes it, Oman, offered languages only). */
  function payload() {
    return profileDetailsPayload(values, isTeacher ?? false, genderMode, offeredCodes);
  }

  return { validate, payload, isTeacher: Boolean(isTeacher), genderMode, ready };
}
