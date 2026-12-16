// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-050 (plan 4.3): «ابدئي من هنا», the first block of a home page while a
// first step is open. A numbered list (it holds at 360 px): done steps ticked,
// the next one with the card's only button, open ones as links, locked ones
// with their reason. Folding keeps one line; nothing when every step is done.

import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Check, ChevronDown, ChevronUp, Lock } from "lucide-react";
import { cn } from "@/lib/utils";
import { Button } from "../ui/Button";
import { VideoGuideButton } from "../help/VideoGuideButton";
import type { Step } from "../../lib/firstSteps";
import type { StartHereState } from "../../hooks/useStartHere";

function StepMark({ step, n }: { step: Step; n: number }) {
  const base = "flex size-8 shrink-0 items-center justify-center rounded-full text-sm font-bold tabular-nums";
  if (step.state === "done")
    return (
      <span className={cn(base, "bg-[var(--color-primary)] text-white")} aria-hidden>
        <Check className="size-4" />
      </span>
    );
  if (step.state === "locked")
    return (
      <span className={cn(base, "border border-gray-200 bg-gray-50 text-[var(--color-text-muted)]")} aria-hidden>
        <Lock className="size-3.5" />
      </span>
    );
  if (step.state === "next")
    return (
      <span className={cn(base, "bg-[var(--color-gold)] text-[#1A1A1A]")} aria-hidden>
        {n}
      </span>
    );
  return (
    <span className={cn(base, "border-2 border-[var(--color-primary)] text-[var(--color-primary)]")} aria-hidden>
      {n}
    </span>
  );
}

export function StartHereCard({ state }: { state: StartHereState }) {
  const { t } = useTranslation();
  const { result, visible, folded } = state;
  if (!visible || !result) return null;
  const { steps, links, waiting } = result;
  const total = steps.length;
  const doneCount = steps.filter((s) => s.state === "done").length;
  const current = steps.find((s) => s.state === "next") ?? steps.find((s) => s.state !== "done") ?? null;
  const progress = t("guidance.card.progress", { done: doneCount, total });
  const headingId = "start-here-title";

  if (folded) {
    return (
      <section
        className="flex flex-wrap items-center justify-between gap-3 rounded-2xl border border-[var(--color-primary)]/20 bg-[var(--color-surface)] px-4 py-3 shadow-sm"
        aria-labelledby={headingId}
        data-testid="start-here"
        data-folded="true"
      >
        <p className="min-w-0 text-sm text-[var(--color-text)]">
          <span id={headingId} className="font-bold">
            {t("guidance.card.title")}
          </span>
          <span className="text-[var(--color-text-muted)]"> · {progress}</span>
          {current ? (
            <span className="text-[var(--color-text-muted)]">
              {" "}
              · {t("guidance.card.current", { step: t(current.titleKey) })}
            </span>
          ) : null}
        </p>
        <Button type="button" variant="ghost" size="sm" aria-expanded={false} onClick={state.unfold}>
          {t("guidance.card.show")}
          <ChevronDown aria-hidden />
        </Button>
      </section>
    );
  }

  return (
    <section
      className="rounded-2xl border border-[var(--color-primary)]/25 bg-[var(--color-surface)] p-4 shadow-sm sm:p-6"
      aria-labelledby={headingId}
      data-testid="start-here"
    >
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="min-w-0">
          <h2 id={headingId} className="text-lg font-bold text-[var(--color-text)] sm:text-xl">
            {t("guidance.card.title")}
          </h2>
          <p className="mt-0.5 text-sm font-semibold text-[var(--color-primary)]">{progress}</p>
        </div>
        <Button type="button" variant="ghost" size="sm" aria-expanded onClick={state.fold}>
          {t("guidance.card.hide")}
          <ChevronUp aria-hidden />
        </Button>
      </div>
      <div
        className="mt-3 h-2 overflow-hidden rounded-full bg-gray-100"
        role="progressbar"
        aria-valuemin={0}
        aria-valuemax={total}
        aria-valuenow={doneCount}
        aria-label={progress}
      >
        <div
          className="h-full rounded-full bg-[var(--color-primary)] transition-[width] duration-300"
          style={{ width: `${total ? (doneCount / total) * 100 : 0}%` }}
        />
      </div>

      <ol className="mt-5 space-y-4">
        {steps.map((step, i) => {
          const note = step.noteKey ? t(step.noteKey, step.noteParams) : null;
          const title = t(step.titleKey);
          return (
            <li
              key={step.id}
              className={cn(
                "flex items-start gap-3",
                step.state === "next" && "rounded-xl bg-[var(--color-primary)]/[0.06] p-3 -mx-1",
              )}
              aria-current={step.state === "next" ? "step" : undefined}
              data-step={step.id}
              data-state={step.state}
            >
              <StepMark step={step} n={i + 1} />
              <div className="min-w-0 flex-1">
                <p
                  className={cn(
                    "text-sm leading-snug sm:text-base",
                    step.state === "next" && "font-bold text-[var(--color-text)]",
                    step.state === "open" && "font-semibold",
                    step.state === "done" && "text-[var(--color-text-muted)]",
                    step.state === "locked" && "text-[var(--color-text-muted)]",
                  )}
                >
                  <span className="sr-only">{t(`guidance.card.state.${step.state}`)}: </span>
                  {step.state === "open" && step.action ? (
                    <Link to={step.action.to} className="text-[var(--color-primary)] underline-offset-4 hover:underline">
                      {title}
                    </Link>
                  ) : (
                    title
                  )}
                </p>
                {note ? (
                  <p className="mt-0.5 break-words text-sm leading-snug text-[var(--color-text-muted)]">{note}</p>
                ) : null}
                {step.state === "next" && step.action ? (
                  <div className="mt-3 flex flex-wrap items-center gap-2">
                    <Button asChild size="sm" className="h-auto min-h-9 whitespace-normal py-2">
                      <Link to={step.action.to}>{t(step.action.labelKey)}</Link>
                    </Button>
                    {step.helpScreen ? <VideoGuideButton screen={step.helpScreen} /> : null}
                  </div>
                ) : null}
              </div>
            </li>
          );
        })}
      </ol>

      {!steps.some((s) => s.state === "next") ? (
        <div className="mt-4 flex flex-wrap items-center gap-3 border-t border-gray-100 pt-4">
          <p className="text-sm font-semibold text-[var(--color-text)]">{t("guidance.card.waiting")}</p>
          {waiting ? (
            <Button asChild variant="secondary" size="sm" className="h-auto min-h-9 whitespace-normal py-2">
              <Link to={waiting.to}>{t(waiting.labelKey)}</Link>
            </Button>
          ) : null}
        </div>
      ) : null}

      {links.length > 0 ? (
        <nav className="mt-4 border-t border-gray-100 pt-3" aria-label={t("guidance.card.links")}>
          <p className="text-xs font-semibold text-[var(--color-text-muted)]">{t("guidance.card.links")}</p>
          <ul className="mt-1 flex flex-wrap gap-x-4 gap-y-1">
            {links.map((l) => (
              <li key={l.to + l.labelKey}>
                <Link to={l.to} className="text-sm text-[var(--color-primary)] underline-offset-4 hover:underline">
                  {t(l.labelKey)}
                </Link>
              </li>
            ))}
          </ul>
        </nav>
      ) : null}
    </section>
  );
}
