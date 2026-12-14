// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-030 (plan 5.3): the pasted Google Meet link with its normalised preview,
// the guidance lines and the 60-minute warning (AF-035: `meetLink.sixtyMinutes`). The server decides; the
// preview mirrors its normaliser (`lib/meetLink.ts`).

import { useId } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangle, CheckCircle2 } from "lucide-react";
import { MEET_LINK_EXAMPLE, normalizeMeetLink } from "../../lib/meetLink";

export interface MeetLinkFieldProps {
  value: string;
  onChange: (value: string) => void;
  label?: string;
  hint?: string;
  /** Show the guidance lines and the 60-minute warning. */
  guide?: boolean;
  disabled?: boolean;
  /** An empty field is fine (e.g. a حلقة that uses the series' link). */
  optional?: boolean;
  /** AF-035: the 60-minute line (the picker shows it once under both sources). */
  showLimit?: boolean;
}

export function MeetLinkField({
  value,
  onChange,
  label,
  hint,
  guide = true,
  disabled = false,
  optional = false,
  showLimit = true,
}: MeetLinkFieldProps) {
  const { t } = useTranslation();
  const id = useId();
  const trimmed = value.trim();
  const normalized = normalizeMeetLink(trimmed);
  const invalid = trimmed !== "" && normalized === null;
  const showPreview = normalized !== null && normalized !== trimmed;

  return (
    <div className="space-y-2" data-testid="meet-link-field">
      <label htmlFor={id} className="block text-sm font-medium text-[var(--color-text)]">
        {label ?? t("delivery.meetLink")}
      </label>
      <textarea
        id={id}
        dir="ltr"
        rows={2}
        inputMode="url"
        autoComplete="off"
        spellCheck={false}
        placeholder={MEET_LINK_EXAMPLE}
        value={value}
        disabled={disabled}
        aria-invalid={invalid || undefined}
        aria-describedby={`${id}-help`}
        onChange={(e) => onChange(e.target.value)}
        className="block w-full min-w-0 resize-y rounded-xl border border-gray-200 bg-white px-3 py-2 font-mono text-base text-[var(--color-text)] md:text-sm aria-[invalid]:border-red-400 disabled:opacity-60"
      />
      <div id={`${id}-help`} className="space-y-1">
        {invalid ? (
          <p className="text-xs text-red-600" role="alert" data-testid="meet-link-invalid">
            {t("delivery.meetLinkInvalid")}
          </p>
        ) : showPreview ? (
          <p className="flex items-start gap-1.5 text-xs text-[var(--color-primary)]" data-testid="meet-link-preview">
            <CheckCircle2 className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            <span className="min-w-0 break-all">
              {t("delivery.meetLinkPreview", { link: "" })}
              <bdi dir="ltr" className="font-mono">
                {normalized}
              </bdi>
            </span>
          </p>
        ) : null}
        {hint ? <p className="text-xs text-[var(--color-text-muted)]">{hint}</p> : null}
        {!optional && trimmed === "" ? (
          <p className="text-xs text-[var(--color-text-muted)]">{t("delivery.noLinkYet")}</p>
        ) : null}
      </div>
      {guide ? (
        <ul className="list-disc space-y-1 ps-5 text-xs text-[var(--color-text-muted)]" data-testid="meet-link-guide">
          <li>{t("delivery.guide1")}</li>
          <li>{t("delivery.guide2")}</li>
          {showLimit ? (
            // AF-035 (plan 5.5): `meetLink.sixtyMinutes` replaces AF-009's line.
            <li className="list-none -ms-5 flex items-start gap-2 text-[var(--color-gold-text)]">
              <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
              <span>{t("meetLink.sixtyMinutes")}</span>
            </li>
          ) : null}
        </ul>
      ) : null}
    </div>
  );
}
