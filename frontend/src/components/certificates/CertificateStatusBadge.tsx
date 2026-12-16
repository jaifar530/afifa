// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: status colours per HANDOVER section 12: green means valid/issued
// (success), red revoked (error), amber replaced (warning), grey otherwise.
// AF-047: a second badge says whether the student has it (handed over or held).

import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";
import type { CertificateStatus, TemplateStatus } from "../../lib/certificates";

const CERT_CLASS: Record<CertificateStatus, string> = {
  issued: "border-[#1B5E20]/30 bg-[#E8F5E9] text-[#1B5E20]",
  revoked: "border-red-200 bg-red-50 text-red-700",
  replaced: "border-amber-200 bg-amber-50 text-amber-900",
};

const TEMPLATE_CLASS: Record<TemplateStatus, string> = {
  draft: "border-gray-200 bg-gray-100 text-gray-700",
  published: "border-[#1B5E20]/30 bg-[#E8F5E9] text-[#1B5E20]",
  archived: "border-amber-200 bg-amber-50 text-amber-900",
};

const base = "inline-flex h-6 shrink-0 items-center rounded-full border px-2.5 text-xs font-semibold whitespace-nowrap";

export function CertificateStatusBadge({ status, className }: { status: CertificateStatus; className?: string }) {
  const { t } = useTranslation();
  return (
    <span className={cn(base, CERT_CLASS[status] ?? CERT_CLASS.replaced, className)} data-status={status}>
      {t(`certificates.status.${status}`)}
    </span>
  );
}

/**
 * AF-047: whether the student has it. Only for a certificate in force:
 * «بانتظار التسليم» (amber) while held, «سُلِّمت للطالبة» once handed over.
 */
export function CertificateReleaseBadge({
  status,
  released,
  className,
}: {
  status: CertificateStatus;
  released: boolean;
  className?: string;
}) {
  const { t } = useTranslation();
  if (status !== "issued") return null;
  return (
    <span
      className={cn(
        base,
        released ? "border-[#1B5E20]/20 bg-white text-[#1B5E20]" : "border-amber-300 bg-amber-50 text-amber-900",
        className,
      )}
      data-release={released ? "released" : "held"}
    >
      {released ? t("certificates.release.handedOver") : t("certificates.release.held")}
    </span>
  );
}

export function TemplateStatusBadge({ status, className }: { status: TemplateStatus; className?: string }) {
  const { t } = useTranslation();
  return (
    <span className={cn(base, TEMPLATE_CLASS[status] ?? TEMPLATE_CLASS.draft, className)} data-status={status}>
      {t(`certificates.templateStatus.${status}`)}
    </span>
  );
}
