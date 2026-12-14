// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-026: floating support button. Bottom corner on the inline-end side (left in
// Arabic, right in English/French). Opens a small card with WhatsApp and e-mail.
// Values come from the admin settings (`GET /api/support-contact`); an empty
// value hides its action, and with both empty (or the switch off) nothing renders.
// Not shown inside a live session room or the demo room, where it would cover controls.

import { useEffect, useId, useRef, useState } from "react";
import { matchPath, useLocation } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { mailtoHref, useSupportContact, whatsappHref } from "../../data/supportContact";

const HIDDEN_ON = ["/sessions/:id/live", "/demo"];

export function SupportButton() {
  const { t } = useTranslation();
  const { pathname } = useLocation();
  const { data } = useSupportContact();
  // Open for the page it was opened on; navigating closes it.
  const [openOn, setOpenOn] = useState<string | null>(null);
  const open = openOn === pathname;
  const setOpen = (value: boolean) => setOpenOn(value ? pathname : null);
  const rootRef = useRef<HTMLDivElement>(null);
  const buttonRef = useRef<HTMLButtonElement>(null);
  const cardId = useId();

  const hiddenHere = HIDDEN_ON.some((pattern) => matchPath(pattern, pathname));
  const whatsapp = data?.whatsapp || null;
  const email = data?.email || null;
  const visible = !hiddenHere && Boolean(whatsapp || email);

  useEffect(() => {
    if (!open) return;
    function onKey(e: KeyboardEvent) {
      if (e.key === "Escape") {
        setOpen(false);
        buttonRef.current?.focus();
      }
    }
    function onPointer(e: PointerEvent) {
      if (rootRef.current && !rootRef.current.contains(e.target as Node)) setOpen(false);
    }
    document.addEventListener("keydown", onKey);
    document.addEventListener("pointerdown", onPointer);
    return () => {
      document.removeEventListener("keydown", onKey);
      document.removeEventListener("pointerdown", onPointer);
    };
  }, [open]);

  if (!visible) return null;

  return (
    <>
      <div
        ref={rootRef}
        className="fixed end-4 z-40 flex flex-col items-end gap-3"
        style={{ bottom: "max(1rem, env(safe-area-inset-bottom))" }}
        data-testid="support-button-root"
      >
        {open ? (
          <div
            id={cardId}
            role="dialog"
            aria-label={t("support.title")}
            className="w-[min(18rem,calc(100vw-2rem))] rounded-2xl border border-gray-200 bg-[var(--color-surface,#fff)] p-4 text-start shadow-xl"
          >
            <p className="text-base font-semibold text-[var(--color-text)]">{t("support.title")}</p>
            <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("support.text")}</p>
            <ul className="mt-3 grid gap-2">
              {whatsapp ? (
                <li>
                  <a
                    href={whatsappHref(whatsapp)}
                    target="_blank"
                    rel="noopener noreferrer"
                    className="flex min-h-11 items-center gap-3 rounded-xl border border-gray-200 px-3 py-2 text-sm font-medium text-[var(--color-text)] hover:border-[var(--color-primary)]"
                    data-testid="support-whatsapp"
                  >
                    <WhatsappIcon />
                    <span className="flex-1">{t("support.whatsapp")}</span>
                  </a>
                </li>
              ) : null}
              {email ? (
                <li>
                  <a
                    href={mailtoHref(email)}
                    className="flex min-h-11 items-center gap-3 rounded-xl border border-gray-200 px-3 py-2 text-sm font-medium text-[var(--color-text)] hover:border-[var(--color-primary)]"
                    data-testid="support-email"
                  >
                    <MailIcon />
                    <span className="flex min-w-0 flex-1 flex-col">
                      <span>{t("support.email")}</span>
                      <span dir="ltr" className="truncate text-start text-xs font-normal text-[var(--color-text-muted)]">
                        {email}
                      </span>
                    </span>
                  </a>
                </li>
              ) : null}
            </ul>
          </div>
        ) : null}
        <button
          ref={buttonRef}
          type="button"
          aria-label={open ? t("support.close") : t("support.open")}
          aria-expanded={open}
          aria-controls={open ? cardId : undefined}
          onClick={() => setOpen(!open)}
          className="grid h-14 w-14 place-items-center rounded-full bg-[var(--color-primary)] text-white shadow-lg ring-4 ring-white/70 transition hover:brightness-110 focus-visible:outline-none focus-visible:ring-[var(--color-gold,#CD9303)]"
          data-testid="support-button"
        >
          {open ? <CloseIcon /> : <ChatIcon />}
        </button>
      </div>
    </>
  );
}

const iconProps = {
  viewBox: "0 0 24 24",
  fill: "none",
  stroke: "currentColor",
  strokeWidth: 1.8,
  strokeLinecap: "round" as const,
  strokeLinejoin: "round" as const,
  "aria-hidden": true,
};

function ChatIcon() {
  return (
    <svg {...iconProps} className="h-7 w-7">
      <path d="M4 18.5V7a2.5 2.5 0 0 1 2.5-2.5h11A2.5 2.5 0 0 1 20 7v7a2.5 2.5 0 0 1-2.5 2.5H8L4 18.5Z" />
      <path d="M8.5 9.5h7M8.5 12.5h4.5" />
    </svg>
  );
}

function CloseIcon() {
  return (
    <svg {...iconProps} className="h-6 w-6">
      <path d="M6 6l12 12M18 6 6 18" />
    </svg>
  );
}

function WhatsappIcon() {
  return (
    <svg {...iconProps} className="h-5 w-5 shrink-0 text-[#128C4A]">
      <path d="M4.5 19.8 5.7 16A8.2 8.2 0 1 1 8.8 19L4.5 19.8Z" />
      <path d="M9 8.8c.2 3.3 2.9 6 6.2 6.2l.8-1.8-2-1-1 .9a4.4 4.4 0 0 1-2.1-2.1l.9-1-1-2-1.8.8Z" />
    </svg>
  );
}

function MailIcon() {
  return (
    <svg {...iconProps} className="h-5 w-5 shrink-0 text-[var(--color-primary)]">
      <rect x="3" y="5.5" width="18" height="13" rx="2" />
      <path d="m3.6 7 8.4 6 8.4-6" />
    </svg>
  );
}
