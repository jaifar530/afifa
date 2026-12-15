// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: «الشهادات» (`/admin/certificates`, `certificate_templates`). Tab
// «القوالب»: cards with a thumbnail, name, kind, status and count issued; new
// from a starter (created by the server), duplicate, publish, archive,
// delete. Tab «الشهادات الصادرة» (`certificates_all`): every certificate.

import { useState } from "react";
import { Link, useNavigate, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Archive, Copy, FilePlus2, Palette, Plus, Send, Trash2 } from "lucide-react";
import { cn } from "@/lib/utils";
import { PageShell } from "../../../components/layout/PageShell";
import { Button } from "../../../components/ui/Button";
import { EmptyState } from "../../../components/ui/EmptyState";
import { Modal } from "../../../components/ui/Modal";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "../../../components/ui/tabs";
import { AuthedImage } from "../../../components/certificates/AuthedImage";
import { TemplateStatusBadge } from "../../../components/certificates/CertificateStatusBadge";
import { IssuedCertificatesList } from "../../../components/certificates/IssuedCertificatesList";
import {
  createTemplateFromStarter,
  deleteTemplate,
  templateAction,
  useCertificateTemplates,
} from "../../../data/certificates";
import { useAuthStore } from "../../../stores/authStore";
import { can } from "../../../lib/permissions";
import { certificateKeys } from "../../../lib/queryKeys";
import { certificateErrorMessage } from "../../../lib/certificateErrors";
import { formatIssuedOn, kindLabel } from "../../../lib/certificateFormat";
import {
  CERTIFICATE_KINDS,
  STARTER_KEYS,
  type CertificateKind,
  type StarterKey,
  type TemplateListItem,
} from "../../../lib/certificates";

const FIELD =
  "h-11 w-full rounded-xl border border-input bg-[var(--color-surface)] px-3.5 text-base outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/50 md:text-sm";

function NewTemplateDialog({ open, onClose }: { open: boolean; onClose: () => void }) {
  const { t } = useTranslation();
  const navigate = useNavigate();
  const qc = useQueryClient();
  const [starter, setStarter] = useState<StarterKey>("classic");
  const [name, setName] = useState("");
  const [kind, setKind] = useState<CertificateKind>("completion");
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function submit() {
    if (!name.trim()) {
      setError(t("certificates.templates.nameRequired"));
      return;
    }
    setBusy(true);
    setError(null);
    try {
      const created = await createTemplateFromStarter({ starter, name: name.trim(), kind });
      await qc.invalidateQueries({ queryKey: certificateKeys.templates() });
      onClose();
      void navigate(`/admin/certificates/templates/${created.id}`);
    } catch (err) {
      setError(certificateErrorMessage(t, err));
    } finally {
      setBusy(false);
    }
  }

  return (
    <Modal open={open} title={t("certificates.templates.newTitle")} onClose={onClose} contentClassName="sm:max-w-2xl">
      <form
        className="space-y-4"
        onSubmit={(e) => {
          e.preventDefault();
          void submit();
        }}
      >
        <fieldset>
          <legend className="mb-2 text-sm font-medium">{t("certificates.templates.starter")}</legend>
          <div className="grid gap-2 sm:grid-cols-3">
            {STARTER_KEYS.map((key) => (
              <label
                key={key}
                className={cn(
                  "flex cursor-pointer flex-col gap-1 rounded-xl border p-3 text-sm",
                  starter === key ? "border-[var(--color-primary)] bg-[var(--color-primary-tint)]" : "border-gray-200",
                )}
              >
                <span className="flex items-center gap-2 font-semibold">
                  <input
                    type="radio"
                    name="starter"
                    value={key}
                    checked={starter === key}
                    onChange={() => setStarter(key)}
                    className="accent-[var(--color-primary)]"
                  />
                  {t(`certificates.starters.${key}.title`)}
                </span>
                <span className="text-xs text-[var(--color-text-muted)]">{t(`certificates.starters.${key}.description`)}</span>
              </label>
            ))}
          </div>
        </fieldset>
        <label className="block text-sm">
          <span className="mb-1.5 block font-medium">{t("certificates.templates.name")}</span>
          <input
            className={FIELD}
            value={name}
            maxLength={120}
            placeholder={t("certificates.templates.namePlaceholder")}
            onChange={(e) => setName(e.target.value)}
          />
        </label>
        <label className="block text-sm">
          <span className="mb-1.5 block font-medium">{t("certificates.templates.kind")}</span>
          <select className={FIELD} value={kind} onChange={(e) => setKind(e.target.value as CertificateKind)}>
            {CERTIFICATE_KINDS.map((k) => (
              <option key={k} value={k}>
                {kindLabel(t, k)}
              </option>
            ))}
          </select>
        </label>
        {error ? (
          <p className="text-sm text-red-600" role="alert">
            {error}
          </p>
        ) : null}
        <div className="flex justify-end">
          <Button type="submit" loading={busy}>
            {t("certificates.templates.create")}
          </Button>
        </div>
      </form>
    </Modal>
  );
}

type Confirm = { kind: "delete" | "archive"; template: TemplateListItem } | null;

function TemplateCard({
  template,
  busy,
  onAction,
  onConfirm,
}: {
  template: TemplateListItem;
  busy: boolean;
  onAction: (template: TemplateListItem, action: "publish" | "duplicate") => void;
  onConfirm: (c: NonNullable<Confirm>) => void;
}) {
  const { t, i18n } = useTranslation();
  return (
    <li
      className="flex min-w-0 flex-col overflow-hidden rounded-2xl border border-gray-100 bg-[var(--color-surface)] shadow-sm"
      data-testid={`template-card-${template.id}`}
    >
      <Link to={`/admin/certificates/templates/${template.id}`} className="block" tabIndex={-1} aria-hidden>
        <AuthedImage
          path={`certificate-templates/${template.id}/thumb.png`}
          params={{ v: template.version }}
          alt={t("certificates.templates.thumbAlt", { name: template.name })}
          className="aspect-[297/210] w-full border-b border-gray-100"
        />
      </Link>
      <div className="flex flex-1 flex-col gap-2 p-4">
        <div className="flex items-start justify-between gap-2">
          <h3 className="min-w-0 font-semibold text-[var(--color-text)]">{template.name}</h3>
          <TemplateStatusBadge status={template.status} />
        </div>
        <p className="text-sm text-[var(--color-text-muted)]">{kindLabel(t, template.kind)}</p>
        <p className="text-sm text-[var(--color-text)]">
          {t("certificates.templates.issuedCount", { count: template.issued_count })}
        </p>
        <div className="flex flex-wrap gap-2 text-xs text-[var(--color-text-muted)]">
          {template.teachers_can_issue ? (
            <span className="rounded-full border border-[var(--color-primary-light)] px-2 py-0.5 text-[var(--color-primary)]">
              {t("certificates.templates.teachersCanIssue")}
            </span>
          ) : null}
          {template.updated_at ? (
            <span>{t("certificates.templates.updated", { date: formatIssuedOn(template.updated_at, i18n.language) })}</span>
          ) : null}
        </div>
        <div className="mt-auto flex flex-wrap gap-2 pt-2">
          <Button asChild size="xs">
            <Link to={`/admin/certificates/templates/${template.id}`}>
              <Palette aria-hidden />
              {t("certificates.templates.edit")}
            </Link>
          </Button>
          <Button type="button" variant="outline" size="xs" disabled={busy} onClick={() => onAction(template, "duplicate")}>
            <Copy aria-hidden />
            {t("certificates.templates.duplicate")}
          </Button>
          {template.status !== "published" ? (
            <Button type="button" variant="outline" size="xs" disabled={busy} onClick={() => onAction(template, "publish")}>
              <Send aria-hidden />
              {t("certificates.templates.publish")}
            </Button>
          ) : (
            <Button
              type="button"
              variant="outline"
              size="xs"
              disabled={busy}
              onClick={() => onConfirm({ kind: "archive", template })}
            >
              <Archive aria-hidden />
              {t("certificates.templates.archive")}
            </Button>
          )}
          {template.issued_count === 0 ? (
            <Button
              type="button"
              variant="destructive"
              size="xs"
              disabled={busy}
              onClick={() => onConfirm({ kind: "delete", template })}
            >
              <Trash2 aria-hidden />
              {t("certificates.templates.delete")}
            </Button>
          ) : null}
        </div>
      </div>
    </li>
  );
}

function TemplatesTab() {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const templates = useCertificateTemplates();
  const [newOpen, setNewOpen] = useState(false);
  const [confirm, setConfirm] = useState<Confirm>(null);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);

  async function run(template: TemplateListItem, action: "publish" | "duplicate" | "archive" | "delete") {
    setBusyId(template.id);
    setError(null);
    setMessage(null);
    try {
      if (action === "delete") await deleteTemplate(template.id);
      else await templateAction(template.id, action);
      await qc.invalidateQueries({ queryKey: certificateKeys.templates() });
      const doneKey = {
        publish: "publishedDone",
        duplicate: "duplicatedDone",
        archive: "archivedDone",
        delete: "deletedDone",
      }[action];
      setMessage(t(`certificates.templates.${doneKey}`, { name: template.name }));
    } catch (err) {
      setError(certificateErrorMessage(t, err));
    } finally {
      setBusyId(null);
      setConfirm(null);
    }
  }

  const items = templates.data ?? [];

  return (
    <div className="space-y-4">
      <div className="flex flex-wrap justify-end gap-2">
        <Button type="button" onClick={() => setNewOpen(true)}>
          <Plus aria-hidden />
          {t("certificates.templates.new")}
        </Button>
      </div>
      {message ? (
        <p className="rounded-xl border border-[#1B5E20]/20 bg-[#E8F5E9] px-4 py-2 text-sm text-[#1B5E20]" role="status">
          {message}
        </p>
      ) : null}
      {error ? (
        <p className="rounded-xl border border-red-200 bg-red-50 px-4 py-2 text-sm text-red-700" role="alert">
          {error}
        </p>
      ) : null}
      {templates.isError ? (
        <p className="text-sm text-red-600" role="alert">
          {certificateErrorMessage(t, templates.error)}
        </p>
      ) : templates.isLoading ? (
        <div className="h-40 animate-pulse rounded-2xl bg-gray-100" aria-busy />
      ) : items.length === 0 ? (
        <EmptyState
          title={t("certificates.templates.empty")}
          description={t("certificates.templates.emptyHint")}
          primaryAction={{ label: t("certificates.templates.new"), onClick: () => setNewOpen(true) }}
        />
      ) : (
        <ul className="grid gap-4 sm:grid-cols-2 xl:grid-cols-3">
          {items.map((tpl) => (
            <TemplateCard
              key={tpl.id}
              template={tpl}
              busy={busyId === tpl.id}
              onAction={(template, action) => void run(template, action)}
              onConfirm={setConfirm}
            />
          ))}
        </ul>
      )}

      <NewTemplateDialog open={newOpen} onClose={() => setNewOpen(false)} />

      <Modal
        open={!!confirm}
        title={confirm?.kind === "delete" ? t("certificates.templates.deleteTitle") : t("certificates.templates.archive")}
        onClose={() => setConfirm(null)}
      >
        {confirm ? (
          <div className="space-y-4">
            <p className="text-sm">
              {confirm.kind === "delete"
                ? t("certificates.templates.deleteConfirm", { name: confirm.template.name })
                : t("certificates.templates.archiveConfirm", { name: confirm.template.name })}
            </p>
            <div className="flex justify-end gap-2">
              <Button type="button" variant="outline" onClick={() => setConfirm(null)}>
                {t("certificates.revoke.cancel")}
              </Button>
              <Button
                type="button"
                variant={confirm.kind === "delete" ? "danger" : "primary"}
                loading={busyId === confirm.template.id}
                onClick={() => void run(confirm.template, confirm.kind)}
              >
                {confirm.kind === "delete" ? t("certificates.templates.delete") : t("certificates.templates.archive")}
              </Button>
            </div>
          </div>
        ) : null}
      </Modal>
    </div>
  );
}

export function AdminCertificatesPage() {
  const { t } = useTranslation();
  const user = useAuthStore((s) => s.user);
  const [params, setParams] = useSearchParams();
  const seesAll = can(user, "certificates_all");
  const tab = params.get("tab") === "issued" && seesAll ? "issued" : "templates";
  const templates = useCertificateTemplates();

  return (
    <PageShell
      helpScreen="certificates-admin"
      title={t("certificates.admin.title")}
      description={t("certificates.admin.description")}
      actions={
        can(user, "certificates_issue") ? (
          <Button asChild variant="secondary">
            <Link to="/certificates/issue">
              <FilePlus2 aria-hidden />
              {t("certificates.admin.issueButton")}
            </Link>
          </Button>
        ) : null
      }
    >
      <Tabs
        value={tab}
        onValueChange={(v) => setParams(v === "issued" ? { tab: "issued" } : {}, { replace: true })}
        className="space-y-4"
      >
        <TabsList className="h-10 w-full max-w-md">
          <TabsTrigger value="templates" className="text-sm">
            {t("certificates.admin.tabTemplates")}
          </TabsTrigger>
          {seesAll ? (
            <TabsTrigger value="issued" className="text-sm">
              {t("certificates.admin.tabIssued")}
            </TabsTrigger>
          ) : null}
        </TabsList>
        <TabsContent value="templates">
          <TemplatesTab />
        </TabsContent>
        {seesAll ? (
          <TabsContent value="issued">
            <IssuedCertificatesList mode="all" userId={user?.id ?? null} templates={templates.data ?? []} />
          </TabsContent>
        ) : null}
      </Tabs>
    </PageShell>
  );
}
