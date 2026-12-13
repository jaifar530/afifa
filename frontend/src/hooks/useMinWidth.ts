// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: true while the window is at least `px` wide (the builder needs
// 1024 px). Uses matchMedia when the browser has it, the window width if not.

import { useEffect, useState } from "react";

function matches(px: number): boolean {
  if (typeof window === "undefined") return true;
  if (typeof window.matchMedia === "function") return window.matchMedia(`(min-width: ${px}px)`).matches;
  return window.innerWidth >= px;
}

export function useMinWidth(px: number): boolean {
  const [wide, setWide] = useState(() => matches(px));
  useEffect(() => {
    const update = () => setWide(matches(px));
    update();
    if (typeof window.matchMedia === "function") {
      const mql = window.matchMedia(`(min-width: ${px}px)`);
      mql.addEventListener?.("change", update);
      return () => mql.removeEventListener?.("change", update);
    }
    window.addEventListener("resize", update);
    return () => window.removeEventListener("resize", update);
  }, [px]);
  return wide;
}
