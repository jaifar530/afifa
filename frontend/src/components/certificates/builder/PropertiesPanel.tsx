// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: the builder's properties (plan section 5). For a text: the text
// with «إدراج حقل», font (server samples), weight, size, colour (brand
// swatches and a picker), alignment, direction, line spacing, max lines,
// shrink and its minimum, opacity. For every element: position and size in
// mm, «توسيط أفقي» and «بعرض الصفحة». With nothing selected: the page (preset,
// custom size, background image and fit, colour, digits) and the template's
// settings. AF-047: under «يمكن للأميرات الإصدار من هذا القالب», a hint
// while the role switch «الأميرات يُصدرن الشهادات» is off.

import { useRef } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangle, AlignCenter, AlignLeft, AlignRight, BookOpen, Lock } from "lucide-react";
import { cn } from "@/lib/utils";
import { Button } from "../../ui/Button";
import { AuthedImage } from "../AuthedImage";
import type { BuilderAction } from "../../../lib/certificateBuilder";
import {
  centredHorizontally,
  contrastRatio,
  docIsVerifiable,
  FALLBACK_FONTS,
  fullPageWidth,
  isVerseBlock,
  LINE_HEIGHT_MAX,
  LINE_HEIGHT_MIN,
  LINE_THICKNESS_MAX,
  LINE_THICKNESS_MIN,
  MAX_LINES_MAX,
  PAGE_MAX_MM,
  PAGE_MIN_MM,
  PAGE_PRESET_KEYS,
  PAGE_PRESETS,
  pagePresetOf,
  QR_MIN_MM,
  SIZE_PT_MAX,
  SIZE_PT_MIN,
  TEXT_MAX_CHARS,
  type BackgroundFit,
  type CertificateDoc,
  type CertificateElement,
  type CertificateFont,
  type ImageElement,
  type ImageRole,
  type LineElement,
  type QrElement,
  type TextElement,
} from "../../../lib/certificates";
import { ColorField, Field, INPUT, NumberField, Segmented } from "./fields";
import { PlaceholderMenu } from "./PlaceholderMenu";
import { WARNING_CLASS, type ElementWarning } from "./elementMeta";

type Dispatch = (a: BuilderAction) => void;

function Section({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="space-y-3 border-t border-gray-100 pt-3 first:border-t-0 first:pt-0">
      <h3 className="text-xs font-semibold tracking-wide text-[var(--color-text-muted)]">{title}</h3>
      {children}
    </section>
  );
}

function update(dispatch: Dispatch, el: CertificateElement, patch: Record<string, unknown>, coalesce?: string) {
  dispatch({ type: "update", id: el.id, patch, coalesce });
}

function Geometry({ el, doc, dispatch, disabled }: { el: CertificateElement; doc: CertificateDoc; dispatch: Dispatch; disabled: boolean }) {
  const { t } = useTranslation();
  const W = doc.page.width_mm;
  const H = doc.page.height_mm;
  return (
    <Section title={t("certificates.builder.props.geometry")}>
      <div className="grid grid-cols-2 gap-2">
        <NumberField label={t("certificates.builder.props.x")} value={el.x} min={0} max={W} disabled={disabled} onChange={(v) => update(dispatch, el, { x: v }, "x")} />
        <NumberField label={t("certificates.builder.props.y")} value={el.y} min={0} max={H} disabled={disabled} onChange={(v) => update(dispatch, el, { y: v }, "y")} />
        {el.type === "qr" ? (
          <NumberField
            label={t("certificates.builder.props.qrSize")}
            value={el.size}
            min={QR_MIN_MM}
            max={Math.min(W, H)}
            disabled={disabled}
            hint={t("certificates.builder.props.qrMin", { min: QR_MIN_MM })}
            onChange={(v) => update(dispatch, el, { size: v }, "size")}
          />
        ) : (
          <NumberField
            label={el.type === "line" ? t("certificates.builder.props.length") : t("certificates.builder.props.w")}
            value={el.w}
            min={1}
            max={W}
            disabled={disabled}
            onChange={(v) => update(dispatch, el, { w: v }, "w")}
          />
        )}
        {el.type === "text" || el.type === "image" ? (
          <NumberField label={t("certificates.builder.props.h")} value={el.h} min={1} max={H} disabled={disabled} onChange={(v) => update(dispatch, el, { h: v }, "h")} />
        ) : el.type === "line" ? (
          <NumberField
            label={t("certificates.builder.props.thickness")}
            value={el.thickness}
            min={LINE_THICKNESS_MIN}
            max={LINE_THICKNESS_MAX}
            step={0.1}
            onChange={(v) => update(dispatch, el, { thickness: v }, "thickness")}
          />
        ) : null}
      </div>
      <div className="flex flex-wrap gap-2">
        <Button
          type="button"
          variant="outline"
          size="xs"
          disabled={disabled}
          onClick={() => {
            const next = centredHorizontally(el, doc.page);
            dispatch({ type: "move", id: el.id, x: next.x, y: el.y });
          }}
        >
          {t("certificates.builder.props.centre")}
        </Button>
        {el.type !== "qr" ? (
          <Button
            type="button"
            variant="outline"
            size="xs"
            disabled={disabled}
            onClick={() => {
              const next = fullPageWidth(el, doc.page);
              update(dispatch, el, { x: next.x, w: (next as { w: number }).w });
            }}
          >
            {t("certificates.builder.props.fullWidth")}
          </Button>
        ) : null}
      </div>
    </Section>
  );
}

function OpacityField({ el, dispatch }: { el: TextElement | ImageElement; dispatch: Dispatch }) {
  const { t } = useTranslation();
  return (
    <Field label={`${t("certificates.builder.props.opacity")} (${Math.round(el.opacity * 100)}%)`}>
      <input
        type="range"
        min={0}
        max={1}
        step={0.05}
        value={el.opacity}
        className="w-full accent-[var(--color-primary)]"
        onChange={(e) => update(dispatch, el, { opacity: Number(e.target.value) }, "opacity")}
      />
    </Field>
  );
}

function TextProps({ el, dispatch, fonts }: { el: TextElement; dispatch: Dispatch; fonts: CertificateFont[] }) {
  const { t, i18n } = useTranslation();
  const ref = useRef<HTMLTextAreaElement>(null);
  const isAr = (i18n.language || "ar").startsWith("ar");
  const font = fonts.find((f) => f.family === el.font);
  const weights = font?.weights?.length ? font.weights : [400, 700];
  return (
    <>
      <Section title={t("certificates.builder.props.text")}>
        <div className="relative flex items-center justify-end gap-2">
          <label htmlFor={`text-${el.id}`} className="sr-only">
            {t("certificates.builder.props.text")}
          </label>
          <PlaceholderMenu
            textareaRef={ref}
            value={el.text}
            onInsert={(text) => update(dispatch, el, { text })}
          />
        </div>
        <textarea
          id={`text-${el.id}`}
          ref={ref}
          dir={el.direction}
          rows={4}
          maxLength={TEXT_MAX_CHARS}
          value={el.text}
          onChange={(e) => update(dispatch, el, { text: e.target.value }, "text")}
          className="w-full rounded-lg border border-input bg-[var(--color-surface)] px-2.5 py-2 text-sm outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/50"
          data-testid="text-input"
        />
        {isVerseBlock(el) ? (
          <div className="flex gap-2 rounded-lg border border-amber-200 bg-amber-50 px-2.5 py-2 text-xs text-amber-950" data-testid="verse-note">
            <BookOpen className="mt-0.5 size-4 shrink-0" aria-hidden />
            <div>
              <p className="font-medium">{t("certificates.builder.props.verseNote")}</p>
              <p>{t("certificates.builder.props.verseFonts")}</p>
            </div>
          </div>
        ) : null}
      </Section>

      <Section title={t("certificates.builder.props.font")}>
        <div role="radiogroup" aria-label={t("certificates.builder.props.font")} className="max-h-48 space-y-1 overflow-y-auto">
          {fonts.map((f) => (
            <button
              key={f.family}
              type="button"
              role="radio"
              aria-checked={f.family === el.font}
              className={cn(
                "flex w-full items-center justify-between gap-2 rounded-lg border px-2 py-1.5 text-start text-xs",
                f.family === el.font ? "border-[var(--color-primary)] bg-[var(--color-primary-tint)]" : "border-gray-100 hover:bg-gray-50",
              )}
              onClick={() => {
                const weight = f.weights.includes(el.weight) ? el.weight : (f.weights[0] ?? 400);
                update(dispatch, el, { font: f.family, weight });
              }}
            >
              <span className="font-medium">{(isAr ? f.label_ar : f.label_en) || f.family}</span>
              {f.sample_png_base64 ? (
                <img
                  src={`data:image/png;base64,${f.sample_png_base64}`}
                  alt={t("certificates.builder.props.fontSample", { name: f.family })}
                  className="h-6 max-w-[9rem] object-contain"
                />
              ) : null}
            </button>
          ))}
        </div>
        <div className="grid grid-cols-2 gap-2">
          <Field label={t("certificates.builder.props.weight")}>
            <select className={INPUT} value={el.weight} onChange={(e) => update(dispatch, el, { weight: Number(e.target.value) })}>
              {weights.map((w) => (
                <option key={w} value={w}>
                  {t(`certificates.builder.props.weights.w${w}`, { defaultValue: String(w) })}
                </option>
              ))}
            </select>
          </Field>
          <NumberField
            label={t("certificates.builder.props.size")}
            value={el.size_pt}
            min={SIZE_PT_MIN}
            max={SIZE_PT_MAX}
            step={0.5}
            onChange={(v) => update(dispatch, el, { size_pt: v }, "size_pt")}
          />
        </div>
        <ColorField label={t("certificates.builder.props.color")} value={el.color} onChange={(c) => update(dispatch, el, { color: c }, "color")} />
        <Segmented
          label={t("certificates.builder.props.align")}
          value={el.align}
          onChange={(align) => update(dispatch, el, { align })}
          options={[
            { value: "right", label: <AlignRight className="size-4" aria-hidden />, aria: t("certificates.builder.props.alignRight") },
            { value: "center", label: <AlignCenter className="size-4" aria-hidden />, aria: t("certificates.builder.props.alignCenter") },
            { value: "left", label: <AlignLeft className="size-4" aria-hidden />, aria: t("certificates.builder.props.alignLeft") },
          ]}
        />
        <Segmented
          label={t("certificates.builder.props.direction")}
          value={el.direction}
          onChange={(direction) => update(dispatch, el, { direction })}
          options={[
            { value: "rtl", label: t("certificates.builder.props.rtl") },
            { value: "ltr", label: t("certificates.builder.props.ltr") },
          ]}
        />
        <div className="grid grid-cols-2 gap-2">
          <NumberField
            label={t("certificates.builder.props.lineHeight")}
            value={el.line_height}
            min={LINE_HEIGHT_MIN}
            max={LINE_HEIGHT_MAX}
            step={0.1}
            onChange={(v) => update(dispatch, el, { line_height: v }, "line_height")}
          />
          <NumberField
            label={t("certificates.builder.props.maxLines")}
            value={el.max_lines}
            min={1}
            max={MAX_LINES_MAX}
            step={1}
            onChange={(v) => update(dispatch, el, { max_lines: Math.round(v) }, "max_lines")}
          />
        </div>
        <label className="flex items-center gap-2 text-xs">
          <input
            type="checkbox"
            className="size-4 accent-[var(--color-primary)]"
            checked={el.shrink}
            onChange={(e) => update(dispatch, el, { shrink: e.target.checked })}
          />
          {t("certificates.builder.props.shrink")}
        </label>
        {el.shrink ? (
          <NumberField
            label={t("certificates.builder.props.minSize")}
            value={el.min_size_pt}
            min={SIZE_PT_MIN}
            max={el.size_pt}
            step={0.5}
            onChange={(v) => update(dispatch, el, { min_size_pt: v }, "min_size_pt")}
          />
        ) : null}
        <OpacityField el={el} dispatch={dispatch} />
      </Section>
    </>
  );
}

function ImageProps({ el, dispatch, onChangeImage }: { el: ImageElement; dispatch: Dispatch; onChangeImage: () => void }) {
  const { t } = useTranslation();
  return (
    <Section title={t(`certificates.builder.types.${el.role}`)}>
      <AuthedImage
        path={`certificate-assets/${el.asset_id}`}
        alt=""
        className="h-24 w-full rounded-lg border border-gray-100 bg-[repeating-conic-gradient(#f3f4f6_0%_25%,#fff_0%_50%)] bg-[length:16px_16px]"
      />
      <Button type="button" variant="outline" size="xs" onClick={onChangeImage}>
        {t("certificates.builder.props.changeImage")}
      </Button>
      <Field label={t("certificates.builder.props.role")}>
        <select className={INPUT} value={el.role} onChange={(e) => update(dispatch, el, { role: e.target.value as ImageRole })}>
          {(["logo", "signature", "stamp", "image"] as const).map((r) => (
            <option key={r} value={r}>
              {t(`certificates.builder.types.${r}`)}
            </option>
          ))}
        </select>
      </Field>
      <Segmented
        label={t("certificates.builder.props.fit")}
        value={el.fit}
        onChange={(fit) => update(dispatch, el, { fit })}
        options={[
          { value: "contain", label: t("certificates.builder.props.fitContain") },
          { value: "stretch", label: t("certificates.builder.props.fitStretch") },
        ]}
      />
      <OpacityField el={el} dispatch={dispatch} />
    </Section>
  );
}

function QrProps({ el, dispatch }: { el: QrElement; dispatch: Dispatch }) {
  const { t } = useTranslation();
  const low = contrastRatio(el.color, el.background) < 4.5;
  return (
    <Section title={t("certificates.builder.types.qr")}>
      <p className="text-xs text-[var(--color-text-muted)]">{t("certificates.builder.props.qrNote")}</p>
      <ColorField label={t("certificates.builder.props.qrDark")} value={el.color} onChange={(c) => update(dispatch, el, { color: c }, "color")} />
      <ColorField label={t("certificates.builder.props.qrLight")} value={el.background} onChange={(c) => update(dispatch, el, { background: c }, "background")} />
      {low ? (
        <p className="text-xs text-red-700" role="alert">
          {t("certificates.builder.props.qrLowContrast")}
        </p>
      ) : null}
    </Section>
  );
}

function LineProps({ el, dispatch }: { el: LineElement; dispatch: Dispatch }) {
  const { t } = useTranslation();
  return (
    <Section title={t("certificates.builder.types.line")}>
      <ColorField label={t("certificates.builder.props.color")} value={el.color} onChange={(c) => update(dispatch, el, { color: c }, "color")} />
    </Section>
  );
}

function PageProps({
  doc,
  dispatch,
  teachersCanIssue,
  teachersIssueOff,
  onTeachersCanIssue,
  onPickBackground,
}: {
  doc: CertificateDoc;
  dispatch: Dispatch;
  teachersCanIssue: boolean;
  /** AF-047: «الأميرات يُصدرن الشهادات» is off in «صلاحيات الأدوار»: this setting has no effect yet. */
  teachersIssueOff?: boolean;
  onTeachersCanIssue: (v: boolean) => void;
  onPickBackground: () => void;
}) {
  const { t } = useTranslation();
  const preset = pagePresetOf(doc.page);
  const bg = doc.page.background;
  return (
    <>
      <Section title={t("certificates.builder.props.pageTitle")}>
        <Field label={t("certificates.builder.props.pagePreset")}>
          <select
            className={INPUT}
            value={preset}
            onChange={(e) => {
              const key = e.target.value as keyof typeof PAGE_PRESETS | "custom";
              if (key !== "custom") dispatch({ type: "page", patch: { ...PAGE_PRESETS[key] } });
            }}
          >
            {PAGE_PRESET_KEYS.map((k) => (
              <option key={k} value={k}>
                {t(`certificates.builder.props.presets.${k}`)}
              </option>
            ))}
            <option value="custom">{t("certificates.builder.props.presets.custom")}</option>
          </select>
        </Field>
        <div className="grid grid-cols-2 gap-2">
          <NumberField
            label={t("certificates.builder.props.width")}
            value={doc.page.width_mm}
            min={PAGE_MIN_MM}
            max={PAGE_MAX_MM}
            onChange={(v) => dispatch({ type: "page", patch: { width_mm: v }, coalesce: "width" })}
          />
          <NumberField
            label={t("certificates.builder.props.height")}
            value={doc.page.height_mm}
            min={PAGE_MIN_MM}
            max={PAGE_MAX_MM}
            onChange={(v) => dispatch({ type: "page", patch: { height_mm: v }, coalesce: "height" })}
          />
        </div>
        <p className="text-[11px] text-[var(--color-text-muted)]">
          {t("certificates.builder.props.sizeRange", { min: PAGE_MIN_MM, max: PAGE_MAX_MM })}
        </p>
        <ColorField
          label={t("certificates.builder.props.backgroundColor")}
          value={doc.page.background_color}
          onChange={(c) => dispatch({ type: "page", patch: { background_color: c }, coalesce: "background_color" })}
        />
      </Section>

      <Section title={t("certificates.builder.props.background")}>
        {bg ? (
          <AuthedImage path={`certificate-assets/${bg.asset_id}`} alt="" className="h-24 w-full rounded-lg border border-gray-100" />
        ) : (
          <p className="text-xs text-[var(--color-text-muted)]">{t("certificates.builder.props.backgroundNone")}</p>
        )}
        <div className="flex flex-wrap gap-2">
          <Button type="button" variant="outline" size="xs" onClick={onPickBackground}>
            {t("certificates.builder.props.backgroundChoose")}
          </Button>
          {bg ? (
            <Button type="button" variant="ghost" size="xs" onClick={() => dispatch({ type: "removeBackground" })}>
              {t("certificates.builder.props.backgroundRemove")}
            </Button>
          ) : null}
        </div>
        {bg ? (
          <Segmented<BackgroundFit>
            label={t("certificates.builder.props.fit")}
            value={bg.fit}
            onChange={(fit) => dispatch({ type: "page", patch: { background: { ...bg, fit } } })}
            options={[
              { value: "cover", label: t("certificates.builder.props.fitCover") },
              { value: "contain", label: t("certificates.builder.props.fitContain") },
              { value: "stretch", label: t("certificates.builder.props.fitStretch") },
            ]}
          />
        ) : null}
      </Section>

      <Section title={t("certificates.builder.props.digits")}>
        <Segmented
          label={t("certificates.builder.props.digits")}
          hideLabel
          value={doc.digits}
          onChange={(digits) => dispatch({ type: "digits", digits })}
          options={[
            { value: "arabic_indic", label: t("certificates.builder.props.digitsArabic") },
            { value: "latin", label: t("certificates.builder.props.digitsLatin") },
          ]}
        />
        <p className="text-[11px] text-[var(--color-text-muted)]">{t("certificates.builder.props.digitsNote")}</p>
      </Section>

      <Section title={t("certificates.builder.props.settings")}>
        <label className="flex items-start gap-2 text-xs">
          <input
            type="checkbox"
            className="mt-0.5 size-4 accent-[var(--color-primary)]"
            checked={teachersCanIssue}
            onChange={(e) => onTeachersCanIssue(e.target.checked)}
          />
          <span>
            <span className="block font-medium">{t("certificates.builder.props.teachersCanIssue")}</span>
            <span className="block text-[var(--color-text-muted)]">{t("certificates.builder.props.teachersCanIssueHint")}</span>
          </span>
        </label>
        {teachersIssueOff ? (
          <p
            className="flex items-start gap-1.5 text-xs text-amber-900"
            role="note"
            data-testid="teachers-issue-off-hint"
          >
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            {t("certificates.builder.props.teachersIssueOff")}
          </p>
        ) : null}
        {!docIsVerifiable(doc) ? (
          <p className="flex items-start gap-1.5 text-xs text-amber-900" role="status">
            <AlertTriangle className="mt-0.5 size-3.5 shrink-0" aria-hidden />
            {t("certificates.builder.warnings.notVerifiable")}
          </p>
        ) : null}
      </Section>
    </>
  );
}

export function PropertiesPanel({
  doc,
  selected,
  locked,
  warnings,
  fonts,
  dispatch,
  teachersCanIssue,
  teachersIssueOff,
  onTeachersCanIssue,
  onPickBackground,
  onChangeImage,
}: {
  doc: CertificateDoc;
  selected: CertificateElement | null;
  locked: boolean;
  warnings: ElementWarning[];
  fonts: CertificateFont[];
  dispatch: Dispatch;
  teachersCanIssue: boolean;
  teachersIssueOff?: boolean;
  onTeachersCanIssue: (v: boolean) => void;
  onPickBackground: () => void;
  onChangeImage: (el: ImageElement) => void;
}) {
  const { t } = useTranslation();
  const fontList: CertificateFont[] =
    fonts.length > 0 ? fonts : FALLBACK_FONTS.map((f) => ({ family: f.family, label_ar: f.family, label_en: f.family, weights: f.weights }));
  return (
    <aside
      className="flex min-h-0 flex-col gap-3 overflow-y-auto rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-3 shadow-sm"
      aria-label={t("certificates.builder.props.title")}
      data-testid="properties-panel"
    >
      <h2 className="text-sm font-semibold">{t("certificates.builder.props.title")}</h2>
      {selected && warnings.length > 0 ? (
        <div className="flex flex-wrap gap-1">
          {warnings.map((w) => (
            <span key={w.kind} className={cn("rounded-full border px-2 py-0.5 text-[11px] font-medium", WARNING_CLASS[w.kind])}>
              {w.label}
            </span>
          ))}
        </div>
      ) : null}
      {selected && locked ? (
        <p className="flex items-center gap-1.5 text-xs text-[var(--color-primary)]">
          <Lock className="size-3.5" aria-hidden />
          {t("certificates.builder.props.locked")}
        </p>
      ) : null}
      {!selected ? (
        <PageProps
          doc={doc}
          dispatch={dispatch}
          teachersCanIssue={teachersCanIssue}
          teachersIssueOff={teachersIssueOff}
          onTeachersCanIssue={onTeachersCanIssue}
          onPickBackground={onPickBackground}
        />
      ) : (
        <>
          {selected.type === "text" ? <TextProps el={selected} dispatch={dispatch} fonts={fontList} /> : null}
          {selected.type === "image" ? (
            <ImageProps el={selected} dispatch={dispatch} onChangeImage={() => onChangeImage(selected)} />
          ) : null}
          {selected.type === "qr" ? <QrProps el={selected} dispatch={dispatch} /> : null}
          {selected.type === "line" ? <LineProps el={selected} dispatch={dispatch} /> : null}
          <Geometry el={selected} doc={doc} dispatch={dispatch} disabled={locked} />
        </>
      )}
    </aside>
  );
}
