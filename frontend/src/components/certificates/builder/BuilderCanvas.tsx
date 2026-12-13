// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: the builder's canvas (plan section 5). The image is the server's
// render; over it, one box per element. Boxes follow the local document at
// once; while dragging only the outline moves and the document changes on
// drop (one undo step). Handles resize; edges and centres snap to the page
// centre, the 20 mm margins and the other elements. The stage is physical
// (LTR): x grows to the right whatever the page language.

import { useEffect, useRef, useState, type PointerEvent as ReactPointerEvent } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangle, Lock } from "lucide-react";
import { cn } from "@/lib/utils";
import { snapMove, snapTargets, snapValue, type BuilderAction, type SnapGuides } from "../../../lib/certificateBuilder";
import {
  elementBox,
  QR_MIN_MM,
  roundMm,
  type Box,
  type CertificateDoc,
  type CertificateElement,
  type PreviewBox,
} from "../../../lib/certificates";
import { elementName, elementWarnings } from "./elementMeta";

/** Snap distance on screen, in pixels. */
const SNAP_PX = 6;
/** A line is thin; its hit area is at least this tall, in pixels. */
const LINE_HIT_PX = 12;

type Handle = "n" | "s" | "e" | "w" | "ne" | "nw" | "se" | "sw";

function handlesFor(el: CertificateElement): Handle[] {
  if (el.type === "line") return ["e", "w"];
  if (el.type === "qr") return ["ne", "nw", "se", "sw"];
  return ["n", "s", "e", "w", "ne", "nw", "se", "sw"];
}

const HANDLE_POS: Record<Handle, string> = {
  n: "left-1/2 top-0 -translate-x-1/2 -translate-y-1/2 cursor-ns-resize",
  s: "left-1/2 bottom-0 -translate-x-1/2 translate-y-1/2 cursor-ns-resize",
  e: "right-0 top-1/2 translate-x-1/2 -translate-y-1/2 cursor-ew-resize",
  w: "left-0 top-1/2 -translate-x-1/2 -translate-y-1/2 cursor-ew-resize",
  ne: "right-0 top-0 translate-x-1/2 -translate-y-1/2 cursor-nesw-resize",
  nw: "left-0 top-0 -translate-x-1/2 -translate-y-1/2 cursor-nwse-resize",
  se: "right-0 bottom-0 translate-x-1/2 translate-y-1/2 cursor-nwse-resize",
  sw: "left-0 bottom-0 -translate-x-1/2 translate-y-1/2 cursor-nesw-resize",
};

/** The box after dragging `handle` by (dx, dy) mm, edges snapped. */
export function resizeBox(
  start: Box,
  handle: Handle,
  dx: number,
  dy: number,
  el: CertificateElement,
  targets: SnapGuides,
  threshold: number,
): { box: Box; guides: SnapGuides } {
  const guides: SnapGuides = { v: [], h: [] };
  let { x, y, w, h } = start;
  const min = el.type === "qr" ? QR_MIN_MM : 2;
  if (handle.includes("e")) {
    const s = snapValue(start.x + start.w + dx, targets.v, threshold);
    if (s.at !== null) guides.v.push(s.at);
    w = Math.max(min, s.value - start.x);
  }
  if (handle.includes("w")) {
    const s = snapValue(start.x + dx, targets.v, threshold);
    if (s.at !== null) guides.v.push(s.at);
    const right = start.x + start.w;
    x = Math.min(s.value, right - min);
    w = right - x;
  }
  if (el.type !== "line") {
    if (handle.includes("s")) {
      const s = snapValue(start.y + start.h + dy, targets.h, threshold);
      if (s.at !== null) guides.h.push(s.at);
      h = Math.max(min, s.value - start.y);
    }
    if (handle.startsWith("n")) {
      const s = snapValue(start.y + dy, targets.h, threshold);
      if (s.at !== null) guides.h.push(s.at);
      const bottom = start.y + start.h;
      y = Math.min(s.value, bottom - min);
      h = bottom - y;
    }
  }
  if (el.type === "qr") {
    // Square, anchored at the opposite corner.
    const size = Math.max(min, Math.max(w, h));
    if (handle.includes("w")) x = start.x + start.w - size;
    if (handle.startsWith("n")) y = start.y + start.h - size;
    w = size;
    h = size;
  }
  return { box: { x: roundMm(x), y: roundMm(y), w: roundMm(w), h: roundMm(h) }, guides };
}

type Gesture =
  | { kind: "move"; id: string; startX: number; startY: number; start: Box; moved: boolean }
  | { kind: "resize"; id: string; handle: Handle; startX: number; startY: number; start: Box };

function sameGeometry(a: CertificateElement | undefined, b: CertificateElement): boolean {
  if (!a || a.type !== b.type) return false;
  const ba = elementBox(a);
  const bb = elementBox(b);
  return ba.x === bb.x && ba.y === bb.y && ba.w === bb.w && ba.h === bb.h;
}

export function BuilderCanvas({
  doc,
  imageSrc,
  renderedDoc,
  boxes,
  selectedId,
  locked,
  loading,
  failed,
  onRetry,
  dispatch,
}: {
  doc: CertificateDoc;
  imageSrc: string | null;
  renderedDoc: CertificateDoc | null;
  boxes: PreviewBox[];
  selectedId: string | null;
  locked: string[];
  loading: boolean;
  failed: boolean;
  onRetry: () => void;
  dispatch: (action: BuilderAction) => void;
}) {
  const { t } = useTranslation();
  const wrapRef = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState<{ w: number; h: number }>({ w: 800, h: 0 });
  const gestureRef = useRef<Gesture | null>(null);
  const [dragging, setDragging] = useState(false);
  const [live, setLiveState] = useState<{ id: string; box: Box; guides: SnapGuides } | null>(null);
  const liveRef = useRef(live);
  const setLive = (next: typeof live) => {
    liveRef.current = next;
    setLiveState(next);
  };

  useEffect(() => {
    const node = wrapRef.current;
    if (!node) return;
    const measure = () => setSize({ w: Math.max(200, node.clientWidth || 800), h: node.clientHeight || 0 });
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const ro = new ResizeObserver(measure);
    ro.observe(node);
    return () => ro.disconnect();
  }, []);

  const { width_mm, height_mm } = doc.page;
  const scale = Math.min(size.w / width_mm, size.h > 40 ? size.h / height_mm : Infinity);
  const stageW = width_mm * scale;
  const stageH = height_mm * scale;
  const threshold = SNAP_PX / scale;

  const boxById = new Map(boxes.map((b) => [b.id, b]));
  const renderedById = new Map((renderedDoc?.elements ?? []).map((e) => [e.id, e]));

  function targetsExcept(id: string): SnapGuides {
    return snapTargets(
      doc.page,
      doc.elements.filter((e) => e.id !== id).map(elementBox),
    );
  }

  // Window listeners for the gesture in progress.
  useEffect(() => {
    const gesture = gestureRef.current;
    if (!dragging || !gesture) return;
    const el = doc.elements.find((e) => e.id === gesture.id);
    if (!el) return;
    const targets = targetsExcept(gesture.id);

    function onMove(e: PointerEvent) {
      if (!gesture) return;
      const dx = (e.clientX - gesture.startX) / scale;
      const dy = (e.clientY - gesture.startY) / scale;
      if (gesture.kind === "move") {
        if (!gesture.moved && Math.hypot(e.clientX - gesture.startX, e.clientY - gesture.startY) < 3) return;
        gesture.moved = true;
        const raw = { ...gesture.start, x: gesture.start.x + dx, y: gesture.start.y + dy };
        const clamped = {
          ...raw,
          x: Math.min(Math.max(raw.x, 0), width_mm - raw.w),
          y: Math.min(Math.max(raw.y, 0), height_mm - raw.h),
        };
        const snapped = e.altKey ? { x: roundMm(clamped.x), y: roundMm(clamped.y), guides: { v: [], h: [] } } : snapMove(clamped, targets, threshold);
        setLive({ id: gesture.id, box: { ...clamped, x: snapped.x, y: snapped.y }, guides: snapped.guides });
      } else {
        const r = resizeBox(gesture.start, gesture.handle, dx, dy, el!, e.altKey ? { v: [], h: [] } : targets, threshold);
        setLive({ id: gesture.id, box: r.box, guides: r.guides });
      }
    }

    function onUp() {
      const current = liveRef.current;
      gestureRef.current = null;
      setDragging(false);
      setLive(null);
      if (current && gesture) {
        // One undo step per gesture, on drop.
        if (gesture.kind === "move") dispatch({ type: "move", id: current.id, x: current.box.x, y: current.box.y });
        else dispatch({ type: "resize", id: current.id, box: current.box });
      }
    }

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onUp);
    };
  }, [dragging, scale]);

  function startMove(e: ReactPointerEvent, el: CertificateElement) {
    if (e.button !== 0) return;
    e.stopPropagation();
    dispatch({ type: "select", id: el.id });
    if (locked.includes(el.id)) return;
    e.preventDefault();
    gestureRef.current = { kind: "move", id: el.id, startX: e.clientX, startY: e.clientY, start: elementBox(el), moved: false };
    setDragging(true);
  }

  function startResize(e: ReactPointerEvent, el: CertificateElement, handle: Handle) {
    if (e.button !== 0 || locked.includes(el.id)) return;
    e.stopPropagation();
    e.preventDefault();
    gestureRef.current = { kind: "resize", id: el.id, handle, startX: e.clientX, startY: e.clientY, start: elementBox(el) };
    setDragging(true);
  }

  return (
    <div className="flex min-h-0 min-w-0 flex-1 flex-col gap-2">
      <div ref={wrapRef} className="relative flex min-h-0 flex-1 items-start justify-center overflow-hidden">
        <div
          dir="ltr"
          role="application"
          aria-label={t("certificates.builder.canvas.label")}
          data-testid="builder-stage"
          className="relative shrink-0 select-none shadow-md ring-1 ring-black/10"
          style={{ width: stageW, height: stageH, backgroundColor: doc.page.background_color }}
          onPointerDown={() => dispatch({ type: "select", id: null })}
        >
          {imageSrc ? (
            <img
              src={imageSrc}
              alt=""
              draggable={false}
              className="pointer-events-none absolute inset-0 h-full w-full"
              data-testid="builder-preview-image"
            />
          ) : null}

          {doc.elements.map((el) => {
            const box = live?.id === el.id ? live.box : elementBox(el);
            const selected = el.id === selectedId;
            const isLocked = locked.includes(el.id);
            const server = boxById.get(el.id);
            const fresh = sameGeometry(renderedById.get(el.id), el);
            const warnings = elementWarnings(t, el, fresh ? server : undefined);
            const isLine = el.type === "line";
            const hitH = isLine ? Math.max(box.h * scale, LINE_HIT_PX) : box.h * scale;
            return (
              <div key={el.id}>
                {/* The text as the server laid it out, when it differs from the box. */}
                {fresh && server && el.type === "text" && !live && (server.h > el.h + 0.5 || server.w > el.w + 0.5) ? (
                  <div
                    aria-hidden
                    className="pointer-events-none absolute border border-dotted border-red-500/70"
                    style={{ left: server.x * scale, top: server.y * scale, width: server.w * scale, height: server.h * scale }}
                  />
                ) : null}
                <div
                  role="button"
                  tabIndex={0}
                  aria-pressed={selected}
                  aria-label={elementName(t, el)}
                  data-testid={`builder-box-${el.id}`}
                  data-x={box.x}
                  data-y={box.y}
                  className={cn(
                    "absolute outline-none",
                    isLocked ? "cursor-default" : "cursor-move",
                    selected
                      ? "border-2 border-[var(--color-primary)] bg-[var(--color-primary)]/5"
                      : "border border-dashed border-[var(--color-primary-light)]/60 hover:border-[var(--color-primary)]",
                    "focus-visible:ring-2 focus-visible:ring-[var(--color-primary)]/50",
                  )}
                  style={{
                    left: box.x * scale,
                    top: isLine ? box.y * scale - (hitH - box.h * scale) / 2 : box.y * scale,
                    width: box.w * scale,
                    height: hitH,
                  }}
                  onPointerDown={(e) => startMove(e, el)}
                  onFocus={() => {
                    if (!selected) dispatch({ type: "select", id: el.id });
                  }}
                >
                  {isLocked ? (
                    <Lock className="absolute end-0.5 top-0.5 size-3 text-[var(--color-primary)]" aria-hidden />
                  ) : null}
                  {warnings.length > 0 ? (
                    <span
                      className="absolute -top-2.5 left-0 inline-flex items-center gap-0.5 rounded-full border border-red-200 bg-red-50 px-1 text-[10px] font-semibold text-red-700"
                      title={warnings.map((w) => w.label).join(" · ")}
                      data-testid={`builder-box-warning-${el.id}`}
                    >
                      <AlertTriangle className="size-3" aria-hidden />
                      {warnings.length}
                    </span>
                  ) : null}
                  {selected && !isLocked
                    ? handlesFor(el).map((h) => (
                        <span
                          key={h}
                          aria-label={t("certificates.builder.canvas.resize", { name: elementName(t, el) })}
                          className={cn(
                            "absolute size-3 rounded-sm border border-white bg-[var(--color-primary)] shadow",
                            HANDLE_POS[h],
                          )}
                          onPointerDown={(e) => startResize(e, el, h)}
                          data-handle={h}
                        />
                      ))
                    : null}
                </div>
              </div>
            );
          })}

          {live
            ? live.guides.v.map((x) => (
                <div
                  key={`v${x}`}
                  aria-hidden
                  className="pointer-events-none absolute top-0 h-full w-px bg-[#E11D48]"
                  style={{ left: x * scale }}
                />
              ))
            : null}
          {live
            ? live.guides.h.map((y) => (
                <div
                  key={`h${y}`}
                  aria-hidden
                  className="pointer-events-none absolute left-0 h-px w-full bg-[#E11D48]"
                  style={{ top: y * scale }}
                />
              ))
            : null}

          {loading ? (
            <span className="pointer-events-none absolute bottom-2 left-2 rounded-full bg-white/90 px-2 py-0.5 text-xs text-[var(--color-text-muted)] shadow" role="status">
              {t("certificates.builder.canvas.loading")}
            </span>
          ) : null}
        </div>
      </div>
      <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-[var(--color-text-muted)]">
        <span>{t("certificates.builder.canvas.hint")}</span>
        {failed ? (
          <span className="flex items-center gap-2 text-red-700" role="alert">
            {t("certificates.builder.canvas.error")}
            <button type="button" className="underline" onClick={onRetry}>
              {t("certificates.builder.canvas.retry")}
            </button>
          </span>
        ) : null}
      </div>
    </div>
  );
}
