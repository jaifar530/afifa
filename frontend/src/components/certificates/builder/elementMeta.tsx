// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: names, icons and server warnings for the builder's elements.

import { BadgeCheck, Image as ImageIcon, Minus, PenLine, QrCode, Stamp, Type } from "lucide-react";
import type { ComponentType } from "react";
import { isPlaceholderKey, type CertificateElement, type PreviewBox } from "../../../lib/certificates";

type TFn = (key: string, options?: Record<string, unknown>) => string;

/** The element's role for labels and icons: text, image roles, qr, line. */
export function elementRole(el: CertificateElement): "text" | "image" | "signature" | "stamp" | "logo" | "qr" | "line" {
  if (el.type === "image") return el.role;
  return el.type;
}

export const ROLE_ICON: Record<ReturnType<typeof elementRole>, ComponentType<{ className?: string }>> = {
  text: Type,
  image: ImageIcon,
  signature: PenLine,
  stamp: Stamp,
  logo: BadgeCheck,
  qr: QrCode,
  line: Minus,
};

/** «نص: تشهد منصة عفيفة…», «توقيع», «رمز QR». */
export function elementName(t: TFn, el: CertificateElement): string {
  const type = t(`certificates.builder.types.${elementRole(el)}`);
  if (el.type !== "text") return type;
  const text = el.text.replace(/\s+/g, " ").trim();
  if (!text) return type;
  return `${type}: ${text.length > 28 ? `${text.slice(0, 28)}…` : text}`;
}

/**
 * What the elements list shows: a text block's own words with each `{{key}}`
 * written as its field name («اسم الطالبة الرباعي»), otherwise its type.
 */
export function elementShortLabel(t: TFn, el: CertificateElement): string {
  if (el.type === "text") {
    const text = el.text
      .replace(/\{\{\s*([a-z_]+)\s*\}\}/g, (token, key: string) =>
        isPlaceholderKey(key) ? `‹${t(`certificates.builder.placeholders.${key}`)}›` : token,
      )
      .replace(/\s+/g, " ")
      .trim();
    if (text) return text;
  }
  return t(`certificates.builder.types.${elementRole(el)}`);
}

export interface ElementWarning {
  kind: "overflow" | "shrunk" | "missing";
  label: string;
}

function missingChars(box: PreviewBox): string {
  const m = box.missing_glyphs;
  if (!m) return "";
  return Array.isArray(m) ? m.join(" ") : String(m);
}

/** Warnings from the preview's `boxes` for one element (plan section 5). */
export function elementWarnings(t: TFn, el: CertificateElement, box: PreviewBox | undefined): ElementWarning[] {
  if (!box) return [];
  const out: ElementWarning[] = [];
  if (box.overflow) out.push({ kind: "overflow", label: t("certificates.builder.warnings.overflow") });
  if (el.type === "text" && !box.overflow && box.size_pt > 0 && box.size_pt < el.size_pt - 0.01) {
    out.push({ kind: "shrunk", label: t("certificates.builder.warnings.shrunk", { size: box.size_pt }) });
  }
  const missing = missingChars(box);
  if (missing) out.push({ kind: "missing", label: t("certificates.builder.warnings.missing", { chars: missing }) });
  return out;
}

export const WARNING_CLASS: Record<ElementWarning["kind"], string> = {
  overflow: "border-red-200 bg-red-50 text-red-700",
  missing: "border-red-200 bg-red-50 text-red-700",
  shrunk: "border-amber-200 bg-amber-50 text-amber-900",
};
