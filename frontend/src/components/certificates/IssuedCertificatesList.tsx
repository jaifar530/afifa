// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: issued certificates. «الشهادات الصادرة» (admin, every certificate,
// with filters) and «ما أصدرتُه» (staff: the server answers the ones she
// issued or in her halaqat; revoke and re-issue only on the ones she issued).

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { ChevronLeft, ChevronRight, RotateCcw, Search, XCircle } from "lucide-react";
import { Button } from "../ui/Button";
import { EmptyState } from "../ui/EmptyState";
import { CertificateStatusBadge } from "./CertificateStatusBadge";
import { CertificateFileButtons } from "./CertificateFileButtons";
import { ReissueCertificateDialog, RevokeCertificateDialog } from "./CertificateActionDialogs";
import { useCertificatesList } from "../../data/certificates";
import { useDebouncedValue } from "../../hooks/useDebouncedValue";
import { formatIssuedOn, kindLabel, ltr } from "../../lib/certificateFormat";
import { certificateErrorMessage } from "../../lib/certificateErrors";
import type { Certificate, TemplateListItem } from "../../lib/certificates";

const SELECT_CLASS =
  "h-10 rounded-xl border border-input bg-[var(--color-surface)] px-3 text-sm text-foreground outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/50";

export function IssuedCertificatesList({
  mode,
  userId,
  templates = [],
}: {
  /** `all`: the admin's list with filters; `mine`: «ما أصدرتُه». */
  mode: "all" | "mine";
  userId: string | null;
  templates?: TemplateListItem[];
}) {
  const { t, i18n } = useTranslation();
  const [page, setPage] = useState(1);
  const [status, setStatus] = useState("");
  const [templateId, setTemplateId] = useState("");
  const [search, setSearch] = useState("");
  const q = useDebouncedValue(search, 300);
  const [revoking, setRevoking] = useState<Certificate | null>(null);
  const [reissuing, setReissuing] = useState<Certificate | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [rowError, setRowError] = useState<string | null>(null);

  const list = useCertificatesList({
    page,
    ...(mode === "all" ? { status: status || undefined, templateId: templateId || undefined, q } : {}),
  });
  const items = list.data?.items ?? [];
  const total = list.data?.total ?? 0;
  const perPage = list.data?.per_page || 20;
  const pages = Math.max(1, Math.ceil(total / perPage));

  const mayAct = (c: Certificate) => c.status === "issued" && (mode === "all" || (!!userId && c.issued_by === userId));

  return (
    <div className="space-y-4">
      {mode === "all" ? (
        <div className="flex flex-wrap items-end gap-3">
          <label className="flex min-w-[14rem] flex-1 flex-col gap-1 text-sm">
            <span className="font-medium text-[var(--color-text)]">{t("certificates.issued.searchLabel")}</span>
            <span className="relative">
              <Search className="pointer-events-none absolute start-3 top-1/2 size-4 -translate-y-1/2 text-[var(--color-text-muted)]" aria-hidden />
              <input
                type="search"
                value={search}
                onChange={(e) => {
                  setSearch(e.target.value);
                  setPage(1);
                }}
                placeholder={t("certificates.issued.search")}
                className={`${SELECT_CLASS} w-full ps-9`}
              />
            </span>
          </label>
          <label className="flex flex-col gap-1 text-sm">
            <span className="font-medium text-[var(--color-text)]">{t("certificates.issued.filterStatus")}</span>
            <select
              className={SELECT_CLASS}
              value={status}
              onChange={(e) => {
                setStatus(e.target.value);
                setPage(1);
              }}
            >
              <option value="">{t("certificates.issued.filterAll")}</option>
              {(["issued", "revoked", "replaced"] as const).map((s) => (
                <option key={s} value={s}>
                  {t(`certificates.status.${s}`)}
                </option>
              ))}
            </select>
          </label>
          {templates.length > 0 ? (
            <label className="flex flex-col gap-1 text-sm">
              <span className="font-medium text-[var(--color-text)]">{t("certificates.issued.filterTemplate")}</span>
              <select
                className={SELECT_CLASS}
                value={templateId}
                onChange={(e) => {
                  setTemplateId(e.target.value);
                  setPage(1);
                }}
              >
                <option value="">{t("certificates.issued.filterAll")}</option>
                {templates.map((tpl) => (
                  <option key={tpl.id} value={tpl.id}>
                    {tpl.name}
                  </option>
                ))}
              </select>
            </label>
          ) : null}
        </div>
      ) : null}

      {message ? (
        <p className="rounded-xl border border-[#1B5E20]/20 bg-[#E8F5E9] px-4 py-2 text-sm text-[#1B5E20]" role="status">
          {message}
        </p>
      ) : null}
      {rowError ? (
        <p className="rounded-xl border border-red-200 bg-red-50 px-4 py-2 text-sm text-red-700" role="alert">
          {rowError}
        </p>
      ) : null}

      {list.isError ? (
        <p className="text-sm text-red-600" role="alert">
          {certificateErrorMessage(t, list.error)}
        </p>
      ) : list.isLoading ? (
        <div className="h-32 animate-pulse rounded-2xl bg-gray-100" aria-busy />
      ) : items.length === 0 ? (
        <EmptyState
          title={mode === "all" ? t("certificates.issued.empty") : t("certificates.mine.issuedEmpty")}
          description={mode === "all" ? t("certificates.issued.emptyHint") : t("certificates.mine.issuedEmptyHint")}
        />
      ) : (
        <div className="overflow-x-auto rounded-2xl border border-gray-100 bg-[var(--color-surface)] shadow-sm">
          <table className="w-full min-w-[56rem] text-sm">
            <thead className="bg-[var(--color-bg)] text-start text-xs text-[var(--color-text-muted)]">
              <tr>
                <th className="px-3 py-2 text-start font-medium">{t("certificates.issued.student")}</th>
                <th className="px-3 py-2 text-start font-medium">{t("certificates.issued.kind")}</th>
                <th className="px-3 py-2 text-start font-medium">{t("certificates.issued.room")}</th>
                <th className="px-3 py-2 text-start font-medium">{t("certificates.issued.date")}</th>
                <th className="px-3 py-2 text-start font-medium">{t("certificates.issued.serial")}</th>
                <th className="px-3 py-2 text-start font-medium">{t("certificates.issued.status")}</th>
                <th className="px-3 py-2 text-start font-medium">{t("certificates.issued.issuer")}</th>
                <th className="px-3 py-2 text-start font-medium">{t("certificates.issued.actions")}</th>
              </tr>
            </thead>
            <tbody>
              {items.map((c) => (
                <tr key={c.id} className="border-t border-gray-100 align-top" data-testid={`issued-row-${c.id}`}>
                  <td className="px-3 py-2">
                    <div className="font-medium text-[var(--color-text)]">{c.printed_name}</div>
                    {c.name_changed ? (
                      <span
                        className="mt-1 inline-flex rounded-full border border-amber-200 bg-amber-50 px-2 py-0.5 text-xs font-semibold text-amber-900"
                        title={t("certificates.issued.nameChangedHint", { name: c.current_full_name ?? "" })}
                      >
                        {t("certificates.issued.nameChanged")}
                      </span>
                    ) : null}
                  </td>
                  <td className="px-3 py-2">
                    <div>{kindLabel(t, c.kind)}</div>
                    {c.template_name ? (
                      <div className="text-xs text-[var(--color-text-muted)]">{c.template_name}</div>
                    ) : null}
                  </td>
                  <td className="px-3 py-2">{c.room_name ?? t("certificates.issued.noRoom")}</td>
                  <td className="px-3 py-2 whitespace-nowrap">{formatIssuedOn(c.issued_on, i18n.language)}</td>
                  <td className="px-3 py-2 font-mono text-xs whitespace-nowrap" dir="ltr">
                    {c.serial}
                  </td>
                  <td className="px-3 py-2">
                    <CertificateStatusBadge status={c.status} />
                    {c.status === "replaced" && c.replaced_by_serial ? (
                      <div className="mt-1 text-xs text-[var(--color-text-muted)]">
                        {t("certificates.issued.replacedBy", { serial: ltr(c.replaced_by_serial) })}
                      </div>
                    ) : null}
                  </td>
                  <td className="px-3 py-2">{c.issued_by_name ?? ""}</td>
                  <td className="px-3 py-2">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <CertificateFileButtons cert={c} size="xs" showCopy={false} onError={setRowError} />
                      {mayAct(c) ? (
                        <>
                          <Button type="button" variant="outline" size="xs" onClick={() => setReissuing(c)}>
                            <RotateCcw aria-hidden />
                            {t("certificates.actions.reissue")}
                          </Button>
                          <Button
                            type="button"
                            variant="destructive"
                            size="xs"
                            onClick={() => setRevoking(c)}
                          >
                            <XCircle aria-hidden />
                            {t("certificates.actions.revoke")}
                          </Button>
                        </>
                      ) : null}
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      {pages > 1 ? (
        <div className="flex items-center justify-between gap-3">
          <p className="text-sm text-[var(--color-text-muted)]">
            {t("certificates.issued.pageInfo", { page, pages })}
          </p>
          <div className="flex gap-2">
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={page <= 1 || list.isFetching}
              onClick={() => setPage((p) => Math.max(1, p - 1))}
            >
              <ChevronRight className="rtl:rotate-0 ltr:rotate-180" aria-hidden />
              {t("certificates.issued.previous")}
            </Button>
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={page >= pages || list.isFetching}
              onClick={() => setPage((p) => Math.min(pages, p + 1))}
            >
              {t("certificates.issued.next")}
              <ChevronLeft className="rtl:rotate-0 ltr:rotate-180" aria-hidden />
            </Button>
          </div>
        </div>
      ) : null}

      <RevokeCertificateDialog cert={revoking} onClose={() => setRevoking(null)} onDone={setMessage} />
      <ReissueCertificateDialog cert={reissuing} onClose={() => setReissuing(null)} onDone={setMessage} />
    </div>
  );
}
