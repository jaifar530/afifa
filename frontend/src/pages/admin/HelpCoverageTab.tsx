// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-042 (plan 2.4.5): «تغطية الصفحات», the check of the «شرح بالفيديو»
// buttons: screens with no video per role, mappings to a screen that no
// longer exists, videos mapped to no screen, and mapped videos not shown.

import { useTranslation } from "react-i18next";
import { HELP_SCREENS, helpScreenName } from "../../data/helpScreens";
import type { AdminHelpVideo } from "../../data/helpVideos";
import { videoTitle } from "../../data/helpVideos";
import { coverage } from "./helpCoverage";

export function HelpCoverageTab({ videos, onEdit }: { videos: AdminHelpVideo[]; onEdit: (v: AdminHelpVideo) => void }) {
  const { t, i18n } = useTranslation();
  const lang = i18n.language;
  const c = coverage(HELP_SCREENS, videos);
  const byId = new Map(videos.map((v) => [v.id, v]));

  return (
    <div className="space-y-6" data-testid="help-coverage">
      <section className="space-y-2">
        <h2 className="text-base font-bold">{t("help.admin.coverage.bare", { count: c.bare.length })}</h2>
        <p className="text-sm text-[var(--color-text-muted)]">{t("help.admin.coverage.bareHint")}</p>
        <ul className="divide-y divide-[var(--border)] rounded-xl border border-[var(--border)] bg-[var(--color-surface)]">
          {c.bare.map((b) => (
            <li key={b.screen.key} className="flex flex-wrap items-center gap-x-3 gap-y-1 px-3 py-2 text-sm">
              <span className="min-w-0 flex-1 font-medium">{helpScreenName(b.screen.key, lang)}</span>
              <code className="text-xs text-[var(--color-text-muted)]" dir="ltr">
                {b.screen.key}
              </code>
              <span className="text-xs text-[var(--color-text-muted)]">
                {b.roles.map((r) => t(`help.audience.${r}`)).join("، ")}
              </span>
              {b.pending.length > 0 ? (
                <span className="rounded-full bg-amber-50 px-2 py-0.5 text-xs text-amber-800">
                  {t("help.admin.coverage.pending", { codes: b.pending.join(", ") })}
                </span>
              ) : null}
            </li>
          ))}
        </ul>
      </section>

      <section className="space-y-2">
        <h2 className="text-base font-bold">{t("help.admin.coverage.orphans", { count: c.orphans.length })}</h2>
        {c.orphans.length === 0 ? (
          <p className="text-sm text-[var(--color-text-muted)]">{t("help.admin.coverage.none")}</p>
        ) : (
          <ul className="space-y-1">
            {c.orphans.map((o) => (
              <li key={o.key} className="rounded-xl border border-red-300 bg-red-50 px-3 py-2 text-sm text-red-800">
                <code dir="ltr">{o.key}</code>
                {" · "}
                {o.videos.map((v, i) => (
                  <span key={v.id}>
                    {i > 0 ? "، " : null}
                    <button type="button" className="font-semibold underline" onClick={() => byId.get(v.id) && onEdit(byId.get(v.id)!)}>
                      {v.code}
                    </button>
                  </span>
                ))}
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="space-y-2">
        <h2 className="text-base font-bold">{t("help.admin.coverage.unmapped", { count: c.unmapped.length })}</h2>
        {c.unmapped.length === 0 ? (
          <p className="text-sm text-[var(--color-text-muted)]">{t("help.admin.coverage.none")}</p>
        ) : (
          <ul className="flex flex-wrap gap-2">
            {c.unmapped.map((v) => (
              <li key={v.id}>
                <button type="button" onClick={() => onEdit(v)} className="rounded-full border border-[var(--border)] px-3 py-1 text-sm hover:bg-[var(--color-primary-tint)]">
                  {v.code} · {videoTitle(v, lang)}
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>

      <section className="space-y-2">
        <h2 className="text-base font-bold">{t("help.admin.coverage.notShown", { count: c.notShown.length })}</h2>
        <p className="text-sm text-[var(--color-text-muted)]">{t("help.admin.coverage.notShownHint")}</p>
        {c.notShown.length === 0 ? (
          <p className="text-sm text-[var(--color-text-muted)]">{t("help.admin.coverage.none")}</p>
        ) : (
          <ul className="flex flex-wrap gap-2">
            {c.notShown.map((v) => (
              <li key={v.id}>
                <button type="button" onClick={() => onEdit(v)} className="rounded-full border border-[var(--border)] px-3 py-1 text-sm hover:bg-[var(--color-primary-tint)]">
                  {v.code} · {!v.file_key ? t("help.admin.status.noFile") : !v.file_present ? t("help.admin.status.fileMissing") : t("help.admin.status.hidden")}
                </button>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
