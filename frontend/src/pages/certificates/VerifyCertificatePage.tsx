// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: the public verification page (plan section 7), `/c/:serial` and
// `/c`. No sign-in and no app chrome; the Afifa header only. Four answers:
// valid (the printed name and details), replaced (a link to the new serial,
// no personal data), revoked (no personal data), unknown. The not-an-ijazah
// line shows in every state. `noindex` for search engines.

import { useEffect, useState, type FormEvent } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import { AlertTriangle, BadgeCheck, CircleSlash, RefreshCw, SearchX } from "lucide-react";
import { Button } from "../../components/ui/Button";
import { LanguageSwitcher } from "../../components/ui/LanguageSwitcher";
import { fetchPublicVerification } from "../../data/certificates";
import { apiErrorStatus } from "../../lib/certificateErrors";
import { formatHijriFor, formatIssuedOn, kindLabel, ltr } from "../../lib/certificateFormat";
import { normalizeSerial, type PublicVerification } from "../../lib/certificates";
import { certificateKeys } from "../../lib/queryKeys";
import { VideoGuideButton } from "../../components/help/VideoGuideButton";

/** `<meta name="robots" content="noindex">` while the page is open. */
function useNoIndex() {
  useEffect(() => {
    const existing = document.head.querySelector<HTMLMetaElement>('meta[name="robots"]');
    const previous = existing?.getAttribute("content") ?? null;
    const meta = existing ?? document.createElement("meta");
    meta.setAttribute("name", "robots");
    meta.setAttribute("content", "noindex");
    if (!existing) document.head.appendChild(meta);
    return () => {
      if (existing) {
        if (previous === null) existing.removeAttribute("content");
        else existing.setAttribute("content", previous);
      } else {
        meta.remove();
      }
    };
  }, []);
}

function SerialForm({ initial, compact }: { initial?: string; compact?: boolean }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const [value, setValue] = useState(initial ?? "");

  function submit(e: FormEvent) {
    e.preventDefault();
    const serial = normalizeSerial(value);
    if (!serial) return;
    void navigate(`/c/${encodeURIComponent(serial)}`);
  }

  return (
    <form onSubmit={submit} className="space-y-2" aria-label={t("certificates.verify.title")}>
      {!compact ? <p className="text-sm text-[var(--color-text-muted)]">{t("certificates.verify.enterSerial")}</p> : null}
      <label htmlFor="verify-serial" className="block text-sm font-medium text-[var(--color-text)]">
        {compact ? t("certificates.verify.checkAnother") : t("certificates.verify.serialLabel")}
      </label>
      <div className="flex gap-2">
        <input
          id="verify-serial"
          dir="ltr"
          inputMode="text"
          autoCapitalize="characters"
          autoComplete="off"
          spellCheck={false}
          value={value}
          onChange={(e) => setValue(e.target.value)}
          placeholder={t("certificates.verify.serialPlaceholder")}
          className="h-11 min-w-0 flex-1 rounded-xl border border-input bg-[var(--color-surface)] px-3.5 font-mono text-base tracking-wide outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/50"
        />
        <Button type="submit" disabled={!value.trim()}>
          {t("certificates.verify.check")}
        </Button>
      </div>
    </form>
  );
}

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="grid gap-0.5 border-t border-gray-100 py-2.5 first:border-t-0 sm:grid-cols-[10rem_1fr] sm:gap-3">
      <dt className="text-sm text-[var(--color-text-muted)]">{label}</dt>
      <dd className="text-base font-medium text-[var(--color-text)]">{children}</dd>
    </div>
  );
}

function Result({ data }: { data: PublicVerification }) {
  const { t, i18n } = useTranslation();
  if (data.status === "valid") {
    return (
      <section data-testid="verify-valid" aria-live="polite" className="space-y-4">
        <div className="flex items-center gap-3 rounded-2xl border border-[#1B5E20]/25 bg-[#E8F5E9] px-4 py-3 text-[#1B5E20]">
          <BadgeCheck className="size-7 shrink-0" aria-hidden />
          <p className="text-lg font-bold">{t("certificates.verify.valid")}</p>
        </div>
        <dl>
          <Row label={t("certificates.verify.holder")}>{data.printed_name}</Row>
          <Row label={t("certificates.verify.kind")}>{kindLabel(t, data.kind)}</Row>
          {data.achievement ? <Row label={t("certificates.verify.achievement")}>{data.achievement}</Row> : null}
          {data.grade ? <Row label={t("certificates.verify.grade")}>{data.grade}</Row> : null}
          {data.room_name ? <Row label={t("certificates.verify.room")}>{data.room_name}</Row> : null}
          <Row label={t("certificates.verify.issuedOn")}>
            <span className="block">{formatHijriFor(t, data.hijri)}</span>
            <span className="block text-sm font-normal text-[var(--color-text-muted)]">
              {formatIssuedOn(data.issued_on, i18n.language)}
            </span>
          </Row>
          <Row label={t("certificates.verify.serial")}>
            <span dir="ltr" className="font-mono">
              {data.serial}
            </span>
          </Row>
        </dl>
        <p className="text-sm font-semibold text-[var(--color-primary)]">{t("certificates.verify.issuedBy")}</p>
      </section>
    );
  }
  if (data.status === "replaced") {
    return (
      <section
        data-testid="verify-replaced"
        aria-live="polite"
        className="space-y-3 rounded-2xl border border-amber-200 bg-amber-50 px-4 py-4 text-amber-950"
      >
        <div className="flex items-center gap-3">
          <RefreshCw className="size-6 shrink-0" aria-hidden />
          <p className="text-lg font-bold">{t("certificates.verify.replaced")}</p>
        </div>
        {data.replaced_by_serial ? (
          <Link
            to={`/c/${encodeURIComponent(data.replaced_by_serial)}`}
            className="inline-block font-semibold text-[var(--color-primary)] underline underline-offset-4"
          >
            {t("certificates.verify.replacedLink", { serial: ltr(data.replaced_by_serial) })}
          </Link>
        ) : null}
      </section>
    );
  }
  if (data.status === "revoked") {
    return (
      <section
        data-testid="verify-revoked"
        aria-live="polite"
        className="flex items-center gap-3 rounded-2xl border border-red-200 bg-red-50 px-4 py-4 text-red-800"
      >
        <CircleSlash className="size-6 shrink-0" aria-hidden />
        <p className="text-lg font-bold">{t("certificates.verify.revoked")}</p>
      </section>
    );
  }
  return (
    <section
      data-testid="verify-unknown"
      aria-live="polite"
      className="space-y-1 rounded-2xl border border-gray-200 bg-gray-50 px-4 py-4 text-[var(--color-text)]"
    >
      <div className="flex items-center gap-3">
        <SearchX className="size-6 shrink-0 text-[var(--color-text-muted)]" aria-hidden />
        <p className="text-lg font-bold">{t("certificates.verify.unknown")}</p>
      </div>
      <p className="text-sm text-[var(--color-text-muted)]">{t("certificates.verify.unknownHint")}</p>
    </section>
  );
}

export function VerifyCertificatePage() {
  const { t, i18n } = useTranslation();
  const { serial: rawSerial } = useParams<{ serial?: string }>();
  const serial = rawSerial ? normalizeSerial(decodeURIComponent(rawSerial)) : "";
  useNoIndex();

  useEffect(() => {
    const previous = document.title;
    document.title = `${t("certificates.verify.title")} · ${t("certificates.verify.home")}`;
    return () => {
      document.title = previous;
    };
  }, [t]);

  const query = useQuery({
    queryKey: certificateKeys.verify(serial),
    queryFn: ({ signal }) => fetchPublicVerification(serial, signal),
    enabled: !!serial,
    retry: false,
    staleTime: 60_000,
  });

  const localeBase = (i18n.language || "ar").split("-")[0] ?? "ar";
  const logoSrc = localeBase === "ar" ? "/logo-ar.svg" : "/logo.svg";
  const status = apiErrorStatus(query.error);

  return (
    <div className="min-h-[100dvh] bg-[var(--color-bg)]" dir={localeBase === "ar" ? "rtl" : "ltr"}>
      <header className="border-b border-border bg-[var(--color-surface)]">
        <div className="mx-auto flex max-w-2xl items-center justify-between gap-3 px-4 py-3">
          <a href="/" className="flex items-center" aria-label={t("certificates.verify.home")}>
            <img src={logoSrc} alt={t("common.appName")} className="h-12 w-auto max-w-[10rem] object-contain" />
          </a>
          <LanguageSwitcher className="shrink-0" />
        </div>
      </header>

      <main className="mx-auto w-full max-w-2xl space-y-5 px-4 py-6 sm:py-10">
        <div>
          <div className="flex flex-wrap items-center gap-3">
            <h1 className="text-2xl font-bold text-[var(--color-text)] sm:text-3xl" style={{ fontFamily: "var(--font-quran)" }}>
              {t("certificates.verify.title")}
            </h1>
            <VideoGuideButton screen="certificate-verify" />
          </div>
          <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("certificates.verify.subtitle")}</p>
        </div>

        <div className="space-y-5 rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-4 shadow-sm sm:p-6">
          {!serial ? (
            <SerialForm />
          ) : query.isLoading ? (
            <p className="text-sm text-[var(--color-text-muted)]" role="status">
              {t("certificates.verify.checking")}
            </p>
          ) : query.isError ? (
            <section data-testid="verify-error" className="space-y-3" role="alert">
              <div className="flex items-center gap-3 text-[var(--color-text)]">
                <AlertTriangle className="size-6 shrink-0 text-amber-600" aria-hidden />
                <p className="font-semibold">
                  {status === 429 ? t("certificates.verify.rateLimited") : t("certificates.verify.error")}
                </p>
              </div>
              <Button type="button" variant="outline" size="sm" onClick={() => void query.refetch()}>
                {t("certificates.verify.retry")}
              </Button>
            </section>
          ) : query.data ? (
            <Result data={query.data} />
          ) : null}

          <p
            className="border-t border-gray-100 pt-4 text-sm leading-relaxed text-[var(--color-text-muted)]"
            data-testid="verify-not-ijazah"
          >
            {t("certificates.verify.notIjazah")}
          </p>
        </div>

        {serial ? (
          <div className="rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-4 shadow-sm sm:p-6">
            <SerialForm compact key={serial} />
          </div>
        ) : null}
      </main>
    </div>
  );
}
