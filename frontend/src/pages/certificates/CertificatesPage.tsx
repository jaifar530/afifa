// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: `/certificates` for everyone signed in. «شهاداتي»: her issued
// certificates as cards (thumbnail, title, date, PDF, صورة, رابط التحقق).
// Staff who issue (`certificates_issue`) also get «ما أصدرتُه». Opening the
// page marks her certificates seen (`POST /certificates/mine/seen`), which
// clears the sidebar badge.

import { useEffect, useRef, useState } from "react";
import { Link, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Award, FilePlus2 } from "lucide-react";
import { PageShell } from "../../components/layout/PageShell";
import { Button } from "../../components/ui/Button";
import { EmptyState } from "../../components/ui/EmptyState";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "../../components/ui/tabs";
import { AuthedImage } from "../../components/certificates/AuthedImage";
import { CertificateFileButtons } from "../../components/certificates/CertificateFileButtons";
import { IssuedCertificatesList } from "../../components/certificates/IssuedCertificatesList";
import { markMyCertificatesSeen, useMyCertificates } from "../../data/certificates";
import { useAuthStore } from "../../stores/authStore";
import { can } from "../../lib/permissions";
import { certificateKeys } from "../../lib/queryKeys";
import { certificateErrorMessage } from "../../lib/certificateErrors";
import { formatIssuedOn, kindLabel } from "../../lib/certificateFormat";
import type { Certificate, MyCertificates } from "../../lib/certificates";

function CertificateCard({ cert, isNew }: { cert: Certificate; isNew: boolean }) {
  const { t, i18n } = useTranslation();
  const [error, setError] = useState<string | null>(null);
  const title = cert.template_name || kindLabel(t, cert.kind);
  return (
    <li
      className="flex min-w-0 flex-col overflow-hidden rounded-2xl border border-gray-100 bg-[var(--color-surface)] shadow-sm"
      data-testid={`my-certificate-${cert.id}`}
    >
      <AuthedImage
        path={`certificates/${cert.id}/thumb.png`}
        alt={t("certificates.mine.thumbAlt", { title })}
        className="aspect-[297/210] w-full border-b border-gray-100"
      />
      <div className="flex min-w-0 flex-1 flex-col gap-2 p-4">
        <div className="flex items-start justify-between gap-2">
          <h2 className="min-w-0 text-base font-semibold text-[var(--color-text)]">{title}</h2>
          {isNew ? (
            <span className="shrink-0 rounded-full bg-[var(--color-gold)] px-2 py-0.5 text-xs font-semibold text-[#1A1A1A]">
              {t("certificates.mine.newBadge")}
            </span>
          ) : null}
        </div>
        <p className="text-sm text-[var(--color-text-muted)]">{kindLabel(t, cert.kind)}</p>
        {cert.achievement ? <p className="text-sm text-[var(--color-text)]">{cert.achievement}</p> : null}
        <p className="text-sm text-[var(--color-text-muted)]">
          {t("certificates.mine.issuedOn", { date: formatIssuedOn(cert.issued_on, i18n.language) })}
        </p>
        <p className="font-mono text-xs text-[var(--color-text-muted)]" dir="ltr">
          {cert.serial}
        </p>
        <div className="mt-auto pt-2">
          <CertificateFileButtons cert={cert} onError={setError} />
          {error ? (
            <p className="mt-2 text-sm text-red-600" role="alert">
              {error}
            </p>
          ) : null}
        </div>
      </div>
    </li>
  );
}

function MyCertificatesList() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const mine = useMyCertificates();
  const marked = useRef(false);
  const [newIds, setNewIds] = useState<string[]>([]);

  // Mark seen once the list is in hand, so the cards she had not seen keep their «جديدة» badge.
  useEffect(() => {
    if (!mine.data || marked.current) return;
    marked.current = true;
    setNewIds(mine.data.items.filter((c) => !c.seen_at).map((c) => c.id));
    markMyCertificatesSeen()
      .then(() =>
        qc.setQueryData<MyCertificates>(certificateKeys.mine(), (old) => (old ? { ...old, unseen_count: 0 } : old)),
      )
      .catch(() => {
        /* the badge stays until the next visit */
      });
  }, [mine.data, qc]);

  if (mine.isError) {
    return (
      <p className="text-sm text-red-600" role="alert">
        {certificateErrorMessage(t, mine.error)}
      </p>
    );
  }
  if (mine.isLoading) return <div className="h-40 animate-pulse rounded-2xl bg-gray-100" aria-busy />;
  const items = (mine.data?.items ?? []).filter((c) => c.status === "issued");
  if (items.length === 0) {
    return (
      <EmptyState
        icon={<Award className="text-[var(--color-gold)]" />}
        title={t("certificates.mine.empty")}
        // AF-050 (plan 4.6): since AF-047 she sees it when it is handed over, not when issued.
        description={t("guidance.empty.certificatesStudent")}
      />
    );
  }
  return (
    <ul className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
      {items.map((c) => (
        <CertificateCard key={c.id} cert={c} isNew={newIds.includes(c.id)} />
      ))}
    </ul>
  );
}

export function CertificatesPage() {
  const { t } = useTranslation();
  const user = useAuthStore((s) => s.user);
  const issues = can(user, "certificates_issue");
  const [params] = useSearchParams();
  const [tab, setTab] = useState<"mine" | "issued">(params.get("tab") === "issued" ? "issued" : "mine");

  return (
    <PageShell
      helpScreen="certificates"
      title={t("certificates.mine.title")}
      description={issues ? t("certificates.mine.staffDescription") : t("certificates.mine.description")}
      actions={
        issues ? (
          <Button asChild>
            <Link to="/certificates/issue">
              <FilePlus2 aria-hidden />
              {t("certificates.mine.issueButton")}
            </Link>
          </Button>
        ) : null
      }
    >
      {issues ? (
        <Tabs value={tab} onValueChange={(v) => setTab(v === "issued" ? "issued" : "mine")} className="space-y-4">
          <TabsList className="h-10 w-full max-w-md">
            <TabsTrigger value="mine" className="text-sm">
              {t("certificates.mine.tabMine")}
            </TabsTrigger>
            <TabsTrigger value="issued" className="text-sm">
              {t("certificates.mine.tabIssued")}
            </TabsTrigger>
          </TabsList>
          <TabsContent value="mine">
            <MyCertificatesList />
          </TabsContent>
          <TabsContent value="issued">
            <IssuedCertificatesList mode="mine" userId={user?.id ?? null} />
          </TabsContent>
        </Tabs>
      ) : (
        <MyCertificatesList />
      )}
    </PageShell>
  );
}
