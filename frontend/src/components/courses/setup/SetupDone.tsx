// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-049 (WZ1, plan 4.5 «ما التالي», D23): after the مقرر is made. Published,
// saved as a draft, or made but not published (with «نشر» again). The launch
// e-mail is one button, never sent by itself (100 e-mails a day on the free
// plan). Then «تابعي سلاسل الأميرات», the registration dates, what the copy
// skipped or needs (`CloneSummary`), and «فتح صفحة المقرر».

import { useState } from "react";
import { Link } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { Button } from "../../ui/Button";
import { CloneSummary } from "../../../pages/admin/CourseDetailPage";
import { courseErrorText, courseTitle, useCourseTeachers, useSendInvitations, type CloneResult, type Course } from "../../../data/courses";
import { useLocaleDate } from "../../../hooks/useLocaleDate";

export type DoneState = "published" | "draft" | "publishFailed";

export function SetupDone({
  course,
  state,
  onPublish,
  publishing,
}: {
  course: Course | CloneResult;
  state: DoneState;
  onPublish: () => void;
  publishing: boolean;
}) {
  const { t, i18n } = useTranslation();
  const { mediumTime } = useLocaleDate();
  const teachers = useCourseTeachers(course.id);
  const [inviteMessage, setInviteMessage] = useState<{ ok: boolean; text: string } | null>(null);
  const invite = useSendInvitations(
    course.id,
    (r) => setInviteMessage({ ok: true, text: t("courses.invite.result", { sent: r.sent, recent: r.skipped_recent, hasSeries: r.skipped_has_series }) }),
    (m, err) => setInviteMessage({ ok: false, text: courseErrorText(t, err, m) }),
  );
  const title = courseTitle(t, course, i18n.language);
  const clone = "drafts" in course ? course : null;
  const published = state === "published";

  return (
    <div className="space-y-4" data-testid="setup-done">
      {state === "publishFailed" ? (
        <div className="space-y-2 rounded-xl border border-amber-200 bg-amber-50 p-3 text-sm text-amber-900" role="alert" data-testid="publish-failed">
          <p className="font-medium">{t("courses.setup.done.publishFailed")}</p>
          <Button type="button" size="sm" disabled={publishing} onClick={onPublish} data-testid="publish-again">
            {t("courses.admin.publish")}
          </Button>
        </div>
      ) : (
        <p className="rounded-xl border border-[#1B5E20]/30 bg-[#E8F5E9] p-3 text-sm font-semibold text-[#1B5E20]" role="status" data-testid="done-status">
          {t(published ? "courses.setup.done.published" : "courses.setup.done.draft", { course: title, year: course.academic_year })}
        </p>
      )}
      <ol className="space-y-3">
        <li className="space-y-2 rounded-xl border border-gray-100 p-3" data-testid="done-invite">
          {published ? (
            <>
              <Button
                type="button"
                disabled={invite.isPending || teachers.isPending}
                onClick={() => {
                  setInviteMessage(null);
                  invite.mutate({ only_without_series: false });
                }}
              >
                {t("courses.setup.done.invite", { n: teachers.data?.length ?? 0 })}
              </Button>
              <p className="text-xs text-[var(--color-text-muted)]">{t("courses.setup.done.inviteManual")}</p>
              {inviteMessage ? (
                <p className={inviteMessage.ok ? "text-sm text-[#1B5E20]" : "text-sm text-red-600"} role={inviteMessage.ok ? "status" : "alert"}>
                  {inviteMessage.text}
                </p>
              ) : null}
            </>
          ) : (
            <p className="text-sm text-[var(--color-text-muted)]">{t("courses.invite.publishFirst")}</p>
          )}
        </li>
        <li className="rounded-xl border border-gray-100 p-3 text-sm">
          <Link className="font-semibold text-[var(--color-primary)] underline underline-offset-2" to="/supervision/series">
            {t("courses.setup.done.follow")}
          </Link>
        </li>
        <li className="rounded-xl border border-gray-100 p-3 text-sm text-[var(--color-text)]" data-testid="done-registration">
          {t("courses.setup.done.registration", { opens: mediumTime(course.registration_opens_at), closes: mediumTime(course.registration_closes_at) })}
        </li>
        {clone ? (
          <li className="space-y-2" data-testid="done-copy">
            {clone.drafts > 0 ? <p className="text-sm text-[var(--color-text)]">{t("courses.setup.done.drafts", { n: clone.drafts })}</p> : null}
            <CloneSummary result={clone} notesOnly />
          </li>
        ) : null}
      </ol>
      <Button asChild variant="outline">
        <Link to={`/admin/courses/${course.id}`} data-testid="done-open">
          {t("courses.setup.done.openCourse")}
        </Link>
      </Button>
    </div>
  );
}
