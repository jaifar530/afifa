// SPDX-License-Identifier: AGPL-3.0-or-later

// Copy a text to the clipboard (moved from AF-018's certificate buttons for
// AF-066's help-video links). The clipboard API first, then the old
// `execCommand("copy")`; false when both are refused, so the caller can
// offer the text to copy by hand.

export async function copyText(text: string): Promise<boolean> {
  try {
    if (navigator.clipboard?.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    /* fall back below */
  }
  try {
    const area = document.createElement("textarea");
    area.value = text;
    area.setAttribute("readonly", "");
    area.style.position = "fixed";
    area.style.opacity = "0";
    document.body.appendChild(area);
    area.select();
    const ok = document.execCommand("copy");
    area.remove();
    return ok;
  } catch {
    return false;
  }
}
