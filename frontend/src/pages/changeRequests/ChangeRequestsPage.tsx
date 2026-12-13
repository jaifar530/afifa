// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-024 phase E: «طلبات التغيير» for the مشرفة (her أميرات' requests) and
// the admin (every request; those of أميرات without a مشرفة are theirs to
// decide). Pending first; «موافقة» with an optional note, «رفض» with a
// required note. The decided ones stay listed with who decided and when.

import { useState } from "react";
import { useTranslation } from "react-i18next";
import { CalendarClock } from "lucide-react";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { Button } from "../../components/ui/Button";
import { EmptyState } from "../../components/ui/EmptyState";
import { cn } from "@/lib/utils";
import { ChangeRequestSummary } from "../../components/changeRequests/ChangeRequestSummary";
import {
  changeRequestErrorKey,
  useChangeRequestsToDecide,
  useDecideChangeRequest,
  type ChangeRequest,
  type DecideFilter,
} from "../../data/changeRequests";

const FILTERS: DecideFilter[] = ["pending", "decided", "all"];

function DecideBox({ request }: { request: ChangeRequest }) {
  const { t } = useTranslation();
  const [note, setNote] = useState("");
  const [error, setError] = useState<string | null>(null);
  const decide = useDecideChangeRequest(
    () => setError(null),
    (m, err) => {
      const key = changeRequestErrorKey(err);
      setError(key ? t(key) : m);
    },
  );
  return (
    <div className="space-y-2" data-testid="decide-box">
      <label className="block text-sm font-medium text-[var(--color-text)]">
        {t("changeRequests.note")}
        <textarea
          className="mt-1 block min-h-16 w-full rounded-xl border border-gray-200 bg-white p-3 text-base md:text-sm"
          value={note}
          maxLength={500}
          placeholder={t("changeRequests.notePlaceholder")}
          onChange={(e) => setNote(e.target.value)}
        />
      </label>
      {error ? (
        <p className="text-sm text-red-600" role="alert">
          {error}
        </p>
      ) : null}
      <div className="flex flex-wrap gap-2">
        <Button
          type="button"
          size="sm"
          disabled={decide.isPending}
          onClick={() => decide.mutate({ id: request.id, approve: true, note })}
        >
          {t("changeRequests.approve")}
        </Button>
        <Button
          type="button"
          size="sm"
          variant="outline"
          className="text-red-700"
          disabled={decide.isPending}
          onClick={() => {
            if (!note.trim()) {
              setError(t("changeRequests.errors.note_required"));
              return;
            }
            decide.mutate({ id: request.id, approve: false, note });
          }}
        >
          {t("changeRequests.reject")}
        </Button>
      </div>
    </div>
  );
}

export function ChangeRequestsPage() {
  const { t } = useTranslation();
  const [filter, setFilter] = useState<DecideFilter>("pending");
  const list = useChangeRequestsToDecide(filter);
  const items = list.data ?? [];

  return (
    <PageShell title={t("changeRequests.decideTitle")} description={t("changeRequests.decideSubtitle")} contentClassName="space-y-4">
      <div className="flex flex-wrap gap-2" role="tablist" aria-label={t("changeRequests.filterLabel")}>
        {FILTERS.map((f) => (
          <button
            key={f}
            type="button"
            role="tab"
            aria-selected={filter === f}
            className={cn(
              "h-9 rounded-full border px-4 text-sm",
              filter === f
                ? "border-primary bg-primary text-primary-foreground"
                : "border-gray-200 bg-white text-[var(--color-text)]",
            )}
            onClick={() => setFilter(f)}
          >
            {t(`changeRequests.filter.${f}`)}
          </button>
        ))}
      </div>
      {list.isPending ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("common.loading")}</p>
      ) : list.isError ? (
        <p role="alert" className="text-sm text-red-700">
          {t("changeRequests.loadError")}
        </p>
      ) : items.length === 0 ? (
        <PageCard>
          <EmptyState
            className="border-0 bg-transparent py-8"
            icon={<CalendarClock className="h-10 w-10" />}
            title={filter === "pending" ? t("changeRequests.emptyPending") : t("changeRequests.empty")}
          />
        </PageCard>
      ) : (
        <ul className="space-y-3" data-testid="requests-to-decide">
          {items.map((r) => (
            <li key={r.id}>
              <ChangeRequestSummary
                request={r}
                showTeacher
                actions={r.status === "pending" && r.can_decide ? <DecideBox request={r} /> : undefined}
              />
            </li>
          ))}
        </ul>
      )}
    </PageShell>
  );
}
