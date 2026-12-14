// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030 (plan 10): «رابط الانضمام» of a series. The address in its dashed
// form, «نسخ», «مشاركة عبر واتساب» (the series' name, day and time, the link
// and the sentence of plan 7.1) and, for the admin, «رابط جديد». A student
// with her seat gets the address and «انسخي رابط الانضمام».

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { Copy, Link2, MessageCircle, RefreshCw } from "lucide-react";
import { Button } from "../ui/Button";
import {
  AlertDialog,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogHeader,
  AlertDialogTitle,
} from "../ui/alert-dialog";
import { useRegenerateJoinLink, useRoomJoinLink } from "../../data/join";
import { joinUrl } from "../../lib/joinLink";
import { intlLocaleForAppLanguage } from "../../lib/intlLocale";
import { cn } from "@/lib/utils";

/** The WhatsApp message (plan 10): name, day and time, the link, the sentence. */
export function joinShareText(parts: { name: string; when?: string | null; url: string; always: string }): string {
  const lines = [parts.name, parts.when, parts.url].filter((line): line is string => !!line && line.trim() !== "");
  return `${lines.join("\n")}\n\n${parts.always}`;
}

type T = (key: string, opts?: Record<string, unknown>) => string;

/**
 * The day and time line of the WhatsApp text, in the series' zone: «كل الأربعاء
 * الساعة 4:00 م» for a weekly course series, else «الحلقة القادمة: …».
 */
export function seriesWhenText(t: T, iso: string, timeZone: string, language: string, weekly: boolean): string {
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return "";
  const locale = intlLocaleForAppLanguage(language);
  const fmt = (opts: Intl.DateTimeFormatOptions) => {
    try {
      return new Intl.DateTimeFormat(locale, { ...opts, timeZone }).format(date);
    } catch {
      return new Intl.DateTimeFormat(locale, opts).format(date);
    }
  };
  const time = fmt({ hour: "numeric", minute: "2-digit" });
  if (weekly) return t("joinLink.weeklyWhen", { day: fmt({ weekday: "long" }), time });
  return t("joinLink.nextWhen", { when: `${fmt({ weekday: "long", day: "numeric", month: "long" })} ${time}` });
}

/** «نسخ» with a short «تم النسخ». */
export function CopyJoinLinkButton({
  url,
  label,
  size = "sm",
  variant = "outline",
  className,
}: {
  url: string;
  label: string;
  size?: "sm" | "default" | "lg";
  variant?: "outline" | "primary" | "secondary";
  className?: string;
}) {
  const { t } = useTranslation();
  const [state, setState] = useState<"idle" | "copied" | "failed">("idle");
  return (
    <span className={cn("inline-flex flex-col items-start gap-1", className)}>
      <Button
        type="button"
        variant={variant}
        size={size}
        onClick={() => {
          const done = () => {
            setState("copied");
            window.setTimeout(() => setState("idle"), 2000);
          };
          if (!navigator.clipboard?.writeText) {
            setState("failed");
            return;
          }
          void navigator.clipboard.writeText(url).then(done, () => setState("failed"));
        }}
      >
        <Copy aria-hidden />
        {state === "copied" ? t("joinLink.copied") : label}
      </Button>
      {state === "failed" ? (
        <span className="text-xs text-red-600" role="alert">
          {t("joinLink.copyFailed")}
        </span>
      ) : null}
    </span>
  );
}

export interface JoinLinkCardProps {
  roomId: string;
  /** Dashed code from the room answer (`join_code`); the card is hidden without one. */
  joinCode: string | null | undefined;
  seriesName: string;
  /** «كل الأربعاء الساعة 4:00 م» or the next حلقة, for the WhatsApp text. */
  whenText?: string | null;
  /** The series' staff: copy, WhatsApp; a student: copy only. */
  staff: boolean;
  /** «رابط جديد»: `share_links_all` (super admin, مشرفة المنصة; AF-038). */
  mayRegenerate?: boolean;
}

export function JoinLinkCard({ roomId, joinCode, seriesName, whenText, staff, mayRegenerate = false }: JoinLinkCardProps) {
  const { t } = useTranslation();
  const link = useRoomJoinLink(roomId, !!joinCode);
  const [confirmOpen, setConfirmOpen] = useState(false);
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const regenerate = useRegenerateJoinLink(
    roomId,
    () => {
      setConfirmOpen(false);
      setMessage({ kind: "ok", text: t("joinLink.regenerated") });
    },
    (text) => {
      setConfirmOpen(false);
      setMessage({ kind: "error", text });
    },
  );

  if (!joinCode) return null;
  const display = link.data?.display ?? joinCode;
  const url = link.data?.url ?? joinUrl(display);
  const shareText = joinShareText({ name: seriesName, when: whenText, url, always: t("joinLink.always") });

  return (
    <section
      className="rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-5 shadow-sm"
      aria-labelledby={`join-link-${roomId}`}
      data-testid="join-link-card"
    >
      <h2 id={`join-link-${roomId}`} className="flex items-center gap-2 text-lg font-semibold text-[var(--color-text)]">
        <Link2 className="size-5 text-[var(--color-primary)]" aria-hidden />
        {t("joinLink.title")}
      </h2>
      <p className="mt-1 text-sm text-[var(--color-text-muted)]">{staff ? t("joinLink.hint") : t("joinLink.always")}</p>

      <p
        dir="ltr"
        className="mt-3 break-all rounded-xl border-2 border-dashed border-[var(--color-primary)]/40 bg-[var(--color-primary-tint)] px-3 py-2 text-center font-mono text-sm text-[var(--color-text)] sm:text-base"
        data-testid="join-link-url"
      >
        {url}
      </p>

      <div className="mt-3 flex flex-wrap items-start gap-2">
        <CopyJoinLinkButton url={url} label={staff ? t("joinLink.copy") : t("joinLink.copyStudent")} />
        {staff ? (
          <a
            href={`https://wa.me/?text=${encodeURIComponent(shareText)}`}
            target="_blank"
            rel="noopener noreferrer"
            data-testid="join-link-whatsapp"
            className="inline-flex h-9 items-center gap-1.5 rounded-lg border border-gray-200 bg-white px-3 text-sm font-medium text-[var(--color-text)] hover:bg-gray-50"
          >
            <MessageCircle className="size-4 text-[#25D366]" aria-hidden />
            {t("joinLink.whatsapp")}
          </a>
        ) : null}
        {staff && mayRegenerate ? (
          <Button type="button" variant="ghost" size="sm" onClick={() => setConfirmOpen(true)} data-testid="join-link-regenerate">
            <RefreshCw aria-hidden />
            {t("joinLink.regenerate")}
          </Button>
        ) : null}
      </div>

      {message ? (
        <p
          className={cn("mt-2 text-sm", message.kind === "ok" ? "text-[var(--color-primary)]" : "text-red-600")}
          role={message.kind === "ok" ? "status" : "alert"}
        >
          {message.text}
        </p>
      ) : null}

      <AlertDialog open={confirmOpen} onOpenChange={setConfirmOpen}>
        <AlertDialogContent>
          <AlertDialogHeader>
            <AlertDialogTitle>{t("joinLink.regenerateTitle")}</AlertDialogTitle>
            <AlertDialogDescription>{t("joinLink.regenerateBody")}</AlertDialogDescription>
          </AlertDialogHeader>
          <AlertDialogFooter>
            <Button type="button" variant="secondary" onClick={() => setConfirmOpen(false)}>
              {t("common.cancel")}
            </Button>
            <Button
              type="button"
              variant="danger"
              loading={regenerate.isPending}
              onClick={() => regenerate.mutate()}
              data-testid="join-link-regenerate-confirm"
            >
              {t("joinLink.regenerateConfirm")}
            </Button>
          </AlertDialogFooter>
        </AlertDialogContent>
      </AlertDialog>
    </section>
  );
}
