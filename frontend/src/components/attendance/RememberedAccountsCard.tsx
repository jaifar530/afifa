// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-035 (plan 5.9.7): the Google accounts the أميرة tied to a student of this
// سلسلة («تذكّري هذا الحساب لها في هذه السلسلة»), each with «إزالة». Shown to
// the sheet's readers only (the server answers 403 to anyone else) and only
// when there is at least one; nothing for a سلسلة that never used Google Meet.
// W3: the name in Meet is B3's `display_name` (`known_as` says whose account it
// is); the أميرة's own «هذه أنا» account is listed too, marked as hers, so a
// wrong claim can be removed here.

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { KeyRound } from "lucide-react";
import { Button } from "../ui/Button";
import { PageCard } from "../layout/PageCard";
import { attendanceErrorKey, useForgetMeetIdentity, useMeetIdentities, type MeetIdentity } from "../../data/attendance";
import { useLocaleDate } from "../../hooks/useLocaleDate";

export function RememberedAccountsCard({ roomId, enabled = true }: { roomId: string; enabled?: boolean }) {
  const { t } = useTranslation();
  const dates = useLocaleDate();
  const query = useMeetIdentities(roomId, enabled);
  const [message, setMessage] = useState<{ kind: "ok" | "error"; text: string } | null>(null);
  const forget = useForgetMeetIdentity(roomId, (err) => setMessage({ kind: "error", text: t(attendanceErrorKey(err)) }));

  const items = query.data ?? [];
  if (!enabled || query.isError || items.length === 0) {
    return message?.kind === "ok" ? (
      <p role="status" className="text-sm text-emerald-800">
        {message.text}
      </p>
    ) : null;
  }

  const remove = (it: MeetIdentity) => {
    if (!window.confirm(t("att.meet.remembered.removeConfirm", { name: it.name }))) return;
    setMessage(null);
    forget.mutate(it.google_user_id, {
      onSuccess: () => setMessage({ kind: "ok", text: t("att.meet.remembered.removed") }),
    });
  };

  return (
    <PageCard>
      <section className="min-w-0 space-y-3" data-testid="remembered-accounts" aria-labelledby={`remembered-${roomId}`}>
        <div>
          <h2 id={`remembered-${roomId}`} className="flex items-center gap-2 text-lg font-semibold text-[var(--color-text)]">
            <KeyRound className="size-5 shrink-0 text-[var(--color-primary)]" aria-hidden />
            {t("att.meet.remembered.title")}
          </h2>
          <p className="mt-1 text-sm text-[var(--color-text-muted)]">{t("att.meet.remembered.hint")}</p>
        </div>
        <ul className="divide-y divide-border rounded-xl border border-border">
          {items.map((it) => (
            <li
              key={it.google_user_id}
              className="flex min-w-0 flex-wrap items-center justify-between gap-2 p-3"
              data-testid={`remembered-${it.google_user_id}`}
            >
              <div className="min-w-0">
                <p className="break-words font-medium text-[var(--color-text)]">
                  <bdi>{it.name}</bdi>
                  {it.known_as === "teacher" ? (
                    <span className="ms-2 text-xs font-normal text-[var(--color-text-muted)]" data-testid="remembered-teacher">
                      {t("att.meet.remembered.teacherAccount")}
                    </span>
                  ) : null}
                </p>
                <p className="break-words text-xs text-[var(--color-text-muted)]">
                  {[
                    it.display_name ? t("att.meet.remembered.knownAs", { name: `⁨${it.display_name}⁩` }) : null,
                    it.confirmed_at ? t("att.meet.remembered.since", { date: dates.medium(it.confirmed_at) }) : null,
                  ]
                    .filter(Boolean)
                    .join(" · ")}
                </p>
              </div>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="min-h-10"
                disabled={forget.isPending}
                onClick={() => remove(it)}
              >
                {t("att.meet.remembered.remove")}
              </Button>
            </li>
          ))}
        </ul>
        {message ? (
          <p role={message.kind === "error" ? "alert" : "status"} className={message.kind === "error" ? "text-sm text-red-700" : "text-sm text-emerald-800"}>
            {message.text}
          </p>
        ) : null}
      </section>
    </PageCard>
  );
}
