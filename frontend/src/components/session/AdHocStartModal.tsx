// SPDX-License-Identifier: AGPL-3.0-or-later
// Copyright (C) 2026 Hamza Ghandouri <hamza.ghandouri@gmail.com> - https://miqraa.org

import { useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import type { QuranRiwaya, RecitationPublic, TurnType } from "../../types";
import { getSurahAyahCount } from "../../lib/quranService";
import type { Riwaya } from "../../lib/quranService";
import { Modal } from "../ui/Modal";
import { Button } from "../ui/Button";
import { SurahPicker } from "../recitations/SurahPicker";
import { FormSelect } from "../ui/select";
import { useCreateAndStartRecitation } from "../../data/recitations";
import { courseSurahOf, defaultSurahFor } from "../../lib/courseSurah";
import { ayahAfterStop, stopInSurah } from "../../lib/turnStart";
import { formatLocaleNumber } from "../../lib/formatLocaleNumber";
import type { StudentMemoryRow } from "../../data/rooms";

export interface AdHocStartModalProps {
  open: boolean;
  onClose: () => void;
  studentId: string | null;
  sessionId: string;
  roomId: string;
  riwaya: QuranRiwaya;
  /** AF-049: the حلقة's مقرر سورة; the turn opens on it and the picker pins it. */
  courseSurah?: number | null;
  /**
   * AF-049 T3: the series' students memory the live page already loads; «من
   * آية» starts after the chosen student's last stop in the مقرر's سورة.
   */
  studentMemory?: readonly StudentMemoryRow[] | null;
  onSuccess: (rec: RecitationPublic) => void;
  onErrorMessage: (message: string) => void;
}

export function AdHocStartModal({
  open,
  onClose,
  studentId,
  sessionId,
  roomId,
  riwaya,
  courseSurah,
  studentMemory,
  onSuccess,
  onErrorMessage,
}: AdHocStartModalProps) {
  const { t, i18n } = useTranslation();
  const isRtl = i18n.language === "ar";
  const riw = riwaya as Riwaya;
  const pinnedSurah = courseSurahOf(courseSurah);
  // AF-049 (D11): a new turn opens on the مقرر's سورة, else سورة 1 as before.
  const [surah, setSurah] = useState<number | null>(() => defaultSurahFor(pinnedSurah));
  /** She chose a سورة herself in this turn. */
  const surahTouchedRef = useRef(false);
  /** AF-049 T3: she typed an آية herself in this turn. */
  const ayahTouchedRef = useRef(false);
  const wasOpenRef = useRef(false);
  const lastStudentRef = useRef(studentId);
  // AF-049 T3: the آية after her last stop in the مقرر's سورة (else 1).
  // AF-052: her newest stop may be outside the سورة; then the server's
  // `surah_last_stop` gives her place in it.
  const lastStop = stopInSurah(
    studentMemory?.find((m) => m.student_id === studentId),
    pinnedSurah,
  );
  const afterStop =
    pinnedSurah != null ? ayahAfterStop(lastStop, pinnedSurah, getSurahAyahCount(pinnedSurah, riw)) : null;
  const startAyah = afterStop ?? 1;
  const [ayahStart, setAyahStart] = useState(startAyah);
  const [ayahEnd, setAyahEnd] = useState(startAyah);
  const [turnType, setTurnType] = useState<TurnType>("dars");
  const [error, setError] = useState<string | null>(null);

  // The dialog stays mounted for the whole حلقة. With a مقرر سورة each turn is
  // a new recitation: every opening (and another student) starts on that سورة,
  // «من آية» after her last stop in it (T3), else آية 1. With none, her last
  // pick stays between turns, as before AF-049. A سورة arriving while the
  // dialog is mounted is followed until she picks one; so is a stop arriving
  // while she has touched neither the سورة nor the آيات.
  useEffect(() => {
    const justOpened = open && !wasOpenRef.current;
    wasOpenRef.current = open;
    const studentChanged = studentId !== lastStudentRef.current;
    lastStudentRef.current = studentId;
    if (pinnedSurah != null && open && (justOpened || studentChanged)) {
      surahTouchedRef.current = false;
      ayahTouchedRef.current = false;
      setSurah(pinnedSurah);
      setAyahStart(startAyah);
      setAyahEnd(startAyah);
      return;
    }
    if (surahTouchedRef.current) return;
    setSurah(defaultSurahFor(pinnedSurah));
    if (pinnedSurah != null && open && !ayahTouchedRef.current) {
      setAyahStart(startAyah);
      setAyahEnd(startAyah);
    }
  }, [open, pinnedSurah, studentId, startAyah]);

  const surahNum = surah ?? 1;
  const maxAyah = getSurahAyahCount(surahNum, riw);
  const lang = i18n.language || "ar";
  const ofTotal = t("recitations.fromAyahTotal", { total: formatLocaleNumber(maxAyah, lang) });

  const adHocMutation = useCreateAndStartRecitation(
    (started) => {
      onSuccess(started);
      onClose();
    },
    (message) => {
      setError(message);
      onErrorMessage(message);
    },
  );

  const submitting = adHocMutation.isPending;

  const handleSubmit = () => {
    if (!studentId || surah == null) return;
    setError(null);
    adHocMutation.mutate({
      studentId,
      surahNum,
      ayahStart,
      ayahEnd,
      turnType,
      maxAyah,
      roomId,
      sessionId,
      riwaya,
    });
  };

  return (
    <Modal open={open} title={t("liveSession.adHocTitle")} onClose={onClose}>
      <div className="space-y-4">
        <div>
          <label className="mb-1 block text-xs font-medium text-muted-foreground">{t("recitations.surah")}</label>
          <SurahPicker
            value={surah}
            onChange={(n) => {
              surahTouchedRef.current = true;
              setSurah(n);
              // T3: untouched آيات follow: after her stop on the مقرر's سورة, else 1.
              if (pinnedSurah != null && !ayahTouchedRef.current) {
                const a = n === pinnedSurah ? startAyah : 1;
                setAyahStart(a);
                setAyahEnd(a);
              }
            }}
            riwaya={riwaya}
            className="w-full"
            pinned={pinnedSurah}
          />
        </div>
        <div className="grid grid-cols-2 gap-3">
          <label className="flex flex-col gap-1 text-xs">
            <span className="text-muted-foreground">{t("recitations.ayahStart")}</span>
            <span className="flex min-w-0 items-center gap-2">
              <input
                type="number"
                min={1}
                max={maxAyah}
                className="h-9 min-w-0 flex-1 rounded-lg border border-input bg-background px-2 text-sm"
                value={ayahStart}
                onChange={(e) => {
                  ayahTouchedRef.current = true;
                  setAyahStart(Number(e.target.value));
                }}
              />
              {/* AF-049 T3: «من ٣٠» beside the box. */}
              <span className="shrink-0 text-muted-foreground" data-testid="adhoc-ayah-total">
                {ofTotal}
              </span>
            </span>
          </label>
          <label className="flex flex-col gap-1 text-xs">
            <span className="text-muted-foreground">{t("recitations.ayahEnd")}</span>
            <span className="flex min-w-0 items-center gap-2">
              <input
                type="number"
                min={1}
                max={maxAyah}
                className="h-9 min-w-0 flex-1 rounded-lg border border-input bg-background px-2 text-sm"
                value={ayahEnd}
                onChange={(e) => {
                  ayahTouchedRef.current = true;
                  setAyahEnd(Number(e.target.value));
                }}
              />
              {/* AF-049 T3: «من ٣٠» beside the box. */}
              <span className="shrink-0 text-muted-foreground" data-testid="adhoc-ayah-total">
                {ofTotal}
              </span>
            </span>
          </label>
        </div>
        {/* AF-049 T3: where she stopped in the مقرر's سورة, when «من آية» follows it. */}
        {afterStop != null && surah === pinnedSurah && lastStop ? (
          <p className="-mt-2 text-xs text-muted-foreground" data-testid="adhoc-last-stop">
            {t("recitations.fromAyahLastStop", { ayah: formatLocaleNumber(lastStop.ayah_end, lang) })}
          </p>
        ) : null}
        <label className="flex flex-col gap-1 text-xs">
          <span className="text-muted-foreground">{t("liveSession.turnTypeLabel")}</span>
          <FormSelect
            value={String(turnType)}
            onValueChange={(v) => setTurnType(v as TurnType)}
            dir={isRtl ? "rtl" : "ltr"}
            options={[
              { value: "dars", label: t("sessions.tab_dars") },
              { value: "tathbit", label: t("sessions.tab_tathbit") },
              { value: "muraja", label: t("sessions.tab_muraja") },
            ]}
            triggerClassName="h-9 w-full rounded-lg border border-input bg-background px-2 text-sm"
          />
        </label>
        {error ? <p className="text-sm text-red-600">{error}</p> : null}
        <div className="flex justify-end gap-2 pt-2">
          <Button type="button" variant="secondary" onClick={onClose} disabled={submitting}>
            {t("common.cancel")}
          </Button>
          <Button type="button" onClick={() => void handleSubmit()} disabled={submitting || !studentId || surah == null}>
            {t("liveSession.actionGiveMic")}
          </Button>
        </div>
      </div>
    </Modal>
  );
}
