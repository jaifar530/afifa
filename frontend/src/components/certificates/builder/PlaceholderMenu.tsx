// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: «إدراج حقل» (plan section 4). Lists the placeholders with their
// Arabic label and an example, and inserts the chosen `{{key}}` at the caret
// of the text box. The caret is read when the button is pressed, before the
// menu takes the focus, so the token lands where she was typing.

import { useEffect, useMemo, useRef, useState, type RefObject } from "react";
import { useTranslation } from "react-i18next";
import { Braces } from "lucide-react";
import { Button } from "../../ui/Button";
import { insertAtCursor, PLACEHOLDER_KEYS, PLACEHOLDER_SAMPLES, placeholderToken, type PlaceholderKey } from "../../../lib/certificates";
import { formatGregorian, formatHijri, todayIn, toHijri } from "../../../lib/hijri";

function examples(): Record<PlaceholderKey, string> {
  const today = todayIn();
  const h = toHijri(today);
  return {
    ...PLACEHOLDER_SAMPLES,
    date_hijri: h ? formatHijri(h) : "",
    date_gregorian: formatGregorian(today),
    date_gregorian_numeric: today,
  };
}

export function PlaceholderMenu({
  textareaRef,
  value,
  onInsert,
  disabled,
}: {
  textareaRef: RefObject<HTMLTextAreaElement | null>;
  value: string;
  /** The new text, and the caret position after the token. */
  onInsert: (text: string, cursor: number) => void;
  disabled?: boolean;
}) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);
  const selection = useRef<{ start: number | null; end: number | null }>({ start: null, end: null });
  const menuRef = useRef<HTMLDivElement>(null);
  const sample = useMemo(() => examples(), []);

  function remember() {
    const ta = textareaRef.current;
    selection.current = ta ? { start: ta.selectionStart, end: ta.selectionEnd } : { start: null, end: null };
  }

  function choose(key: PlaceholderKey) {
    const { text, cursor } = insertAtCursor(value, selection.current.start, selection.current.end, placeholderToken(key));
    setOpen(false);
    onInsert(text, cursor);
    const ta = textareaRef.current;
    if (ta) {
      window.requestAnimationFrame(() => {
        ta.focus();
        ta.setSelectionRange(cursor, cursor);
      });
    }
  }

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") setOpen(false);
    };
    const onDown = (e: PointerEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) setOpen(false);
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("pointerdown", onDown);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("pointerdown", onDown);
    };
  }, [open]);

  return (
    // Not positioned itself: the menu spans the positioned row around it (the
    // properties panel), so it is never wider than the panel and never clipped.
    <div ref={menuRef}>
      <Button
        type="button"
        variant="outline"
        size="xs"
        disabled={disabled}
        aria-haspopup="menu"
        aria-expanded={open}
        onPointerDown={remember}
        onKeyDown={(e) => {
          if (e.key === "Enter" || e.key === " ") remember();
        }}
        onClick={() => setOpen((o) => !o)}
      >
        <Braces aria-hidden />
        {t("certificates.builder.props.insertField")}
      </Button>
      {open ? (
        <div
          role="menu"
          aria-label={t("certificates.builder.placeholders.menuTitle")}
          className="absolute inset-x-0 top-full z-30 mt-1 max-h-72 overflow-y-auto rounded-xl border border-gray-200 bg-white p-1 shadow-lg"
        >
          {PLACEHOLDER_KEYS.map((key) => (
            <button
              key={key}
              type="button"
              role="menuitem"
              className="flex w-full flex-col items-start rounded-lg px-2.5 py-1.5 text-start hover:bg-[var(--color-primary-tint)] focus:bg-[var(--color-primary-tint)] focus:outline-none"
              onClick={() => choose(key)}
            >
              <span className="text-sm font-medium">{t(`certificates.builder.placeholders.${key}`)}</span>
              <span className="text-xs text-[var(--color-text-muted)]">{sample[key]}</span>
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}
