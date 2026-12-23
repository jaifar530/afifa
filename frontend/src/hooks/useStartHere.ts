// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-050 (plan 4.3, D7, D22): the «ابدئي من هنا» card's state for the home
// pages. `shown` (facts in hand, a step still open, the card unfolded) is the one
// condition under which a home page hides its set-up blocks; folded, gone or
// without facts, every block behaves as on `main`.

import { useCallback, useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { useGuidance } from "../data/guidance";
import { buildSteps, buildTeachingSteps, type DateFormat, type FirstSteps } from "../lib/firstSteps";
import { DEFAULT_TIMEZONE, formatSessionTime } from "../lib/sessionTime";
import { useAuthStore } from "../stores/authStore";
import { useLocaleDate } from "./useLocaleDate";

const FOLD_PREFIX = "afifa.startHere.v1.";

function readFold(userId: string | null): string | null {
  if (!userId) return null;
  try {
    return localStorage.getItem(FOLD_PREFIX + userId);
  } catch {
    return null;
  }
}

function writeFold(userId: string, yearKey: string | null): void {
  try {
    if (yearKey === null) localStorage.removeItem(FOLD_PREFIX + userId);
    else localStorage.setItem(FOLD_PREFIX + userId, yearKey);
  } catch {
    // The fold is cosmetic: losing it only shows the card unfolded.
  }
}

export interface StartHereState {
  result: FirstSteps | null;
  /** The card is drawn (folded or not). */
  visible: boolean;
  /** The card is drawn unfolded: the home page hides its set-up blocks. */
  shown: boolean;
  folded: boolean;
  fold: () => void;
  unfold: () => void;
}

/**
 * `teaching` (AF-065 phase 2): the أميرة's steps inside «حلقاتي» of a مشرفة
 * المنصة, folded on its own.
 */
export function useStartHere(card: "own" | "teaching" = "own"): StartHereState {
  const user = useAuthStore((s) => s.user);
  const { i18n } = useTranslation();
  const dates = useLocaleDate();
  const guidance = useGuidance();
  const facts = guidance.data ?? null;
  const userId = user?.id ?? null;
  const foldId = userId && card === "teaching" ? `${userId}.teaching` : userId;
  const [foldKey, setFoldKey] = useState<string | null>(() => readFold(foldId));

  const fmt = useMemo<DateFormat>(
    () => ({
      // Same look as `instant` (weekday, day, month name), not «03/01/2027».
      day: (ymd) => dates.weekdayDate(`${ymd}T12:00:00Z`),
      instant: (iso) => formatSessionTime(iso, DEFAULT_TIMEZONE, user?.timezone, i18n.language || "ar").primary,
    }),
    [dates, user?.timezone, i18n.language],
  );

  const result = useMemo(
    () => (card === "teaching" ? buildTeachingSteps(facts, fmt) : buildSteps(user, facts, fmt)),
    [card, user, facts, fmt],
  );
  const visible = !!result && !result.allDone;
  const folded = visible && foldKey !== null && foldKey === result.yearKey;

  const fold = useCallback(() => {
    if (!foldId || !result) return;
    writeFold(foldId, result.yearKey);
    setFoldKey(result.yearKey);
  }, [foldId, result]);
  const unfold = useCallback(() => {
    if (!foldId) return;
    writeFold(foldId, null);
    setFoldKey(null);
  }, [foldId]);

  return { result, visible, shown: visible && !folded, folded, fold, unfold };
}
