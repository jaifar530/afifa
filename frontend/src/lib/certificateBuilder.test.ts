// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: the builder's document reducer (add, move, resize, reorder,
// duplicate, delete, lock, page changes) and its 50-step undo/redo history.

import { describe, expect, it } from "vitest";
import {
  builderReducer,
  HISTORY_LIMIT,
  initialBuilderState,
  snapMove,
  snapTargets,
  snapValue,
  type BuilderAction,
  type BuilderState,
} from "./certificateBuilder";
import { emptyDoc, newLineElement, newQrElement, newTextElement, type CertificateDoc } from "./certificates";

function run(state: BuilderState, ...actions: BuilderAction[]): BuilderState {
  return actions.reduce(builderReducer, state);
}

function withThree(): BuilderState {
  let s = initialBuilderState(emptyDoc());
  s = run(s, { type: "add", element: newTextElement(s.doc, "one") });
  s = run(s, { type: "add", element: newQrElement(s.doc) });
  s = run(s, { type: "add", element: newLineElement(s.doc) });
  return s;
}

describe("builderReducer", () => {
  it("adds an element, selects it and records one undo step", () => {
    const s0 = initialBuilderState(emptyDoc());
    const el = newTextElement(s0.doc, "نص");
    const s1 = run(s0, { type: "add", element: el });
    expect(s1.doc.elements.map((e) => e.id)).toEqual(["t1"]);
    expect(s1.selectedId).toBe("t1");
    expect(s1.past).toHaveLength(1);
    expect(s1.revision).toBe(1);
  });

  it("moves an element and keeps it inside the page, to 0.1 mm", () => {
    const s = withThree();
    const moved = run(s, { type: "move", id: "q1", x: 12.345, y: 30.06 });
    const qr = moved.doc.elements.find((e) => e.id === "q1")!;
    expect([qr.x, qr.y]).toEqual([12.3, 30.1]);
    const out = run(s, { type: "move", id: "q1", x: 500, y: -10 });
    const q = out.doc.elements.find((e) => e.id === "q1")!;
    // 297 mm page, 26 mm QR: the right-most position is 271.
    expect([q.x, q.y]).toEqual([271, 0]);
  });

  it("resizes by type: a text box, a QR stays square and at least 18 mm, a line keeps its thickness", () => {
    const s = withThree();
    const r1 = run(s, { type: "resize", id: "t1", box: { x: 30, y: 40, w: 100, h: 20 } });
    expect(r1.doc.elements[0]).toMatchObject({ x: 30, y: 40, w: 100, h: 20 });
    const r2 = run(s, { type: "resize", id: "q1", box: { x: 10, y: 10, w: 5, h: 8 } });
    expect(r2.doc.elements[1]).toMatchObject({ x: 10, y: 10, size: 18 });
    const r3 = run(s, { type: "resize", id: "l1", box: { x: 10, y: 50, w: 80, h: 0.4 } });
    expect(r3.doc.elements[2]).toMatchObject({ x: 10, y: 50, w: 80, thickness: 0.4 });
  });

  it("reorders the drawing order", () => {
    const s = run(withThree(), { type: "reorder", activeId: "l1", overId: "t1" });
    expect(s.doc.elements.map((e) => e.id)).toEqual(["l1", "t1", "q1"]);
  });

  it("duplicates next to the original with a new id, and deletes", () => {
    const s = run(withThree(), { type: "duplicate", id: "t1" });
    expect(s.doc.elements.map((e) => e.id)).toEqual(["t1", "t2", "q1", "l1"]);
    expect(s.selectedId).toBe("t2");
    const [a, b] = s.doc.elements;
    expect(b!.x).toBeCloseTo(Math.min(a!.x + 5, 297 - (a as { w: number }).w), 5);
    const d = run(s, { type: "delete", id: "t2" });
    expect(d.doc.elements.map((e) => e.id)).toEqual(["t1", "q1", "l1"]);
    expect(d.selectedId).toBeNull();
  });

  it("a locked element does not move or resize; locking is not an undo step", () => {
    const s = run(withThree(), { type: "toggleLock", id: "q1" });
    expect(s.locked).toEqual(["q1"]);
    expect(s.past).toHaveLength(3);
    const before = s.doc;
    expect(run(s, { type: "move", id: "q1", x: 1, y: 1 }).doc).toBe(before);
    expect(run(s, { type: "nudge", id: "q1", dx: 5, dy: 0 }).doc).toBe(before);
    expect(run(s, { type: "resize", id: "q1", box: { x: 0, y: 0, w: 40, h: 40 } }).doc).toBe(before);
    expect(run(s, { type: "toggleLock", id: "q1" }).locked).toEqual([]);
  });

  it("undoes and redoes, and a new change clears the redo list", () => {
    const s = withThree();
    const moved = run(s, { type: "move", id: "t1", x: 5, y: 5 });
    const undone = run(moved, { type: "undo" });
    expect(undone.doc).toBe(s.doc);
    expect(undone.future).toHaveLength(1);
    const redone = run(undone, { type: "redo" });
    expect(redone.doc).toBe(moved.doc);
    const branched = run(undone, { type: "move", id: "t1", x: 9, y: 9 });
    expect(branched.future).toHaveLength(0);
    expect(run(branched, { type: "redo" })).toBe(branched);
  });

  it("undo back to an empty page clears the selection of a removed element", () => {
    const s0 = initialBuilderState(emptyDoc());
    const s1 = run(s0, { type: "add", element: newQrElement(s0.doc) });
    const s2 = run(s1, { type: "undo" });
    expect(s2.doc.elements).toEqual([]);
    expect(s2.selectedId).toBeNull();
  });

  it("keeps at most 50 undo steps", () => {
    let s = withThree();
    for (let i = 0; i < HISTORY_LIMIT + 10; i += 1) s = run(s, { type: "move", id: "t1", x: i % 2 ? 10 : 20, y: 10 });
    expect(s.past).toHaveLength(HISTORY_LIMIT);
    for (let i = 0; i < HISTORY_LIMIT + 5; i += 1) s = run(s, { type: "undo" });
    expect(s.past).toHaveLength(0);
    expect(s.future).toHaveLength(HISTORY_LIMIT);
  });

  it("typing in one field makes one undo step; another field starts a new one", () => {
    let s = withThree();
    const start = s.past.length;
    for (const text of ["a", "ab", "abc"]) s = run(s, { type: "update", id: "t1", patch: { text }, coalesce: "text" });
    expect(s.past).toHaveLength(start + 1);
    s = run(s, { type: "update", id: "t1", patch: { size_pt: 30 }, coalesce: "size_pt" });
    expect(s.past).toHaveLength(start + 2);
    const undone = run(s, { type: "undo" }, { type: "undo" });
    expect((undone.doc.elements[0] as { text: string }).text).toBe("one");
  });

  it("changes the page size keeping centred elements centred, and the background colour", () => {
    const s = withThree();
    const portrait = run(s, { type: "page", patch: { width_mm: 210, height_mm: 297 } });
    const qr = portrait.doc.elements.find((e) => e.id === "q1") as { x: number; size: number };
    expect(qr.x + qr.size / 2).toBeCloseTo(105, 0);
    expect(portrait.doc.page).toMatchObject({ width_mm: 210, height_mm: 297 });
    const coloured = run(portrait, { type: "page", patch: { background_color: "#EEF2FB" } });
    expect(coloured.doc.page.background_color).toBe("#EEF2FB");
    expect(run(coloured, { type: "undo" }).doc).toBe(portrait.doc);
  });

  it("refuses a 61st element", () => {
    let doc: CertificateDoc = emptyDoc();
    let s = initialBuilderState(doc);
    for (let i = 0; i < 61; i += 1) {
      doc = s.doc;
      s = run(s, { type: "add", element: newLineElement(doc) });
    }
    expect(s.doc.elements).toHaveLength(60);
  });

  it("load resets the history", () => {
    const s = run(withThree(), { type: "load", doc: emptyDoc() });
    expect(s.past).toEqual([]);
    expect(s.revision).toBe(0);
  });
});

describe("snapping", () => {
  const page = { width_mm: 297, height_mm: 210 };

  it("snaps a box's centre to the page centre within the threshold", () => {
    const targets = snapTargets(page, []);
    const r = snapMove({ x: 120, y: 60, w: 56, h: 10 }, targets, 2);
    // centre 148 → 148.5
    expect(r.x).toBe(120.5);
    expect(r.guides.v).toEqual([148.5]);
  });

  it("snaps to the 20 mm margin and to another element's edge", () => {
    const targets = snapTargets(page, [{ x: 50, y: 100, w: 40, h: 10 }]);
    expect(snapMove({ x: 21.2, y: 150, w: 10, h: 10 }, targets, 2).x).toBe(20);
    expect(snapMove({ x: 60, y: 109, w: 30, h: 5 }, targets, 2)).toMatchObject({ x: 60, y: 110 });
    expect(snapValue(88.9, targets.v, 2)).toEqual({ value: 90, at: 90 });
    expect(snapValue(200, targets.v, 2).at).toBeNull();
  });
});
