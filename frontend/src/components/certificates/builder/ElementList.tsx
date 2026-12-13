// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: the builder's elements in drawing order (the last is on top), with
// drag to reorder (@dnd-kit, keyboard too), add buttons, lock, duplicate and
// delete, and the server's warning badges.

import {
  closestCenter,
  DndContext,
  KeyboardSensor,
  PointerSensor,
  useSensor,
  useSensors,
  type DragEndEvent,
} from "@dnd-kit/core";
import {
  SortableContext,
  sortableKeyboardCoordinates,
  useSortable,
  verticalListSortingStrategy,
} from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import { useTranslation } from "react-i18next";
import { Copy, FileText, GripVertical, Lock, LockOpen, Trash2 } from "lucide-react";
import { cn } from "@/lib/utils";
import type { BuilderAction } from "../../../lib/certificateBuilder";
import {
  MAX_ELEMENTS,
  type CertificateDoc,
  type CertificateElement,
  type ImageRole,
} from "../../../lib/certificates";
import {
  elementName,
  elementRole,
  elementShortLabel,
  ROLE_ICON,
  WARNING_CLASS,
  type ElementWarning,
} from "./elementMeta";

export type AddKind = "text" | ImageRole | "qr" | "line";

const ADD_BUTTONS: { kind: AddKind; key: string }[] = [
  { kind: "text", key: "addText" },
  { kind: "image", key: "addImage" },
  { kind: "signature", key: "addSignature" },
  { kind: "stamp", key: "addStamp" },
  { kind: "logo", key: "addLogo" },
  { kind: "qr", key: "addQr" },
  { kind: "line", key: "addLine" },
];

function Row({
  el,
  selected,
  locked,
  warnings,
  dispatch,
}: {
  el: CertificateElement;
  selected: boolean;
  locked: boolean;
  warnings: ElementWarning[];
  dispatch: (a: BuilderAction) => void;
}) {
  const { t } = useTranslation();
  const { attributes, listeners, setNodeRef, transform, transition, isDragging } = useSortable({ id: el.id });
  const name = elementName(t, el);
  const Icon = ROLE_ICON[elementRole(el)];
  return (
    <li
      ref={setNodeRef}
      style={{ transform: CSS.Transform.toString(transform), transition }}
      className={cn(
        "rounded-lg border bg-white",
        selected ? "border-[var(--color-primary)] bg-[var(--color-primary-tint)]" : "border-gray-100",
        isDragging && "z-10 shadow-lg",
      )}
      data-testid={`element-row-${el.id}`}
    >
      <div className="flex items-center gap-0.5 px-1 py-1">
        <button
          type="button"
          className="cursor-grab touch-none rounded p-1 text-[var(--color-text-muted)] hover:bg-gray-100 active:cursor-grabbing"
          aria-label={t("certificates.builder.elements.drag", { name })}
          {...attributes}
          {...listeners}
        >
          <GripVertical className="size-4" aria-hidden />
        </button>
        <button
          type="button"
          className="flex min-w-0 flex-1 items-center gap-1.5 rounded px-1 py-1 text-start text-sm"
          aria-pressed={selected}
          aria-label={name}
          title={name}
          onClick={() => dispatch({ type: "select", id: el.id })}
        >
          <Icon className="size-4 shrink-0 text-[var(--color-primary)]" aria-hidden />
          <span className="truncate" dir="auto">
            {elementShortLabel(t, el)}
          </span>
        </button>
        <button
          type="button"
          className="rounded p-0.5 text-[var(--color-text-muted)] hover:bg-gray-100"
          aria-label={locked ? t("certificates.builder.elements.unlock", { name }) : t("certificates.builder.elements.lock", { name })}
          aria-pressed={locked}
          onClick={() => dispatch({ type: "toggleLock", id: el.id })}
        >
          {locked ? <Lock className="size-3.5 text-[var(--color-primary)]" aria-hidden /> : <LockOpen className="size-3.5" aria-hidden />}
        </button>
        <button
          type="button"
          className="rounded p-0.5 text-[var(--color-text-muted)] hover:bg-gray-100"
          aria-label={t("certificates.builder.elements.duplicate", { name })}
          onClick={() => dispatch({ type: "duplicate", id: el.id })}
        >
          <Copy className="size-3.5" aria-hidden />
        </button>
        <button
          type="button"
          className="rounded p-0.5 text-red-600 hover:bg-red-50"
          aria-label={t("certificates.builder.elements.delete", { name })}
          onClick={() => dispatch({ type: "delete", id: el.id })}
        >
          <Trash2 className="size-3.5" aria-hidden />
        </button>
      </div>
      {warnings.length > 0 ? (
        <div className="flex flex-wrap gap-1 px-2 pb-1.5">
          {warnings.map((w) => (
            <span
              key={w.kind}
              className={cn("rounded-full border px-1.5 py-0.5 text-[11px] font-medium", WARNING_CLASS[w.kind])}
              data-testid={`element-warning-${el.id}-${w.kind}`}
            >
              {w.label}
            </span>
          ))}
        </div>
      ) : null}
    </li>
  );
}

export function ElementList({
  doc,
  selectedId,
  locked,
  warningsFor,
  dispatch,
  onAdd,
}: {
  doc: CertificateDoc;
  selectedId: string | null;
  locked: string[];
  warningsFor: (el: CertificateElement) => ElementWarning[];
  dispatch: (a: BuilderAction) => void;
  onAdd: (kind: AddKind) => void;
}) {
  const { t } = useTranslation();
  const sensors = useSensors(
    useSensor(PointerSensor, { activationConstraint: { distance: 4 } }),
    useSensor(KeyboardSensor, { coordinateGetter: sortableKeyboardCoordinates }),
  );
  const full = doc.elements.length >= MAX_ELEMENTS;

  function onDragEnd(e: DragEndEvent) {
    if (!e.over || e.active.id === e.over.id) return;
    dispatch({ type: "reorder", activeId: String(e.active.id), overId: String(e.over.id) });
  }

  return (
    <aside className="flex min-h-0 flex-col gap-3 overflow-y-auto rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-3 shadow-sm" aria-label={t("certificates.builder.elements.title")}>
      <div>
        <h2 className="mb-2 text-sm font-semibold">{t("certificates.builder.elements.add")}</h2>
        <div className="grid grid-cols-2 gap-1.5">
          {ADD_BUTTONS.map(({ kind, key }) => {
            const Icon = ROLE_ICON[kind];
            return (
              <button
                key={kind}
                type="button"
                disabled={full}
                onClick={() => onAdd(kind)}
                className="flex items-center gap-1.5 rounded-lg border border-gray-200 px-2 py-1.5 text-xs font-medium hover:border-[var(--color-primary)] hover:bg-[var(--color-primary-tint)] disabled:opacity-50"
                data-testid={`add-${kind}`}
              >
                <Icon className="size-3.5 text-[var(--color-primary)]" aria-hidden />
                {t(`certificates.builder.elements.${key}`)}
              </button>
            );
          })}
        </div>
        {full ? (
          <p className="mt-1 text-xs text-amber-800">{t("certificates.builder.elements.maxReached", { max: MAX_ELEMENTS })}</p>
        ) : null}
      </div>

      <div className="min-h-0">
        <h2 className="text-sm font-semibold">{t("certificates.builder.elements.title")}</h2>
        <p className="mb-2 text-xs text-[var(--color-text-muted)]">{t("certificates.builder.elements.order")}</p>
        <button
          type="button"
          className={cn(
            "mb-1.5 flex w-full items-center gap-1.5 rounded-lg border px-2 py-1.5 text-start text-sm",
            selectedId === null ? "border-[var(--color-primary)] bg-[var(--color-primary-tint)]" : "border-gray-100",
          )}
          aria-pressed={selectedId === null}
          onClick={() => dispatch({ type: "select", id: null })}
        >
          <FileText className="size-4 text-[var(--color-primary)]" aria-hidden />
          {t("certificates.builder.elements.page")}
        </button>
        {doc.elements.length === 0 ? (
          <p className="text-xs text-[var(--color-text-muted)]">{t("certificates.builder.elements.empty")}</p>
        ) : (
          <DndContext sensors={sensors} collisionDetection={closestCenter} onDragEnd={onDragEnd}>
            <SortableContext items={doc.elements.map((e) => e.id)} strategy={verticalListSortingStrategy}>
              <ol className="space-y-1.5">
                {doc.elements.map((el) => (
                  <Row
                    key={el.id}
                    el={el}
                    selected={el.id === selectedId}
                    locked={locked.includes(el.id)}
                    warnings={warningsFor(el)}
                    dispatch={dispatch}
                  />
                ))}
              </ol>
            </SortableContext>
          </DndContext>
        )}
      </div>
    </aside>
  );
}
