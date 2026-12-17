// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-046 (build notes 1.2, D7): «إعدادات المقررات» on «المقررات», its own
// endpoint (`GET/PUT /api/admin/course-settings`). Three settings: parallel
// مقررات (super admin only: read-only without `can_change_parallel`), the limit
// of مقررات per أميرة in a year (1..10) and the approval of her series. Saving
// sends only what changed; turning approval off asks first and then says how
// many series it approved (`approved_now`). Without `operations_settings` the
// card is read-only. Hidden when the endpoint does not answer (older server).
// AF-049 W2 (plan 4.4, M20, M21, D25): the setting reads «عدد المقررات في
// العام», a choice of two («مقرر واحد…», the default, or «عدة مقررات…»); it
// still saves `parallel_courses` (one = false). The limit per أميرة shows, is
// checked and is sent only while "several" is chosen. Turning to one while a
// year holds two is refused `several_courses_in_year`, shown with the years
// and their مقررات.

import { useId, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { PageCard } from "../layout/PageCard";
import { Button } from "../ui/Button";
import { courseInputClass } from "./CourseForm";
import {
  TEACHER_LIMIT_MAX,
  TEACHER_LIMIT_MIN,
  courseErrorText,
  courseSettingsDiff,
  useCourseSettings,
  useSaveCourseSettings,
  type CourseSettings,
} from "../../data/courses";
import { can } from "../../lib/permissions";
import { useAuthStore } from "../../stores/authStore";

type Message = { ok: boolean; text: string } | null;

export function CourseSettingsCard() {
  const settings = useCourseSettings();
  // Kept here: saving refetches the settings, which remounts the form.
  const [message, setMessage] = useState<Message>(null);
  if (!settings.data) return null;
  // Remount on a new answer so the fields start from the stored values.
  return (
    <SettingsForm key={JSON.stringify(settings.data)} stored={settings.data} message={message} setMessage={setMessage} />
  );
}

function SettingsForm({
  stored,
  message,
  setMessage,
}: {
  stored: CourseSettings;
  message: Message;
  setMessage: (m: Message) => void;
}) {
  const { t } = useTranslation();
  const user = useAuthStore((s) => s.user);
  const mayEdit = can(user, "operations_settings");
  const [parallel, setParallel] = useState(stored.parallel_courses);
  const [limit, setLimit] = useState(String(stored.teacher_course_limit));
  const [approval, setApproval] = useState(stored.series_approval);
  // Phase R: the server answers `approved_now` on every save (0 unless approval
  // was turned off); the count is told only when this save turned it off.
  const turningOff = useRef(false);
  const save = useSaveCourseSettings(
    (r) =>
      setMessage({
        ok: true,
        // Approval turned off: always give the count, 0 included.
        text:
          turningOff.current && typeof r.approved_now === "number"
            ? t("courses.settings.approvedNow", { n: r.approved_now })
            : t("courses.settings.saved"),
      }),
    (m, err) => setMessage({ ok: false, text: courseErrorText(t, err, m) }),
  );

  function submit() {
    setMessage(null);
    // AF-049: the limit means something only with several مقررات (D25).
    const n = Number(limit.trim());
    if (parallel && (!/^\d{1,2}$/.test(limit.trim()) || n < TEACHER_LIMIT_MIN || n > TEACHER_LIMIT_MAX)) {
      setMessage({ ok: false, text: t("courses.settings.limitInvalid") });
      return;
    }
    const body = courseSettingsDiff(stored, {
      parallel_courses: parallel,
      ...(parallel ? { teacher_course_limit: n } : {}),
      series_approval: approval,
    });
    if (Object.keys(body).length === 0) {
      setMessage({ ok: true, text: t("courses.settings.saved") });
      return;
    }
    if (body.series_approval === false && !window.confirm(t("courses.settings.approvalOffConfirm"))) return;
    turningOff.current = body.series_approval === false;
    save.mutate(body);
  }

  const parallelLocked = !mayEdit || !stored.can_change_parallel;
  const groupId = useId();
  const radioClass = "mt-1 h-4 w-4 shrink-0";
  return (
    <PageCard data-testid="course-settings">
      <h2 className="text-base font-semibold text-[var(--color-text)]">{t("courses.settings.title")}</h2>
      <p className="mt-1 text-sm text-[var(--color-text-muted)]">
        {mayEdit ? t("courses.settings.hint") : t("courses.settings.readOnly")}
      </p>
      <div className="mt-3 space-y-4">
        <div role="radiogroup" aria-labelledby={`${groupId}-label`} className="min-w-0" data-testid="setting-per-year">
          <p id={`${groupId}-label`} className="text-sm font-medium text-[var(--color-text)]">
            {t("courses.settings.perYear")}
          </p>
          <div className="mt-2 space-y-2">
            <label className="flex items-start gap-3">
              <input
                type="radio"
                name={`${groupId}-per-year`}
                className={radioClass}
                checked={!parallel}
                disabled={parallelLocked}
                onChange={() => setParallel(false)}
                data-testid="setting-one"
              />
              <span className="min-w-0 break-words text-sm text-[var(--color-text)]">{t("courses.settings.perYearOne")}</span>
            </label>
            <label className="flex items-start gap-3">
              <input
                type="radio"
                name={`${groupId}-per-year`}
                className={radioClass}
                checked={parallel}
                disabled={parallelLocked}
                onChange={() => setParallel(true)}
                data-testid="setting-parallel"
              />
              <span className="min-w-0 break-words text-sm text-[var(--color-text)]">{t("courses.settings.perYearSeveral")}</span>
            </label>
          </div>
          {!stored.can_change_parallel ? (
            <p className="mt-1 text-xs font-medium text-amber-900" data-testid="parallel-read-only">
              {t("courses.settings.parallelReadOnly")}
            </p>
          ) : null}
        </div>
        {parallel ? (
          <div className="min-w-0">
            <label className="block min-w-0 text-sm font-medium text-[var(--color-text)]">
              {t("courses.settings.limit")}
              <input
                type="number"
                inputMode="numeric"
                min={TEACHER_LIMIT_MIN}
                max={TEACHER_LIMIT_MAX}
                step={1}
                className={`${courseInputClass} mt-1 sm:max-w-40`}
                value={limit}
                disabled={!mayEdit}
                onChange={(e) => setLimit(e.target.value)}
                data-testid="setting-limit"
                aria-describedby="course-limit-hint"
              />
            </label>
            <p id="course-limit-hint" className="mt-1 text-xs text-[var(--color-text-muted)]">
              {t("courses.settings.limitHelp")}
            </p>
          </div>
        ) : null}
        <label className="flex items-start gap-3">
          <input
            type="checkbox"
            className="mt-1"
            checked={approval}
            disabled={!mayEdit}
            onChange={(e) => setApproval(e.target.checked)}
            data-testid="setting-approval"
          />
          <span className="min-w-0">
            <span className="block text-sm font-medium text-[var(--color-text)]">{t("courses.settings.approval")}</span>
            <span className="block text-xs text-[var(--color-text-muted)]">{t("courses.settings.approvalHelp")}</span>
          </span>
        </label>
      </div>
      {message ? (
        <p
          className={`mt-3 text-sm ${message.ok ? "text-[#1B5E20]" : "text-red-600"}`}
          role={message.ok ? "status" : "alert"}
          data-testid="settings-message"
        >
          {message.text}
        </p>
      ) : null}
      {mayEdit ? (
        <div className="mt-3">
          <Button type="button" size="sm" disabled={save.isPending} onClick={submit} data-testid="settings-save">
            {t("courses.settings.save")}
          </Button>
        </div>
      ) : null}
    </PageCard>
  );
}
