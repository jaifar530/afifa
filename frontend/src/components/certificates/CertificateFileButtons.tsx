// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: «PDF», «صورة» and «رابط التحقق» for one certificate. Files come
// as blobs with the bearer token; the link is the public verification page.
// AF-069: «صفحة التحقق» opens that page, without pasting the link in a new window.

import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Check, ExternalLink, FileDown, ImageDown, Link2 } from "lucide-react";
import { Button } from "../ui/Button";
import { downloadCertificateFile } from "../../data/certificates";
import { certificateErrorMessage } from "../../lib/certificateErrors";
import { verifyUrl, type Certificate } from "../../lib/certificates";

async function copyText(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    /* fall back below */
  }
  try {
    const area = document.createElement("textarea");
    area.value = text;
    area.setAttribute("readonly", "");
    area.style.position = "fixed";
    area.style.opacity = "0";
    document.body.appendChild(area);
    area.select();
    const ok = document.execCommand("copy");
    area.remove();
    return ok;
  } catch {
    return false;
  }
}

export function CertificateFileButtons({
  cert,
  size = "sm",
  showCopy = true,
  onError,
}: {
  cert: Pick<Certificate, "id" | "serial" | "status">;
  size?: "xs" | "sm";
  showCopy?: boolean;
  onError?: (message: string | null) => void;
}) {
  const { t } = useTranslation();
  const [busy, setBusy] = useState<"pdf" | "png" | null>(null);
  const [copied, setCopied] = useState(false);
  const timer = useRef<number | null>(null);
  const usable = cert.status === "issued";

  useEffect(() => () => {
    if (timer.current) window.clearTimeout(timer.current);
  }, []);

  async function download(format: "pdf" | "png") {
    setBusy(format);
    onError?.(null);
    try {
      await downloadCertificateFile(cert, format);
    } catch (err) {
      onError?.(certificateErrorMessage(t, err));
    } finally {
      setBusy(null);
    }
  }

  async function copy() {
    const ok = await copyText(verifyUrl(cert.serial));
    if (!ok) return;
    setCopied(true);
    if (timer.current) window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setCopied(false), 2000);
  }

  return (
    <div className="flex flex-wrap items-center gap-2">
      <Button
        type="button"
        variant="outline"
        size={size}
        disabled={!usable || busy !== null}
        aria-label={t("certificates.actions.downloadPdf", { serial: cert.serial })}
        onClick={() => void download("pdf")}
      >
        <FileDown aria-hidden />
        {busy === "pdf" ? t("certificates.actions.downloading") : t("certificates.actions.pdf")}
      </Button>
      <Button
        type="button"
        variant="outline"
        size={size}
        disabled={!usable || busy !== null}
        aria-label={t("certificates.actions.downloadPng", { serial: cert.serial })}
        onClick={() => void download("png")}
      >
        <ImageDown aria-hidden />
        {busy === "png" ? t("certificates.actions.downloading") : t("certificates.actions.png")}
      </Button>
      {showCopy ? (
        <Button
          type="button"
          variant="ghost"
          size={size}
          disabled={!usable}
          aria-label={t("certificates.actions.copyLinkAria", { serial: cert.serial })}
          onClick={() => void copy()}
          className={copied ? "text-[#1B5E20]" : undefined}
        >
          {copied ? <Check aria-hidden /> : <Link2 aria-hidden />}
          <span role={copied ? "status" : undefined}>
            {copied ? t("certificates.actions.copied") : t("certificates.actions.copyLink")}
          </span>
        </Button>
      ) : null}
      {showCopy && usable ? (
        <Button asChild variant="ghost" size={size}>
          <a href={verifyUrl(cert.serial)} target="_blank" rel="noopener noreferrer">
            <ExternalLink aria-hidden />
            {t("certificates.actions.openVerify")}
          </a>
        </Button>
      ) : null}
    </div>
  );
}
