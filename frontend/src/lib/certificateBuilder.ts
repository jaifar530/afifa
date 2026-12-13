// SPDX-License-Identifier: AGPL-3.0-or-later

/**
 * AF-018: the builder's document state. A reducer with an in-memory undo/redo
 * history of {@link HISTORY_LIMIT} steps (plan section 5). Selection and lock
 * are editor state, kept beside the document: the server refuses unknown
 * fields in `doc`.
 */

import {
  clampBoxToPage,
  elementBox,
  MAX_ELEMENTS,
  MARGIN_MM,
  nextElementId,
  roundMm,
  withBox,
  withPosition,
  type Box,
  type CertificateDoc,
  type CertificateElement,
  type Digits,
  type PageSpec,
} from "./certificates";

export const HISTORY_LIMIT = 50;
/** A duplicate lands this far right and down from the original. */
export const DUPLICATE_OFFSET_MM = 5;

export interface BuilderState {
  doc: CertificateDoc;
  past: CertificateDoc[];
  future: CertificateDoc[];
  selectedId: string | null;
  /** Locked elements cannot be moved or resized (editor only, not saved). */
  locked: string[];
  /** Grows with every document change, including undo and redo (drives autosave and preview). */
  revision: number;
  /** Consecutive updates with the same key make one undo step (typing, sliders). */
  lastCoalesce: string | null;
}

/** Fields an element update may change: never its id or type. */
type ElementPatch = Partial<Omit<CertificateElement, "id" | "type">> & Record<string, unknown>;

export type BuilderAction =
  | { type: "load"; doc: CertificateDoc }
  | { type: "add"; element: CertificateElement }
  | { type: "update"; id: string; patch: ElementPatch; coalesce?: string }
  | { type: "move"; id: string; x: number; y: number }
  | { type: "nudge"; id: string; dx: number; dy: number }
  | { type: "resize"; id: string; box: Box }
  | { type: "reorder"; activeId: string; overId: string }
  | { type: "duplicate"; id: string }
  | { type: "delete"; id: string }
  | { type: "toggleLock"; id: string }
  | { type: "page"; patch: Partial<PageSpec>; coalesce?: string }
  | { type: "removeBackground" }
  | { type: "digits"; digits: Digits }
  | { type: "select"; id: string | null }
  | { type: "undo" }
  | { type: "redo" };

export function initialBuilderState(doc: CertificateDoc): BuilderState {
  return { doc, past: [], future: [], selectedId: null, locked: [], revision: 0, lastCoalesce: null };
}

/** Records `doc` as the new present: the old one goes to `past` (at most 50), `future` is cleared. */
function commit(state: BuilderState, doc: CertificateDoc, coalesce: string | null = null): BuilderState {
  if (doc === state.doc) return state;
  if (coalesce !== null && coalesce === state.lastCoalesce) {
    return { ...state, doc, future: [], revision: state.revision + 1 };
  }
  const past = [...state.past, state.doc];
  if (past.length > HISTORY_LIMIT) past.splice(0, past.length - HISTORY_LIMIT);
  return { ...state, doc, past, future: [], revision: state.revision + 1, lastCoalesce: coalesce };
}

function mapElement(
  doc: CertificateDoc,
  id: string,
  fn: (el: CertificateElement) => CertificateElement,
): CertificateDoc {
  let changed = false;
  const elements = doc.elements.map((el) => {
    if (el.id !== id) return el;
    const next = fn(el);
    if (next !== el) changed = true;
    return next;
  });
  return changed ? { ...doc, elements } : doc;
}

/**
 * New page size: every element keeps the relative position of its centre, so a
 * centred certificate stays centred; widths are cut to the page.
 */
export function resizePage(doc: CertificateDoc, width_mm: number, height_mm: number): CertificateDoc {
  const { width_mm: ow, height_mm: oh } = doc.page;
  const page = { ...doc.page, width_mm, height_mm };
  if (ow === width_mm && oh === height_mm) return doc;
  const elements = doc.elements.map((el) => {
    const b = elementBox(el);
    const cx = ((b.x + b.w / 2) / ow) * width_mm;
    const cy = ((b.y + b.h / 2) / oh) * height_mm;
    const w = Math.min(b.w, width_mm);
    const h = Math.min(b.h, height_mm);
    const box = clampBoxToPage({ x: cx - w / 2, y: cy - h / 2, w, h }, page);
    return withBox(el, box);
  });
  return { ...doc, page, elements };
}

export function builderReducer(state: BuilderState, action: BuilderAction): BuilderState {
  const isLocked = (id: string) => state.locked.includes(id);
  switch (action.type) {
    case "load":
      return initialBuilderState(action.doc);

    case "add": {
      if (state.doc.elements.length >= MAX_ELEMENTS) return state;
      const next = commit(state, { ...state.doc, elements: [...state.doc.elements, action.element] });
      return { ...next, selectedId: action.element.id };
    }

    case "update": {
      const doc = mapElement(state.doc, action.id, (el) => ({ ...el, ...action.patch }) as CertificateElement);
      return commit(state, doc, action.coalesce ? `${action.id}:${action.coalesce}` : null);
    }

    case "move": {
      if (isLocked(action.id)) return state;
      const doc = mapElement(state.doc, action.id, (el) => {
        const next = withPosition(el, action.x, action.y, state.doc.page);
        return next.x === el.x && next.y === el.y ? el : next;
      });
      return commit(state, doc);
    }

    case "nudge": {
      if (isLocked(action.id)) return state;
      const doc = mapElement(state.doc, action.id, (el) => {
        const next = withPosition(el, el.x + action.dx, el.y + action.dy, state.doc.page);
        return next.x === el.x && next.y === el.y ? el : next;
      });
      // Repeated key presses on one element make one undo step.
      return commit(state, doc, `${action.id}:nudge`);
    }

    case "resize": {
      if (isLocked(action.id)) return state;
      const doc = mapElement(state.doc, action.id, (el) =>
        withBox(el, clampBoxToPage(action.box, state.doc.page)),
      );
      return commit(state, doc);
    }

    case "reorder": {
      const els = state.doc.elements;
      const from = els.findIndex((e) => e.id === action.activeId);
      const to = els.findIndex((e) => e.id === action.overId);
      if (from < 0 || to < 0 || from === to) return state;
      const elements = [...els];
      const [moved] = elements.splice(from, 1);
      elements.splice(to, 0, moved!);
      return commit(state, { ...state.doc, elements });
    }

    case "duplicate": {
      if (state.doc.elements.length >= MAX_ELEMENTS) return state;
      const index = state.doc.elements.findIndex((e) => e.id === action.id);
      if (index < 0) return state;
      const original = state.doc.elements[index]!;
      const id = nextElementId(state.doc.elements, original.type);
      const copy = withPosition(
        { ...original, id },
        original.x + DUPLICATE_OFFSET_MM,
        original.y + DUPLICATE_OFFSET_MM,
        state.doc.page,
      );
      const elements = [...state.doc.elements];
      elements.splice(index + 1, 0, copy);
      return { ...commit(state, { ...state.doc, elements }), selectedId: id };
    }

    case "delete": {
      const elements = state.doc.elements.filter((e) => e.id !== action.id);
      if (elements.length === state.doc.elements.length) return state;
      const next = commit(state, { ...state.doc, elements });
      return {
        ...next,
        selectedId: state.selectedId === action.id ? null : state.selectedId,
        locked: state.locked.filter((id) => id !== action.id),
      };
    }

    case "toggleLock":
      return {
        ...state,
        locked: isLocked(action.id) ? state.locked.filter((id) => id !== action.id) : [...state.locked, action.id],
      };

    case "page": {
      const { width_mm, height_mm, ...rest } = action.patch;
      let doc = state.doc;
      if (width_mm !== undefined || height_mm !== undefined) {
        doc = resizePage(doc, width_mm ?? doc.page.width_mm, height_mm ?? doc.page.height_mm);
      }
      if (Object.keys(rest).length > 0) doc = { ...doc, page: { ...doc.page, ...rest } };
      return commit(state, doc, action.coalesce ? `page:${action.coalesce}` : null);
    }

    case "removeBackground": {
      if (!state.doc.page.background) return state;
      // eslint-disable-next-line @typescript-eslint/no-unused-vars
      const { background, ...page } = state.doc.page;
      return commit(state, { ...state.doc, page });
    }

    case "digits":
      if (state.doc.digits === action.digits) return state;
      return commit(state, { ...state.doc, digits: action.digits });

    case "select":
      return state.selectedId === action.id ? state : { ...state, selectedId: action.id, lastCoalesce: null };

    case "undo": {
      if (state.past.length === 0) return state;
      const previous = state.past[state.past.length - 1]!;
      const stillThere = (id: string | null) => !!id && previous.elements.some((e) => e.id === id);
      return {
        ...state,
        doc: previous,
        past: state.past.slice(0, -1),
        future: [state.doc, ...state.future],
        revision: state.revision + 1,
        lastCoalesce: null,
        selectedId: stillThere(state.selectedId) ? state.selectedId : null,
      };
    }

    case "redo": {
      if (state.future.length === 0) return state;
      const [next, ...future] = state.future;
      const stillThere = (id: string | null) => !!id && next!.elements.some((e) => e.id === id);
      return {
        ...state,
        doc: next!,
        past: [...state.past, state.doc].slice(-HISTORY_LIMIT),
        future,
        revision: state.revision + 1,
        lastCoalesce: null,
        selectedId: stillThere(state.selectedId) ? state.selectedId : null,
      };
    }
  }
}

// ─── Snapping (plan section 5) ───────────────────────────────────────────

export interface SnapGuides {
  /** x positions (mm) of vertical guide lines. */
  v: number[];
  /** y positions (mm) of horizontal guide lines. */
  h: number[];
}

/** Lines a moving box snaps to: page centre, the 20 mm margins, other elements' edges and centres. */
export function snapTargets(page: Pick<PageSpec, "width_mm" | "height_mm">, others: Box[]): SnapGuides {
  const v = [page.width_mm / 2, MARGIN_MM, page.width_mm - MARGIN_MM];
  const h = [page.height_mm / 2, MARGIN_MM, page.height_mm - MARGIN_MM];
  for (const b of others) {
    v.push(b.x, b.x + b.w / 2, b.x + b.w);
    h.push(b.y, b.y + b.h / 2, b.y + b.h);
  }
  return { v, h };
}

function nearest(points: number[], targets: number[], threshold: number): { delta: number; at: number } | null {
  let best: { delta: number; at: number } | null = null;
  for (const p of points) {
    for (const t of targets) {
      const d = t - p;
      if (Math.abs(d) <= threshold && (!best || Math.abs(d) < Math.abs(best.delta))) best = { delta: d, at: t };
    }
  }
  return best;
}

/**
 * Snaps a moved box: its left edge, centre or right edge to the nearest
 * vertical target, and its top, middle or bottom to the nearest horizontal one,
 * when within `threshold` mm. Returns the snapped position and the guides hit.
 */
export function snapMove(
  box: Box,
  targets: SnapGuides,
  threshold: number,
): { x: number; y: number; guides: SnapGuides } {
  const sx = nearest([box.x, box.x + box.w / 2, box.x + box.w], targets.v, threshold);
  const sy = nearest([box.y, box.y + box.h / 2, box.y + box.h], targets.h, threshold);
  return {
    x: roundMm(box.x + (sx?.delta ?? 0)),
    y: roundMm(box.y + (sy?.delta ?? 0)),
    guides: { v: sx ? [sx.at] : [], h: sy ? [sy.at] : [] },
  };
}

/** Snaps one value (a resized edge) to the nearest target. */
export function snapValue(value: number, targets: number[], threshold: number): { value: number; at: number | null } {
  const s = nearest([value], targets, threshold);
  return s ? { value: roundMm(value + s.delta), at: s.at } : { value: roundMm(value), at: null };
}
