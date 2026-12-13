// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase A: a student's university e-mail on the admin's user page:
// the address, its state, and «تأكيد يدوي» (the admin confirms by hand when a
// code cannot reach her; the server writes an audit row). Fix pass 1
// (finding 4): the admin can also change her institution (audited).

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { PageCard } from "../layout/PageCard";
import { Badge } from "../ui/Badge";
import { Button } from "../ui/Button";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { can } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";
import {
  universityEmailErrorKey,
  useAdminSetInstitution,
  useAdminVerifyUniversityEmail,
} from "../../data/universityEmail";
import { institutionLabel, useAdminInstitutions } from "../../data/institutions";
import type { UniversityEmailAdminView } from "../../types";

/** The admin's institution control (only rendered with the permission). */
function InstitutionChange({
  userId,
  current,
  onChanged,
}: {
  userId: string;
  current: string | null;
  onChanged: () => void;
}) {
  const { t, i18n } = useTranslation();
  const institutions = useAdminInstitutions();
  const [code, setCode] = useState(current ?? "");
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const save = useAdminSetInstitution(userId, {
    onSuccess: () => {
      setMessage({ kind: "ok", text: t("users.universityEmail.institution.saved") });
      onChanged();
    },
    onError: (m) => setMessage({ kind: "error", text: m }),
  });
  const list = institutions.data ?? [];
  const currentRow = list.find((i) => i.code === current);
  const currentName = currentRow
    ? institutionLabel(currentRow, i18n.language)
    : current ?? t("users.universityEmail.institution.none");

  return (
    <div className="mt-4 space-y-3 border-t border-gray-100 pt-4" data-testid="institution-change">
      <p className="text-sm text-[var(--color-text)]">
        {t("users.universityEmail.institution.current", { name: currentName })}
      </p>
      <div>
        <label htmlFor="admin-institution" className="mb-1 block text-sm font-medium text-[var(--color-text)]">
          {t("users.universityEmail.institution.change")}
        </label>
        <select
          id="admin-institution"
          value={code}
          onChange={(e) => {
            setMessage(null);
            setCode(e.target.value);
          }}
          className="w-full min-w-0 rounded-xl border border-gray-200 bg-white px-3 py-2.5 text-sm"
        >
          {current ? null : <option value="">{t("users.universityEmail.institution.none")}</option>}
          {list.map((i) => (
            <option key={i.code} value={i.code}>
              {institutionLabel(i, i18n.language)}
            </option>
          ))}
        </select>
        <p className="mt-1 text-xs text-[var(--color-text-muted)]">{t("users.universityEmail.institution.hint")}</p>
      </div>
      <Button
        type="button"
        size="sm"
        variant="secondary"
        loading={save.isPending}
        disabled={!code || code === current}
        onClick={() => save.mutate(code)}
        data-testid="institution-change-save"
      >
        {t("users.universityEmail.institution.save")}
      </Button>
      {message ? (
        <p
          className={message.kind === "ok" ? "text-sm text-[var(--color-primary)]" : "text-sm text-red-600"}
          role={message.kind === "ok" ? "status" : "alert"}
        >
          {message.text}
        </p>
      ) : null}
    </div>
  );
}

export function UniversityEmailCard({
  userId,
  status,
  universityCode = null,
  onChanged,
}: {
  userId: string;
  status: UniversityEmailAdminView;
  /** The student's institution code, for the admin's institution control. */
  universityCode?: string | null;
  onChanged: () => void;
}) {
  const { t } = useTranslation();
  const { mediumTime } = useLocaleDate();
  const me = useAuthStore((s) => s.user);
  const [confirming, setConfirming] = useState(false);
  const [email, setEmail] = useState(status.email ?? "");
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const verify = useAdminVerifyUniversityEmail(userId, {
    onSuccess: () => {
      setConfirming(false);
      setMessage({ kind: "ok", text: t("users.universityEmail.manualDone") });
      onChanged();
    },
    onError: (_m, err) => setMessage({ kind: "error", text: t(universityEmailErrorKey(err)) }),
  });

  const verified = !!status.verified_at;
  const mayVerify = !verified && can(me, "university_email_verify_manual");
  const mayChangeInstitution = can(me, "university_email_verify_manual");
  const state = verified ? (
    <Badge variant="green">
      {status.verified_by
        ? t("users.universityEmail.verifiedManually", { name: status.verified_by_name ?? "" })
        : t("users.universityEmail.verified")}
    </Badge>
  ) : status.required ? (
    <Badge variant="gold">{t("users.universityEmail.pending")}</Badge>
  ) : (
    <Badge variant="gray">{t("users.universityEmail.notRequired")}</Badge>
  );

  return (
    <PageCard data-testid="university-email-card">
      <h2 className="mb-3 text-lg font-semibold text-[var(--color-text)]">{t("users.universityEmail.title")}</h2>
      <dl className="grid gap-3 text-sm sm:grid-cols-2">
        <div className="min-w-0">
          <dt className="text-[var(--color-text-muted)]">{t("users.universityEmail.address")}</dt>
          <dd className="break-all text-[var(--color-text)]" dir={status.email ? "ltr" : undefined} style={{ textAlign: "start" }}>
            {status.email ?? t("users.universityEmail.none")}
          </dd>
        </div>
        <div className="min-w-0">
          <dt className="text-[var(--color-text-muted)]">{t("users.universityEmail.state")}</dt>
          <dd className="mt-1">{state}</dd>
        </div>
        {status.verified_at ? (
          <div className="min-w-0">
            <dt className="text-[var(--color-text-muted)]">{t("users.universityEmail.verifiedAt")}</dt>
            <dd className="text-[var(--color-text)]">{mediumTime(status.verified_at)}</dd>
          </div>
        ) : null}
      </dl>

      {mayVerify ? (
        confirming ? (
          <div className="mt-4 space-y-3 border-t border-gray-100 pt-4">
            <p className="text-sm text-[var(--color-text)]">{t("users.universityEmail.manualConfirm")}</p>
            <div>
              <label htmlFor="manual-university-email" className="mb-1 block text-sm font-medium text-[var(--color-text)]">
                {t("users.universityEmail.manualEmailLabel")}
              </label>
              <input
                id="manual-university-email"
                type="email"
                dir="ltr"
                value={email}
                onChange={(e) => setEmail(e.target.value)}
                className="w-full min-w-0 rounded-xl border border-gray-200 bg-white px-3 py-2.5 text-sm"
                style={{ textAlign: "left" }}
              />
            </div>
            <div className="flex flex-wrap gap-2">
              <Button
                type="button"
                size="sm"
                loading={verify.isPending}
                onClick={() => verify.mutate({ email })}
                data-testid="university-email-manual-confirm"
              >
                {t("users.universityEmail.manualVerify")}
              </Button>
              <Button type="button" size="sm" variant="ghost" onClick={() => setConfirming(false)}>
                {t("users.universityEmail.cancel")}
              </Button>
            </div>
          </div>
        ) : (
          <Button
            type="button"
            variant="secondary"
            size="sm"
            className="mt-4"
            onClick={() => {
              setMessage(null);
              setConfirming(true);
            }}
            data-testid="university-email-manual"
          >
            {t("users.universityEmail.manualVerify")}
          </Button>
        )
      ) : null}

      {mayChangeInstitution ? (
        <InstitutionChange userId={userId} current={universityCode} onChanged={onChanged} />
      ) : null}

      {message ? (
        <p
          className={message.kind === "ok" ? "mt-3 text-sm text-[var(--color-primary)]" : "mt-3 text-sm text-red-600"}
          role={message.kind === "ok" ? "status" : "alert"}
        >
          {message.text}
        </p>
      ) : null}
    </PageCard>
  );
}
