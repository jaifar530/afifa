// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-017: form that saves the four name parts with `PUT /api/profile/name`.

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { api, userFacingApiError } from "../../lib/api";
import { normalizeUserFromApi } from "../../lib/profileDetails";
import {
  namePartsPayload,
  validateNameParts,
  type NamePartsValues,
} from "../../lib/personName";
import type { User } from "../../types";
import { Button } from "../ui/Button";
import { SUPPORT_CARD_CLEARANCE } from "../support/supportButtonShown";
import {
  NamePartsFields,
  namePartApiError,
  namePartsErrorMessages,
  type NamePartsErrors,
} from "./NamePartsFields";

interface NamePartsFormProps {
  initialValues: NamePartsValues;
  submitLabel: string;
  /** Called with the saved user (already normalized). */
  onSaved: (user: User) => void;
  fullWidthSubmit?: boolean;
  successMessage?: string;
}

export function NamePartsForm({
  initialValues,
  submitLabel,
  onSaved,
  fullWidthSubmit = false,
  successMessage,
}: NamePartsFormProps) {
  const { t } = useTranslation();
  const [values, setValues] = useState<NamePartsValues>(initialValues);
  const [errors, setErrors] = useState<NamePartsErrors>({});
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(false);
  const [saved, setSaved] = useState(false);

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (loading) return;
    setSaved(false);
    const codes = validateNameParts(values);
    const messages = namePartsErrorMessages(codes, t);
    setErrors(messages);
    if (Object.keys(messages).length > 0) return;

    setError(null);
    setLoading(true);
    try {
      const { data } = await api.request<User>({
        method: "put",
        url: "profile/name",
        data: namePartsPayload(values),
      });
      const user = normalizeUserFromApi(data);
      setValues({
        first_name: user.first_name ?? "",
        second_name: user.second_name ?? "",
        third_name: user.third_name ?? "",
        tribe_name: user.tribe_name ?? "",
      });
      if (successMessage) {
        setSaved(true);
        window.setTimeout(() => setSaved(false), 4000);
      }
      onSaved(user);
    } catch (err) {
      const refused = namePartApiError(err);
      if (refused) {
        setErrors(namePartsErrorMessages({ [refused.field]: refused.code }, t));
      } else {
        setError(userFacingApiError(err, "errors.badRequest"));
      }
    } finally {
      setLoading(false);
    }
  }

  return (
    <form onSubmit={(e) => void handleSubmit(e)} className="space-y-5" noValidate>
      <p
        className="rounded-lg border border-[var(--color-border)] bg-[var(--color-bg)] px-3 py-2 text-sm text-[var(--color-text)]"
        data-testid="name-parts-certificate-note"
      >
        {t("nameParts.certificateNote")}
      </p>
      <NamePartsFields values={values} onChange={setValues} errors={errors} />
      {error ? (
        <p className="text-center text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}
      {saved && successMessage ? (
        <p className="text-sm text-[var(--color-primary)]" role="status">
          {successMessage}
        </p>
      ) : null}
      <div className={fullWidthSubmit ? SUPPORT_CARD_CLEARANCE : undefined}>
        <Button type="submit" variant="primary" fullWidth={fullWidthSubmit} loading={loading}>
          {submitLabel}
        </Button>
      </div>
    </form>
  );
}
