// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-020 / AF-031: one on/off setting of `/admin/settings` (moved out of the
// page by AF-035 so the Google and reminders cards use the same row).

import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";

export function SwitchRow({
  id,
  label,
  help,
  on,
  disabled,
  onToggle,
  testId,
  note,
}: {
  id: string;
  label: string;
  help: string;
  on: boolean;
  disabled: boolean;
  onToggle: () => void;
  testId: string;
  /** AF-031: why the switch cannot be changed here. */
  note?: string;
}) {
  const { t } = useTranslation();
  return (
    <div className="flex items-start justify-between gap-4">
      <div className="min-w-0">
        <h2 id={id} className="text-base font-semibold text-[var(--color-text)]">
          {label}
        </h2>
        <p className="mt-1 text-sm text-[var(--color-text-muted)]">{help}</p>
        {note ? (
          <p id={`${id}-note`} className="mt-1 text-xs font-medium text-[var(--color-text-muted)]" role="note">
            {note}
          </p>
        ) : null}
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={on}
        aria-labelledby={id}
        aria-describedby={note ? `${id}-note` : undefined}
        data-testid={testId}
        disabled={disabled}
        onClick={onToggle}
        className={cn(
          "inline-flex shrink-0 items-center gap-2 rounded-full border px-4 py-2 text-sm font-medium transition disabled:opacity-60",
          on
            ? "border-[var(--color-primary)] bg-[var(--color-primary)] text-white"
            : "border-gray-200 bg-white text-[var(--color-text)]",
        )}
      >
        <span aria-hidden className={cn("h-2.5 w-2.5 rounded-full", on ? "bg-white" : "bg-gray-300")} />
        {on ? t("adminSettings.on") : t("adminSettings.off")}
      </button>
    </div>
  );
}
