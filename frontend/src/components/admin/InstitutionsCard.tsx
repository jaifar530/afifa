// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-023: the admin card «الجامعات والكليات والمدارس» on /admin/settings:
// list (name, type, state, users), add, edit, enable/disable, delete (only
// when no user stores the institution). AF-024: each institution's
// university e-mail domains (shown on the row, edited with the names).

import { useState, type FormEvent } from "react";
import { useTranslation } from "react-i18next";
import { PageCard } from "../layout/PageCard";
import { Badge } from "../ui/Badge";
import { Button } from "../ui/Button";
import { cn } from "@/lib/utils";
import {
  INSTITUTION_KINDS,
  MAX_EMAIL_DOMAINS,
  institutionErrorKey,
  kindLabelKey,
  parseEmailDomains,
  useAdminInstitutions,
  useCreateInstitution,
  useDeleteInstitution,
  useUpdateInstitution,
  type AdminInstitution,
  type InstitutionKind,
} from "../../data/institutions";
import { VideoGuideButton } from "../help/VideoGuideButton";

const inputClass =
  "w-full min-w-0 rounded-xl border border-gray-200 bg-white px-3 py-2.5 text-sm text-[var(--color-text)]";
const labelClass = "mb-1 block text-sm font-medium text-[var(--color-text)]";

interface Draft {
  nameAr: string;
  nameEn: string;
  kind: InstitutionKind;
  /** AF-024: one domain per line. */
  domains: string;
}

type Message = { kind: "ok" | "error"; text: string };

/** Arabic name, English name and type (the add form and the inline edit form). */
function DraftFields({ idPrefix, draft, onChange }: { idPrefix: string; draft: Draft; onChange: (d: Draft) => void }) {
  const { t } = useTranslation();
  return (
    <div className="grid gap-3 sm:grid-cols-3">
      <div className="min-w-0">
        <label htmlFor={`${idPrefix}-name-ar`} className={labelClass}>
          {t("institutions.fields.nameAr")}
        </label>
        <input
          id={`${idPrefix}-name-ar`}
          type="text"
          dir="rtl"
          maxLength={120}
          value={draft.nameAr}
          onChange={(e) => onChange({ ...draft, nameAr: e.target.value })}
          className={inputClass}
        />
      </div>
      <div className="min-w-0">
        <label htmlFor={`${idPrefix}-name-en`} className={labelClass}>
          {t("institutions.fields.nameEn")}
        </label>
        <input
          id={`${idPrefix}-name-en`}
          type="text"
          dir="ltr"
          maxLength={120}
          value={draft.nameEn}
          onChange={(e) => onChange({ ...draft, nameEn: e.target.value })}
          className={inputClass}
        />
      </div>
      <div className="min-w-0">
        <label htmlFor={`${idPrefix}-kind`} className={labelClass}>
          {t("institutions.fields.kind")}
        </label>
        <select
          id={`${idPrefix}-kind`}
          value={draft.kind}
          onChange={(e) => onChange({ ...draft, kind: e.target.value as InstitutionKind })}
          className={inputClass}
        >
          {INSTITUTION_KINDS.map((kind) => (
            <option key={kind} value={kind}>
              {t(kindLabelKey(kind))}
            </option>
          ))}
        </select>
      </div>
      <div className="min-w-0 sm:col-span-3">
        <label htmlFor={`${idPrefix}-domains`} className={labelClass}>
          {t("institutions.fields.domains")}
        </label>
        <textarea
          id={`${idPrefix}-domains`}
          dir="ltr"
          rows={2}
          spellCheck={false}
          autoCapitalize="none"
          value={draft.domains}
          placeholder="example.edu"
          onChange={(e) => onChange({ ...draft, domains: e.target.value })}
          className={inputClass}
          style={{ textAlign: "left" }}
        />
        <p className="mt-1 text-xs text-[var(--color-text-muted)]">{t("institutions.fields.domainsHelp")}</p>
      </div>
    </div>
  );
}

/** The `institutions.errors.*` key of what is wrong with the draft, or null. */
function draftError(draft: Draft): string | null {
  const ar = draft.nameAr.trim().length;
  if (!(ar >= 2 && ar <= 120 && draft.nameEn.trim().length <= 120)) return "institutions.errors.invalid_name";
  const domains = parseEmailDomains(draft.domains);
  if (!domains) return "institutions.errors.invalid_domain";
  if (domains.length > MAX_EMAIL_DOMAINS) return "institutions.errors.too_many_domains";
  return null;
}

function InstitutionRow({
  row,
  busy,
  onSave,
  onToggle,
  onDelete,
  onInvalid,
}: {
  row: AdminInstitution;
  busy: boolean;
  onSave: (draft: Draft, done: () => void) => void;
  onToggle: () => void;
  onDelete: () => void;
  onInvalid: (key: string) => void;
}) {
  const { t, i18n } = useTranslation();
  const listSeparator = (i18n.language || "ar").startsWith("ar") ? "، " : ", ";
  const [draft, setDraft] = useState<Draft | null>(null);
  const [confirming, setConfirming] = useState(false);

  if (draft) {
    return (
      <li className="py-4" data-testid={`institution-row-${row.code}`}>
        <form
          onSubmit={(e) => {
            e.preventDefault();
            const invalid = draftError(draft);
            if (invalid) return onInvalid(invalid);
            onSave(draft, () => setDraft(null));
          }}
          className="space-y-3"
        >
          <DraftFields idPrefix={`institution-${row.code}`} draft={draft} onChange={setDraft} />
          <div className="flex flex-wrap gap-2">
            <Button type="submit" size="sm" disabled={busy}>
              {t("institutions.actions.save")}
            </Button>
            <Button type="button" size="sm" variant="ghost" onClick={() => setDraft(null)}>
              {t("institutions.actions.cancel")}
            </Button>
          </div>
        </form>
      </li>
    );
  }

  return (
    <li className="flex flex-wrap items-start justify-between gap-3 py-4" data-testid={`institution-row-${row.code}`}>
      <div className="min-w-0 flex-1 basis-48">
        <p className="break-words text-sm font-semibold text-[var(--color-text)]">{row.name_ar}</p>
        {row.name_en ? (
          <p className="break-words text-sm text-[var(--color-text-muted)]" dir="ltr" style={{ textAlign: "start" }}>
            {row.name_en}
          </p>
        ) : null}
        <div className="mt-2 flex flex-wrap items-center gap-2 text-xs text-[var(--color-text-muted)]">
          <Badge variant="gray">{t(kindLabelKey(row.kind))}</Badge>
          <span data-testid="institution-users-count">{t("institutions.usersCount", { count: row.users_count })}</span>
        </div>
        {row.enabled && (row.email_domains ?? []).length === 0 ? (
          // AF-024 B1a: an enabled institution without domains lets its students skip the check.
          <p
            role="note"
            className="mt-2 break-words rounded-md border border-amber-300 bg-amber-50 px-2 py-1 text-xs text-amber-900"
            data-testid="institution-domains-missing"
          >
            {t("institutions.domainsMissingWarning")}
          </p>
        ) : (
          <p className="mt-1 break-words text-xs text-[var(--color-text-muted)]" data-testid="institution-domains">
            {(row.email_domains ?? []).length > 0
              ? t("institutions.domainsList", {
                  domains: (row.email_domains ?? []).map((d) => `\u2066${d}\u2069`).join(listSeparator),
                })
              : t("institutions.domainsNone")}
          </p>
        )}
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <button
          type="button"
          role="switch"
          aria-checked={row.enabled}
          aria-label={t("institutions.toggleLabel", { name: row.name_ar })}
          data-testid={`institution-switch-${row.code}`}
          disabled={busy}
          onClick={onToggle}
          className={cn(
            "inline-flex shrink-0 items-center gap-2 rounded-full border px-3 py-1.5 text-sm font-medium transition disabled:opacity-60",
            row.enabled
              ? "border-[var(--color-primary)] bg-[var(--color-primary)] text-white"
              : "border-gray-200 bg-white text-[var(--color-text)]",
          )}
        >
          <span aria-hidden className={cn("h-2.5 w-2.5 rounded-full", row.enabled ? "bg-white" : "bg-gray-300")} />
          {row.enabled ? t("institutions.state.enabled") : t("institutions.state.disabled")}
        </button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          onClick={() =>
            setDraft({
              nameAr: row.name_ar,
              nameEn: row.name_en ?? "",
              kind: row.kind,
              domains: (row.email_domains ?? []).join("\n"),
            })
          }
        >
          {t("institutions.actions.edit")}
        </Button>
        {row.users_count === 0 ? (
          confirming ? (
            <>
              <Button type="button" size="sm" variant="danger" disabled={busy} onClick={onDelete}>
                {t("institutions.actions.confirmDelete")}
              </Button>
              <Button type="button" size="sm" variant="ghost" onClick={() => setConfirming(false)}>
                {t("institutions.actions.cancel")}
              </Button>
            </>
          ) : (
            <Button type="button" size="sm" variant="destructive" onClick={() => setConfirming(true)}>
              {t("institutions.actions.delete")}
            </Button>
          )
        ) : null}
      </div>
    </li>
  );
}

const EMPTY_DRAFT: Draft = { nameAr: "", nameEn: "", kind: "university", domains: "" };

export function InstitutionsCard() {
  const { t } = useTranslation();
  const query = useAdminInstitutions();
  const [message, setMessage] = useState<Message | null>(null);
  const [draft, setDraft] = useState<Draft>(EMPTY_DRAFT);
  const [addEnabled, setAddEnabled] = useState(true);

  const fail = (text: string) => setMessage({ kind: "error", text });
  // Clear Arabic messages for the known refusals (duplicate, in use, last enabled...).
  const failWith = (message: string, err: unknown) => {
    const key = institutionErrorKey(err);
    fail(key ? t(key) : message || t("institutions.errors.generic"));
  };
  const create = useCreateInstitution({
    onSuccess: () => {
      setMessage({ kind: "ok", text: t("institutions.messages.added") });
      setDraft(EMPTY_DRAFT);
      setAddEnabled(true);
    },
    onError: failWith,
  });
  const update = useUpdateInstitution({
    onSuccess: () => setMessage({ kind: "ok", text: t("institutions.messages.saved") }),
    onError: failWith,
  });
  const remove = useDeleteInstitution({
    onSuccess: () => setMessage({ kind: "ok", text: t("institutions.messages.deleted") }),
    onError: failWith,
  });
  const busy = create.isPending || update.isPending || remove.isPending;
  const invalid = (key: string) => fail(t(key));

  function add(e: FormEvent) {
    e.preventDefault();
    if (busy) return;
    const problem = draftError(draft);
    if (problem) return invalid(problem);
    setMessage(null);
    create.mutate({
      name_ar: draft.nameAr.trim(),
      name_en: draft.nameEn.trim() || null,
      kind: draft.kind,
      enabled: addEnabled,
      email_domains: parseEmailDomains(draft.domains) ?? [],
    });
  }

  return (
    <PageCard className="mt-6" data-testid="institutions-card">
      <div className="flex items-center gap-2">
        <h2 className="text-base font-semibold text-[var(--color-text)]">{t("institutions.title")}</h2>
        {/* AF-042 */}
        <VideoGuideButton screen="admin-settings#institutions" compact />
      </div>
      <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("institutions.subtitle")}</p>

      {query.isError ? (
        <div className="mt-4">
          <p className="text-sm text-red-600" role="alert">
            {t("institutions.loadError")}
          </p>
          <Button type="button" variant="outline" className="mt-3" onClick={() => void query.refetch()}>
            {t("admin.dashboard.retry")}
          </Button>
        </div>
      ) : query.data ? (
        query.data.length === 0 ? (
          <p className="mt-4 text-sm text-[var(--color-text-muted)]">{t("institutions.empty")}</p>
        ) : (
          <ul className="mt-2 divide-y divide-gray-100">
            {query.data.map((row) => (
              <InstitutionRow
                key={row.code}
                row={row}
                busy={busy}
                onInvalid={invalid}
                onSave={(d, done) => {
                  setMessage(null);
                  update.mutate(
                    {
                      code: row.code,
                      patch: {
                        name_ar: d.nameAr.trim(),
                        name_en: d.nameEn.trim(),
                        kind: d.kind,
                        email_domains: parseEmailDomains(d.domains) ?? [],
                      },
                    },
                    { onSuccess: done },
                  );
                }}
                onToggle={() => {
                  setMessage(null);
                  update.mutate({ code: row.code, patch: { enabled: !row.enabled } });
                }}
                onDelete={() => {
                  setMessage(null);
                  remove.mutate(row.code);
                }}
              />
            ))}
          </ul>
        )
      ) : (
        <p className="mt-4 text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      )}

      {query.data && query.data.some((r) => r.users_count > 0) ? (
        <p className="mt-2 text-xs text-[var(--color-text-muted)]">{t("institutions.actions.deleteHint")}</p>
      ) : null}

      {message ? (
        <p
          className={cn("mt-4 text-sm", message.kind === "ok" ? "text-[var(--color-primary)]" : "text-red-600")}
          role={message.kind === "ok" ? "status" : "alert"}
          data-testid="institutions-message"
        >
          {message.text}
        </p>
      ) : null}

      <form onSubmit={add} className="mt-6 space-y-3 border-t border-gray-100 pt-4" data-testid="institution-add-form">
        <h3 className="text-sm font-semibold text-[var(--color-text)]">{t("institutions.actions.addTitle")}</h3>
        <DraftFields idPrefix="institution-new" draft={draft} onChange={setDraft} />
        <label className="flex items-center gap-2 text-sm text-[var(--color-text)]">
          <input
            id="institution-new-enabled"
            type="checkbox"
            checked={addEnabled}
            onChange={(e) => setAddEnabled(e.target.checked)}
            className="h-4 w-4"
          />
          {t("institutions.fields.enabled")}
        </label>
        <Button type="submit" size="sm" disabled={busy}>
          {t("institutions.actions.add")}
        </Button>
      </form>
    </PageCard>
  );
}
