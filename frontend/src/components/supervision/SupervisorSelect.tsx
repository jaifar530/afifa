// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 4: a native list of supervisors (phones get their own picker).
// "" is «بلا مشرفة» when `noneLabel` is given.

import { useTranslation } from "react-i18next";
import type { SupervisorRef } from "../../types";
import { supervisorLabel } from "../../lib/roleLabels";

export const SUPERVISOR_SELECT_CLASS =
  "w-full rounded-xl border border-gray-200 bg-white px-3 py-2.5 text-sm text-[var(--color-text)] focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-[var(--color-primary)]";

interface SupervisorSelectProps {
  id: string;
  label: string;
  value: string;
  onChange: (value: string) => void;
  /** `role`: AF-065 phase 2, shown beside the name of a مشرفة المنصة. */
  supervisors: (SupervisorRef & { role?: string })[];
  /** Offered first, as the value "". */
  noneLabel?: string;
  /** Shown first as a disabled choice while nothing is picked. */
  placeholder?: string;
  disabled?: boolean;
}

export function SupervisorSelect({
  id,
  label,
  value,
  onChange,
  supervisors,
  noneLabel,
  placeholder,
  disabled,
}: SupervisorSelectProps) {
  const { t } = useTranslation();
  return (
    <div>
      <label htmlFor={id} className="mb-1.5 block text-sm font-medium text-[var(--color-text)]">
        {label}
      </label>
      <select
        id={id}
        className={SUPERVISOR_SELECT_CLASS}
        value={value}
        disabled={disabled}
        onChange={(e) => onChange(e.target.value)}
      >
        {placeholder && !noneLabel ? (
          <option value="" disabled>
            {placeholder}
          </option>
        ) : null}
        {noneLabel ? <option value="">{noneLabel}</option> : null}
        {supervisors.map((s) => (
          <option key={s.id} value={s.id}>
            {supervisorLabel(t, s)}
          </option>
        ))}
      </select>
    </div>
  );
}
