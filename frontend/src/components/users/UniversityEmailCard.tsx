// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase A: a student's university e-mail on the admin's user page:
// the address, its state, and «تأكيد يدوي» (the admin confirms by hand when a
// code cannot reach her; the server writes an audit row).

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { PageCard } from "../layout/PageCard";
import { Badge } from "../ui/Badge";
import { Button } from "../ui/Button";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { can } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";
import { universityEmailErrorKey, useAdminVerifyUniversityEmail } from "../../data/universityEmail";
import type { UniversityEmailAdminView } from "../../types";

export function UniversityEmailCard({
  userId,
  status,
  onChanged,
}: {
  userId: string;
  status: UniversityEmailAdminView;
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
