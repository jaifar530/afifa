// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-069: «٢٠» typed or pasted in a number field counts as 20. A browser drops
// Arabic digits from `type="number"` before the page sees them, and the phone
// and code fields strip what is not 0-9, so the digits are changed on their
// way in, in one place for every field of the site (installed in `main.tsx`).
// Text fields (names, messages) keep what is typed.

/** Arabic-Indic (٠-٩) and Persian (۰-۹) digits as 0-9, «٫» as a decimal point. */
export function toLatinDigits(text: string): string {
  return text
    .replace(/[٠-٩]/g, (d) => String(d.charCodeAt(0) - 0x0660))
    .replace(/[۰-۹]/g, (d) => String(d.charCodeAt(0) - 0x06f0))
    .replace(/٫/g, ".");
}

const NUMERIC_MODES = ["numeric", "decimal", "tel"];

function numberField(target: EventTarget | null): HTMLInputElement | null {
  if (!(target instanceof HTMLInputElement) || target.readOnly || target.disabled) return null;
  const numeric =
    target.type === "number" ||
    target.type === "tel" ||
    NUMERIC_MODES.includes(target.getAttribute("inputmode") ?? "");
  return numeric ? target : null;
}

/** Writes at the cursor as if typed: `input` fires, so React sees it, and undo works. */
function insertAtCursor(field: HTMLInputElement, text: string): void {
  if (typeof document.execCommand === "function" && document.execCommand("insertText", false, text)) return;
  // No `insertText` command: write the value itself. A number field tells no
  // cursor position, so the text goes to the end there.
  const { value, selectionStart, selectionEnd } = field;
  const from = selectionStart ?? value.length;
  const next = value.slice(0, from) + text + value.slice(selectionEnd ?? from);
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")?.set?.call(field, next);
  field.dispatchEvent(new Event("input", { bubbles: true }));
}

/** Makes every number field under `root` accept Arabic digits. Returns the undo. */
export function acceptArabicDigits(root: Document = document): () => void {
  function onBeforeInput(e: InputEvent) {
    const text = e.data;
    if (!text || !e.cancelable) return;
    const latin = toLatinDigits(text);
    if (latin === text) return;
    const field = numberField(e.target);
    if (!field) return;
    e.preventDefault();
    insertAtCursor(field, latin);
  }
  root.addEventListener("beforeinput", onBeforeInput, true);
  return () => root.removeEventListener("beforeinput", onBeforeInput, true);
}
