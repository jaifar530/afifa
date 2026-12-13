// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: small form fields for the builder's properties panel.

import { useEffect, useId, useState, type ReactNode } from "react";
import { useTranslation } from "react-i18next";
import { cn } from "@/lib/utils";
import { BRAND_SWATCHES, isHexColor } from "../../../lib/certificates";

export const INPUT =
  "h-9 w-full rounded-lg border border-input bg-[var(--color-surface)] px-2.5 text-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/50 disabled:opacity-50";

export function Field({ label, children, hint }: { label: string; children: ReactNode; hint?: ReactNode }) {
  return (
    <label className="block text-xs">
      <span className="mb-1 block font-medium text-[var(--color-text)]">{label}</span>
      {children}
      {hint ? <span className="mt-1 block text-[11px] text-[var(--color-text-muted)]">{hint}</span> : null}
    </label>
  );
}

/**
 * A number in a text box: typing keeps the raw text, a valid value inside
 * [min, max] is sent at once, an invalid one is not sent and shows red.
 */
export function NumberField({
  label,
  value,
  onChange,
  min,
  max,
  step = 0.1,
  disabled,
  hint,
}: {
  label: string;
  value: number;
  onChange: (value: number) => void;
  min?: number;
  max?: number;
  step?: number;
  disabled?: boolean;
  hint?: ReactNode;
}) {
  const [text, setText] = useState(String(value));
  useEffect(() => {
    if (Number(text) !== value) setText(String(value));
  }, [value]);
  const n = Number(text);
  const invalid = text.trim() === "" || !Number.isFinite(n) || (min !== undefined && n < min) || (max !== undefined && n > max);
  return (
    <Field label={label} hint={hint}>
      <input
        type="number"
        dir="ltr"
        className={cn(INPUT, invalid && "border-red-400")}
        value={text}
        min={min}
        max={max}
        step={step}
        disabled={disabled}
        aria-invalid={invalid}
        onChange={(e) => {
          setText(e.target.value);
          const v = Number(e.target.value);
          if (e.target.value.trim() !== "" && Number.isFinite(v) && (min === undefined || v >= min) && (max === undefined || v <= max)) {
            onChange(v);
          }
        }}
        onBlur={() => setText(String(value))}
      />
    </Field>
  );
}

export function ColorField({
  label,
  value,
  onChange,
  disabled,
}: {
  label: string;
  value: string;
  onChange: (hex: string) => void;
  disabled?: boolean;
}) {
  const { t } = useTranslation();
  const id = useId();
  const [text, setText] = useState(value);
  useEffect(() => setText(value), [value]);
  return (
    <fieldset className="text-xs" disabled={disabled}>
      <legend className="mb-1 font-medium text-[var(--color-text)]">{label}</legend>
      <div className="flex flex-wrap items-center gap-1">
        {BRAND_SWATCHES.map((c) => (
          <button
            key={c}
            type="button"
            className={cn(
              "size-6 rounded-full border shadow-sm",
              value.toUpperCase() === c ? "ring-2 ring-[var(--color-primary)] ring-offset-1" : "border-gray-300",
            )}
            style={{ backgroundColor: c }}
            aria-label={t("certificates.builder.props.swatch", { color: c })}
            aria-pressed={value.toUpperCase() === c}
            onClick={() => onChange(c)}
          />
        ))}
      </div>
      <div className="mt-1.5 flex items-center gap-1.5">
        <input
          id={`${id}-picker`}
          type="color"
          className="h-8 w-10 cursor-pointer rounded border border-input bg-white p-0.5"
          value={isHexColor(value) ? value : "#000000"}
          aria-label={t("certificates.builder.props.customColor")}
          onChange={(e) => onChange(e.target.value.toUpperCase())}
        />
        <input
          dir="ltr"
          className={cn(INPUT, "font-mono uppercase", !isHexColor(text) && "border-red-400")}
          value={text}
          maxLength={7}
          aria-label={label}
          onChange={(e) => {
            const v = e.target.value.startsWith("#") ? e.target.value : `#${e.target.value}`;
            setText(v);
            if (isHexColor(v)) onChange(v.toUpperCase());
          }}
          onBlur={() => setText(value)}
        />
      </div>
    </fieldset>
  );
}

/** A row of toggle buttons (alignment, direction, digits). */
export function Segmented<T extends string>({
  label,
  value,
  options,
  onChange,
  disabled,
  hideLabel,
}: {
  label: string;
  value: T;
  options: { value: T; label: ReactNode; aria?: string }[];
  onChange: (value: T) => void;
  disabled?: boolean;
  /** When a section title already says it. */
  hideLabel?: boolean;
}) {
  return (
    <fieldset className="text-xs" disabled={disabled}>
      <legend className={hideLabel ? "sr-only" : "mb-1 font-medium text-[var(--color-text)]"}>{label}</legend>
      <div className="inline-flex w-full overflow-hidden rounded-lg border border-input" role="group">
        {options.map((o) => (
          <button
            key={o.value}
            type="button"
            aria-pressed={value === o.value}
            aria-label={o.aria}
            className={cn(
              "flex flex-1 items-center justify-center gap-1 px-2 py-1.5 text-xs",
              value === o.value ? "bg-[var(--color-primary)] text-white" : "bg-white hover:bg-gray-50",
            )}
            onClick={() => onChange(o.value)}
          >
            {o.label}
          </button>
        ))}
      </div>
    </fieldset>
  );
}
