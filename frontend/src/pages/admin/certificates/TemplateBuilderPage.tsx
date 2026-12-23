// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: the certificate builder (`/admin/certificates/templates/:id`, plan
// section 5). Toolbar, elements list, canvas (the server's render with an
// overlay of boxes) and properties. Every change updates the local document
// at once; the preview follows 250 ms later and the draft is saved 2 s after
// the last change. Below 1024 px it says «مصمّم الشهادات يعمل على الحاسوب».

import { useCallback, useEffect, useMemo, useReducer, useRef, useState } from "react";
import { Link, useParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { ArrowRight, FileDown, Monitor, Redo2, Send, Undo2, UserRound, X } from "lucide-react";
import { cn } from "@/lib/utils";
import { Button } from "../../../components/ui/Button";
import { useSidebar } from "../../../components/ui/sidebar";
import { TemplateStatusBadge } from "../../../components/certificates/CertificateStatusBadge";
import { BuilderCanvas } from "../../../components/certificates/builder/BuilderCanvas";
import { ElementList, type AddKind } from "../../../components/certificates/builder/ElementList";
import { PropertiesPanel } from "../../../components/certificates/builder/PropertiesPanel";
import { AssetPicker } from "../../../components/certificates/builder/AssetPicker";
import { StudentSamplePicker } from "../../../components/certificates/builder/StudentSamplePicker";
import { elementWarnings } from "../../../components/certificates/builder/elementMeta";
import { INPUT } from "../../../components/certificates/builder/fields";
import {
  downloadTemplatePreviewPdf,
  templateAction,
  useCertificateFonts,
  useCertificateTemplate,
} from "../../../data/certificates";
import { useMinWidth } from "../../../hooks/useMinWidth";
import { useTemplatePreview } from "../../../hooks/useTemplatePreview";
import { useTemplateAutosave, type SaveState } from "../../../hooks/useTemplateAutosave";
import { builderReducer, initialBuilderState } from "../../../lib/certificateBuilder";
import { certificateErrorMessage } from "../../../lib/certificateErrors";
import { certificateKeys } from "../../../lib/queryKeys";
import { useRoleSettings } from "../../../data/roleSettings";
import { kindLabel } from "../../../lib/certificateFormat";
import {
  CERTIFICATE_KINDS,
  emptyDoc,
  newImageElement,
  newLineElement,
  newQrElement,
  newTextElement,
  PAGE_PRESET_KEYS,
  PAGE_PRESETS,
  pagePresetOf,
  type CertificateAsset,
  type CertificateElement,
  type CertificateKind,
  type ImageElement,
  type ImageRole,
  type TemplateStatus,
} from "../../../lib/certificates";
import { VideoGuideButton } from "../../../components/help/VideoGuideButton";

export const BUILDER_MIN_WIDTH = 1024;

function NarrowNotice() {
  const { t } = useTranslation();
  return (
    <div className="mx-auto flex max-w-md flex-col items-center gap-4 rounded-2xl bg-[var(--color-surface)] p-8 text-center shadow-sm" data-testid="builder-narrow">
      <Monitor className="size-12 text-[var(--color-primary)]" aria-hidden />
      <h1 className="text-xl font-bold">{t("certificates.builder.narrow")}</h1>
      <p className="text-sm text-[var(--color-text-muted)]">{t("certificates.builder.narrowHint")}</p>
      <Button asChild variant="outline">
        <Link to="/admin/certificates">{t("certificates.builder.back")}</Link>
      </Button>
    </div>
  );
}

function SaveIndicator({ state, onRetry }: { state: SaveState; onRetry: () => void }) {
  const { t } = useTranslation();
  const label = {
    saved: t("certificates.builder.save.saved"),
    dirty: t("certificates.builder.save.dirty"),
    saving: t("certificates.builder.save.saving"),
    error: t("certificates.builder.save.error"),
    conflict: t("certificates.builder.save.error"),
  }[state];
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1.5 text-xs",
        state === "saved" && "text-[#1B5E20]",
        (state === "dirty" || state === "saving") && "text-[var(--color-text-muted)]",
        (state === "error" || state === "conflict") && "text-red-700",
      )}
      role="status"
      data-testid="save-state"
      data-state={state}
    >
      <span className={cn("size-2 rounded-full", state === "saved" ? "bg-[#4CAF50]" : state === "error" || state === "conflict" ? "bg-red-500" : "bg-gray-400")} />
      {label}
      {state === "error" ? (
        <button type="button" className="underline" onClick={onRetry}>
          {t("certificates.builder.save.retry")}
        </button>
      ) : null}
    </span>
  );
}

/** While the builder is open the app sidebar is folded, so the canvas has room. */
function useFoldSidebar() {
  const sidebar = useSidebarSafe();
  useEffect(() => {
    if (!sidebar) return;
    const was = sidebar.open;
    if (was) sidebar.setOpen(false);
    return () => {
      if (was) sidebar.setOpen(true);
    };
  }, []);
}

function useSidebarSafe() {
  try {
    return useSidebar();
  } catch {
    return null;
  }
}

function Builder({ id }: { id: string }) {
  const { t } = useTranslation();
  const qc = useQueryClient();
  const templateQuery = useCertificateTemplate(id);
  const fonts = useCertificateFonts();
  const [state, dispatch] = useReducer(builderReducer, emptyDoc(), initialBuilderState);
  const [loaded, setLoaded] = useState(false);
  const [name, setName] = useState("");
  const [kind, setKind] = useState<CertificateKind>("completion");
  const [teachersCanIssue, setTeachersCanIssue] = useState(false);
  // AF-047: while «الأميرات يُصدرن الشهادات» is off, «يمكن للأميرات الإصدار
  // من هذا القالب» has no effect; the properties panel says so.
  const roleSettings = useRoleSettings();
  const teachersIssueOff =
    roleSettings.data?.switches?.find((sw) => sw.key === "teacher_issue_certificates")?.enabled === false;
  const [status, setStatus] = useState<TemplateStatus>("draft");
  const [metaRevision, setMetaRevision] = useState(0);
  const [longName, setLongName] = useState(false);
  const [sample, setSample] = useState<{ id: string; name: string } | null>(null);
  const [studentPickerOpen, setStudentPickerOpen] = useState(false);
  const [assetPicker, setAssetPicker] = useState<{ use: "background" | "image"; role?: ImageRole; replace?: string } | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [actionError, setActionError] = useState<string | null>(null);
  const [busy, setBusy] = useState<"publish" | "pdf" | null>(null);
  useFoldSidebar();

  const revision = state.revision + metaRevision;
  const autosave = useTemplateAutosave({
    templateId: id,
    body: loaded ? { name: name.trim() || "—", kind, teachers_can_issue: teachersCanIssue, doc: state.doc } : null,
    revision,
    initialVersion: templateQuery.data?.version ?? null,
    onSaved: (saved) => setStatus(saved.status),
  });
  const resetAutosave = autosave.reset;

  // Load the template once.
  useEffect(() => {
    const tpl = templateQuery.data;
    if (!tpl || loaded) return;
    dispatch({ type: "load", doc: tpl.doc });
    setName(tpl.name);
    setKind(tpl.kind);
    setTeachersCanIssue(tpl.teachers_can_issue);
    setStatus(tpl.status);
    setMetaRevision(0);
    resetAutosave(0, tpl.version);
    setLoaded(true);
  }, [templateQuery.data, loaded, resetAutosave]);

  const preview = useTemplatePreview(loaded ? state.doc : null, {
    longName,
    sampleStudentId: sample?.id ?? null,
    enabled: loaded,
  });
  const boxes = preview.result?.boxes ?? [];
  const boxById = useMemo(() => new Map(boxes.map((b) => [b.id, b])), [boxes]);
  const renderedById = useMemo(
    () => new Map((preview.renderedDoc?.elements ?? []).map((e) => [e.id, e])),
    [preview.renderedDoc],
  );
  const warningsFor = useCallback(
    (el: CertificateElement) => {
      const rendered = renderedById.get(el.id);
      // Only warnings about the element as it is now.
      if (!rendered || JSON.stringify(rendered) !== JSON.stringify(el)) return [];
      return elementWarnings(t, el, boxById.get(el.id));
    },
    [t, boxById, renderedById],
  );

  const selected = state.doc.elements.find((e) => e.id === state.selectedId) ?? null;
  const meta = (fn: () => void) => {
    fn();
    setMetaRevision((r) => r + 1);
  };

  function add(kindToAdd: AddKind) {
    if (kindToAdd === "text") dispatch({ type: "add", element: newTextElement(state.doc, t("certificates.builder.newText")) });
    else if (kindToAdd === "qr") dispatch({ type: "add", element: newQrElement(state.doc) });
    else if (kindToAdd === "line") dispatch({ type: "add", element: newLineElement(state.doc) });
    else setAssetPicker({ use: "image", role: kindToAdd });
  }

  function onAsset(asset: CertificateAsset) {
    const picker = assetPicker;
    setAssetPicker(null);
    if (!picker) return;
    if (picker.use === "background") {
      dispatch({
        type: "page",
        patch: { background: { asset_id: asset.id, fit: state.doc.page.background?.fit ?? "cover" } },
      });
    } else if (picker.replace) {
      dispatch({ type: "update", id: picker.replace, patch: { asset_id: asset.id } });
    } else {
      dispatch({ type: "add", element: newImageElement(state.doc, picker.role ?? "image", asset) });
    }
  }

  // Keyboard: arrows nudge 0.5 mm (Shift 5 mm), Delete removes, Ctrl+Z / Ctrl+Y.
  const stateRef = useRef(state);
  stateRef.current = state;
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      const target = e.target;
      if (
        target instanceof HTMLElement &&
        (target.closest("input, textarea, select, [contenteditable=true]") || target.isContentEditable)
      ) {
        return;
      }
      if (document.querySelector("[role=dialog]")) return;
      const mod = e.ctrlKey || e.metaKey;
      if (mod && e.key.toLowerCase() === "z") {
        e.preventDefault();
        dispatch({ type: e.shiftKey ? "redo" : "undo" });
        return;
      }
      if (mod && e.key.toLowerCase() === "y") {
        e.preventDefault();
        dispatch({ type: "redo" });
        return;
      }
      const id = stateRef.current.selectedId;
      if (!id) return;
      const step = e.shiftKey ? 5 : 0.5;
      const moves: Record<string, [number, number]> = {
        ArrowLeft: [-step, 0],
        ArrowRight: [step, 0],
        ArrowUp: [0, -step],
        ArrowDown: [0, step],
      };
      if (moves[e.key]) {
        e.preventDefault();
        const [dx, dy] = moves[e.key]!;
        dispatch({ type: "nudge", id, dx, dy });
      } else if (e.key === "Delete" || e.key === "Backspace") {
        e.preventDefault();
        dispatch({ type: "delete", id });
      } else if (e.key === "Escape") {
        dispatch({ type: "select", id: null });
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  async function publish() {
    setBusy("publish");
    setActionError(null);
    setMessage(null);
    try {
      const ok = await autosave.flush();
      if (!ok) throw autosave.error ?? new Error("save failed");
      const result = await templateAction(id, "publish");
      setStatus(result?.status ?? "published");
      await qc.invalidateQueries({ queryKey: certificateKeys.templates() });
      setMessage(t("certificates.builder.publishDone"));
    } catch (err) {
      setActionError(certificateErrorMessage(t, err));
    } finally {
      setBusy(null);
    }
  }

  async function previewPdf() {
    setBusy("pdf");
    setActionError(null);
    setMessage(null);
    try {
      const ok = await autosave.flush();
      if (!ok) throw autosave.error ?? new Error("save failed");
      await downloadTemplatePreviewPdf({ id, name: name || "certificate" });
      // AF-069: the browser saves the file without a word on the page.
      setMessage(t("certificates.builder.pdfDownloaded"));
    } catch (err) {
      setActionError(certificateErrorMessage(t, err));
    } finally {
      setBusy(null);
    }
  }

  if (templateQuery.isError) {
    return (
      <div className="space-y-3 rounded-2xl bg-[var(--color-surface)] p-6 shadow-sm">
        <p className="text-red-700" role="alert">
          {t("certificates.builder.loadError")} {certificateErrorMessage(t, templateQuery.error)}
        </p>
        <Button asChild variant="outline">
          <Link to="/admin/certificates">{t("certificates.builder.back")}</Link>
        </Button>
      </div>
    );
  }
  if (!loaded) return <div className="h-96 animate-pulse rounded-2xl bg-gray-100" aria-busy />;

  const preset = pagePresetOf(state.doc.page);
  const previewErrors = preview.result?.errors ?? [];

  return (
    <div className="flex h-[calc(100dvh-7.5rem)] min-h-[36rem] flex-col gap-3" data-testid="builder">
      {/* Toolbar */}
      <div className="flex flex-wrap items-center gap-2 rounded-2xl border border-gray-100 bg-[var(--color-surface)] px-3 py-2 shadow-sm">
        <Button asChild variant="ghost" size="icon-sm" aria-label={t("certificates.builder.back")}>
          <Link to="/admin/certificates">
            <ArrowRight className="ltr:rotate-180" aria-hidden />
          </Link>
        </Button>
        {/* AF-042 */}
        <VideoGuideButton screen="certificate-template" />
        <input
          className={cn(INPUT, "w-56 font-semibold")}
          value={name}
          maxLength={120}
          aria-label={t("certificates.builder.toolbar.name")}
          onChange={(e) => meta(() => setName(e.target.value))}
        />
        <select
          className={cn(INPUT, "w-44")}
          value={kind}
          aria-label={t("certificates.builder.toolbar.kind")}
          onChange={(e) => meta(() => setKind(e.target.value as CertificateKind))}
        >
          {CERTIFICATE_KINDS.map((k) => (
            <option key={k} value={k}>
              {kindLabel(t, k)}
            </option>
          ))}
        </select>
        <select
          className={cn(INPUT, "w-36")}
          value={preset}
          aria-label={t("certificates.builder.toolbar.page")}
          onChange={(e) => {
            const key = e.target.value as keyof typeof PAGE_PRESETS | "custom";
            if (key !== "custom") dispatch({ type: "page", patch: { ...PAGE_PRESETS[key] } });
            else dispatch({ type: "select", id: null });
          }}
        >
          {PAGE_PRESET_KEYS.map((k) => (
            <option key={k} value={k}>
              {t(`certificates.builder.props.presets.${k}`)}
            </option>
          ))}
          <option value="custom">{t("certificates.builder.props.presets.custom")}</option>
        </select>
        <TemplateStatusBadge status={status} />
        <div className="flex items-center gap-1">
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label={t("certificates.builder.toolbar.undo")}
            title={t("certificates.builder.toolbar.undo")}
            disabled={state.past.length === 0}
            onClick={() => dispatch({ type: "undo" })}
          >
            <Undo2 className="rtl:-scale-x-100" aria-hidden />
          </Button>
          <Button
            type="button"
            variant="ghost"
            size="icon-sm"
            aria-label={t("certificates.builder.toolbar.redo")}
            title={t("certificates.builder.toolbar.redo")}
            disabled={state.future.length === 0}
            onClick={() => dispatch({ type: "redo" })}
          >
            <Redo2 className="rtl:-scale-x-100" aria-hidden />
          </Button>
        </div>
        <div className="flex items-center gap-1">
          <Button
            type="button"
            variant={longName ? "primary" : "outline"}
            size="xs"
            aria-pressed={longName}
            onClick={() => setLongName((v) => !v)}
          >
            {t("certificates.builder.toolbar.longName")}
          </Button>
          {sample ? (
            <span className="inline-flex items-center gap-1 rounded-full border border-[var(--color-primary)] bg-[var(--color-primary-tint)] px-2 py-1 text-xs">
              {t("certificates.builder.toolbar.sampleStudent", { name: sample.name })}
              <button type="button" aria-label={t("certificates.builder.toolbar.clearSample")} onClick={() => setSample(null)}>
                <X className="size-3.5" aria-hidden />
              </button>
            </span>
          ) : (
            <Button type="button" variant="outline" size="xs" onClick={() => setStudentPickerOpen(true)}>
              <UserRound aria-hidden />
              {t("certificates.builder.toolbar.realStudent")}
            </Button>
          )}
        </div>
        <div className="ms-auto flex items-center gap-2">
          <SaveIndicator state={autosave.state} onRetry={() => void autosave.retry()} />
          <Button type="button" variant="outline" size="xs" loading={busy === "pdf"} disabled={autosave.state === "conflict"} onClick={() => void previewPdf()}>
            <FileDown aria-hidden />
            {t("certificates.builder.toolbar.previewPdf")}
          </Button>
          <Button type="button" size="xs" loading={busy === "publish"} disabled={autosave.state === "conflict"} onClick={() => void publish()}>
            <Send aria-hidden />
            {t("certificates.builder.toolbar.publish")}
          </Button>
        </div>
      </div>

      {autosave.state === "conflict" ? (
        <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-red-200 bg-red-50 px-4 py-2 text-sm text-red-800" role="alert" data-testid="save-conflict">
          <span>{t("certificates.builder.save.conflict")}</span>
          <Button type="button" variant="outline" size="xs" onClick={() => window.location.reload()}>
            {t("certificates.builder.save.reload")}
          </Button>
        </div>
      ) : null}
      {message ? (
        <p className="rounded-xl border border-[#1B5E20]/20 bg-[#E8F5E9] px-4 py-2 text-sm text-[#1B5E20]" role="status">
          {message}
        </p>
      ) : null}
      {actionError ? (
        <p className="rounded-xl border border-red-200 bg-red-50 px-4 py-2 text-sm text-red-700" role="alert">
          {actionError}
        </p>
      ) : null}

      <div className="grid min-h-0 flex-1 grid-cols-[15rem_minmax(0,1fr)_18rem] gap-3">
        <ElementList
          doc={state.doc}
          selectedId={state.selectedId}
          locked={state.locked}
          warningsFor={warningsFor}
          dispatch={dispatch}
          onAdd={add}
        />
        <div className="flex min-h-0 min-w-0 flex-col gap-2">
          <BuilderCanvas
            doc={state.doc}
            imageSrc={preview.imageSrc}
            renderedDoc={preview.renderedDoc}
            boxes={boxes}
            selectedId={state.selectedId}
            locked={state.locked}
            loading={preview.loading}
            failed={!!preview.error}
            onRetry={preview.refresh}
            dispatch={dispatch}
          />
          {previewErrors.length > 0 ? (
            <div className="rounded-xl border border-amber-200 bg-amber-50 px-3 py-2 text-xs text-amber-950" role="status" data-testid="preview-errors">
              <p className="font-semibold">{t("certificates.builder.previewErrors")}</p>
              <ul className="list-inside list-disc">
                {previewErrors.map((e, i) => (
                  <li key={`${e.path}-${i}`}>
                    {t(`certificates.errors.${e.code}`, { path: e.path, defaultValue: e.code })}
                    {e.path ? <span className="ms-1 font-mono" dir="ltr">({e.path})</span> : null}
                  </li>
                ))}
              </ul>
            </div>
          ) : null}
        </div>
        <PropertiesPanel
          doc={state.doc}
          selected={selected}
          locked={!!selected && state.locked.includes(selected.id)}
          warnings={selected ? warningsFor(selected) : []}
          fonts={fonts.data ?? []}
          dispatch={dispatch}
          teachersCanIssue={teachersCanIssue}
          teachersIssueOff={teachersIssueOff}
          onTeachersCanIssue={(v) => meta(() => setTeachersCanIssue(v))}
          onPickBackground={() => setAssetPicker({ use: "background" })}
          onChangeImage={(el: ImageElement) => setAssetPicker({ use: "image", role: el.role, replace: el.id })}
        />
      </div>

      <AssetPicker
        open={!!assetPicker}
        use={assetPicker?.use ?? "image"}
        page={state.doc.page}
        onClose={() => setAssetPicker(null)}
        onChoose={onAsset}
      />
      <StudentSamplePicker open={studentPickerOpen} onClose={() => setStudentPickerOpen(false)} onPick={setSample} />
    </div>
  );
}

export function TemplateBuilderPage() {
  const { id } = useParams<{ id: string }>();
  const wide = useMinWidth(BUILDER_MIN_WIDTH);
  if (!wide) return <NarrowNotice />;
  if (!id) return null;
  return <Builder id={id} />;
}
