// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: how certificate dates and labels show in the website (the printed
// certificate is drawn by the server).

import { intlLocaleForAppLanguage } from "./intlLocale";
import type { CertificateKind, HijriParts } from "./certificates";

type TFn = (key: string, options?: Record<string, unknown>) => string;

/** A `YYYY-MM-DD` date in the app's language («13 ديسمبر 2026», "December 13, 2026"). */
export function formatIssuedOn(iso: string | null | undefined, language: string): string {
  if (!iso) return "";
  const date = new Date(`${iso.slice(0, 10)}T12:00:00Z`);
  if (Number.isNaN(date.getTime())) return iso;
  return new Intl.DateTimeFormat(intlLocaleForAppLanguage(language), { dateStyle: "long", timeZone: "UTC" }).format(
    date,
  );
}

/** «3 رجب 1448 هـ», "3 Rajab 1448 AH". */
export function formatHijriFor(t: TFn, h: HijriParts | null | undefined): string {
  if (!h) return "";
  return t("certificates.hijriDate", { d: h.d, month: t(`certificates.hijriMonths.m${h.m}`), y: h.y });
}

/**
 * A serial (Latin, with hyphens) inside Arabic text: wrapped in LRI…PDI so the
 * bidi algorithm keeps it in one piece and in order («AF-K7QXM-2PD4T», not
 * «K7QXM-2PD4T-AF»).
 */
export function ltr(value: string | null | undefined): string {
  return value ? `\u2066${value}\u2069` : "";
}

export function kindLabel(t: TFn, kind: CertificateKind | string | null | undefined): string {
  return kind ? t(`certificates.kinds.${kind}`) : "";
}
