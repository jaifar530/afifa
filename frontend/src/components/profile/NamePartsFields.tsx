// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-017: the four name parts (first, second, third, tribe) with their errors
// and a preview of the short and full name. Used on /profile/name, the
// profile page and the admin user form.

import axios from "axios";
import { useTranslation } from "react-i18next";
import { Input } from "../ui/Input";
import {
  NAME_PART_FIELDS,
  normalizePart,
  type NamePartErrorCode,
  type NamePartField,
  type NamePartsValues,
} from "../../lib/personName";

export type NamePartsErrors = Partial<Record<NamePartField, string>>;

const LABEL_KEYS: Record<NamePartField, string> = {
  first_name: "nameParts.first",
  second_name: "nameParts.second",
  third_name: "nameParts.third",
  tribe_name: "nameParts.tribe",
};

const ERROR_KEYS: Record<NamePartErrorCode, string> = {
  name_part_required: "nameParts.errRequired",
  name_part_too_short: "nameParts.errTooShort",
  name_part_too_long: "nameParts.errTooLong",
  name_part_invalid: "nameParts.errInvalid",
};

/** Translated messages for error codes by field. */
export function namePartsErrorMessages(
  codes: Partial<Record<NamePartField, NamePartErrorCode>>,
  t: (key: string) => string,
): NamePartsErrors {
  const out: NamePartsErrors = {};
  for (const field of NAME_PART_FIELDS) {
    const code = codes[field];
    if (code) out[field] = t(ERROR_KEYS[code]);
  }
  return out;
}

/** `{error, field}` from a refused `PUT /api/profile/name` (or admin update), if any. */
export function namePartApiError(
  err: unknown,
): { field: NamePartField; code: NamePartErrorCode } | null {
  if (!axios.isAxiosError(err)) return null;
  const data = err.response?.data as { error?: unknown; field?: unknown } | undefined;
  const field = data?.field;
  const code = data?.error;
  if (
    typeof field === "string" &&
    (NAME_PART_FIELDS as readonly string[]).includes(field) &&
    typeof code === "string" &&
    code in ERROR_KEYS
  ) {
    return { field: field as NamePartField, code: code as NamePartErrorCode };
  }
  return null;
}

interface NamePartsFieldsProps {
  values: NamePartsValues;
  onChange: (values: NamePartsValues) => void;
  errors?: NamePartsErrors;
  idPrefix?: string;
  disabled?: boolean;
  /** Show the short and full name under the fields. */
  showPreview?: boolean;
}

export function NamePartsFields({
  values,
  onChange,
  errors = {},
  idPrefix = "name-part",
  disabled = false,
  showPreview = true,
}: NamePartsFieldsProps) {
  const { t } = useTranslation();
  const parts = NAME_PART_FIELDS.map((f) => normalizePart(values[f]));
  const complete = parts.every((p) => p.length > 0);

  return (
    <div className="space-y-3">
      <p className="text-start text-xs text-[var(--color-text-muted)]">{t("nameParts.arabicHint")}</p>
      <div className="grid grid-cols-1 gap-4 sm:grid-cols-2">
        {NAME_PART_FIELDS.map((field) => (
          <Input
            key={field}
            id={`${idPrefix}-${field}`}
            name={field}
            label={t(LABEL_KEYS[field])}
            value={values[field]}
            onChange={(e) => onChange({ ...values, [field]: e.target.value })}
            error={errors[field]}
            disabled={disabled}
            maxLength={40}
            autoComplete="off"
            dir="auto"
          />
        ))}
      </div>
      {showPreview && complete ? (
        <dl className="grid grid-cols-1 gap-1 rounded-xl bg-[var(--color-bg)] p-3 text-sm sm:grid-cols-2">
          <div>
            <dt className="text-xs text-[var(--color-text-muted)]">{t("nameParts.shortLabel")}</dt>
            <dd className="font-medium text-[var(--color-text)]" data-testid="name-parts-short">
              {`${parts[0]} ${parts[3]}`}
            </dd>
          </div>
          <div>
            <dt className="text-xs text-[var(--color-text-muted)]">{t("nameParts.fullLabel")}</dt>
            <dd className="font-medium text-[var(--color-text)]" data-testid="name-parts-full">
              {parts.join(" ")}
            </dd>
          </div>
        </dl>
      ) : null}
    </div>
  );
}
