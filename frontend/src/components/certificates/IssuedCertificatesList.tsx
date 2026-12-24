// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: issued certificates. «الشهادات الصادرة» (admin, every certificate,
// with filters) and «ما أصدرتُه» (staff: the server answers the ones she
// issued or in her halaqat; revoke and re-issue only on the ones she issued).
// AF-047: each certificate in force says whether the student has it
// («بانتظار التسليم» / «سُلِّمت للطالبة»); filters «التسليم», series and (the
// platform team) مقرر; whoever holds `certificates_release` hands over one, a
// selection, a whole series or a whole مقرر, and may revoke or re-issue a
// held certificate of her scope (an أميرة's she has to refuse).
// AF-049 W2 (SM6, M28): the «مقرر» filter names each مقرر with its year
// («مقرر سورة الملك · 1448»). It stays with a single مقرر: it is the way to
// hand over a whole مقرر.
// AF-069: where the table does not fit (a phone), each certificate is a block
// with its buttons under it, not a row that hides them to the side.

import { useEffect, useState } from "react";
import { useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { ChevronLeft, ChevronRight, RotateCcw, Search, Send, XCircle } from "lucide-react";
import { Button } from "../ui/Button";
import { EmptyState } from "../ui/EmptyState";
import { CertificateReleaseBadge, CertificateStatusBadge } from "./CertificateStatusBadge";
import { CertificateFileButtons } from "./CertificateFileButtons";
import { ReissueCertificateDialog, RevokeCertificateDialog } from "./CertificateActionDialogs";
import { ReleaseCertificatesDialog, type ReleaseRequest } from "./ReleaseCertificatesDialog";
import { useCertificatesList, useHeldCertificates } from "../../data/certificates";
import { useRoomsList } from "../../data/rooms";
import { courseTitle, courseTitleWithYear, useAdminCourses } from "../../data/courses";
import { useAuthStore } from "../../stores/authStore";
import { can } from "../../lib/permissions";
import { useDebouncedValue } from "../../hooks/useDebouncedValue";
import { formatIssuedOn, kindLabel, ltr } from "../../lib/certificateFormat";
import { certificateErrorMessage } from "../../lib/certificateErrors";
import { isHandedOver, isHeld, RELEASE_MAX_IDS, type Certificate, type TemplateListItem } from "../../lib/certificates";

const SELECT_CLASS =
  "h-10 rounded-xl border border-input bg-[var(--color-surface)] px-3 text-sm text-foreground outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/50";

/** A cell; in a narrow list a line of the block, led by its column's name (`data-label`). */
const CELL =
  "px-3 py-2 @max-4xl:flex @max-4xl:basis-full @max-4xl:gap-2 @max-4xl:px-0 @max-4xl:py-0.5 " +
  "@max-4xl:before:w-20 @max-4xl:before:shrink-0 @max-4xl:before:text-[var(--color-text-muted)] @max-4xl:before:content-[attr(data-label)]";
const HEAD = "px-3 py-2 text-start font-medium @max-4xl:hidden";

export function IssuedCertificatesList({
  mode,
  userId,
  templates = [],
}: {
  /** `all`: the admin's list with filters; `mine`: «ما أصدرتُه». */
  mode: "all" | "mine";
  userId: string | null;
  templates?: TemplateListItem[];
}) {
  const { t, i18n } = useTranslation();
  const [params] = useSearchParams();
  const user = useAuthStore((s) => s.user);
  const canRelease = can(user, "certificates_release");
  const seesCourses = mode === "all" && can(user, "certificates_all") && can(user, "courses_manage");
  const [page, setPage] = useState(1);
  const [status, setStatus] = useState("");
  const [templateId, setTemplateId] = useState("");
  const [search, setSearch] = useState("");
  const q = useDebouncedValue(search, 300);
  // AF-047: «التسليم» (the issue page links here with `released=false`), series, مقرر.
  const [released, setReleased] = useState<"" | "true" | "false">(() => {
    const v = params.get("released");
    return v === "true" || v === "false" ? v : "";
  });
  const [roomId, setRoomId] = useState("");
  const [courseId, setCourseId] = useState("");
  const [selected, setSelected] = useState<string[]>([]);
  const [releasing, setReleasing] = useState<ReleaseRequest | null>(null);
  const [revoking, setRevoking] = useState<Certificate | null>(null);
  const [reissuing, setReissuing] = useState<Certificate | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  const [rowError, setRowError] = useState<string | null>(null);

  const list = useCertificatesList({
    page,
    released: released || undefined,
    roomId: roomId || undefined,
    courseId: courseId || undefined,
    ...(mode === "all" ? { status: status || undefined, templateId: templateId || undefined, q } : {}),
  });
  const items = list.data?.items ?? [];
  const total = list.data?.total ?? 0;
  const perPage = list.data?.per_page || 20;
  const pages = Math.max(1, Math.ceil(total / perPage));
  const emailsWaiting = list.data?.certificate_emails_waiting;
  const emailLimit = list.data?.certificate_email_limit;

  // The series of her scope (the server's `/rooms` list) and, for the platform team, the مقررات.
  // Its own cache key: the Rooms page keeps `{stats, rooms}` under the plain role key.
  const rooms = useRoomsList(`certificates-room-filter:${user?.role ?? ""}`, { limit: 200 });
  const courses = useAdminCourses(seesCourses);
  const room = (rooms.data ?? []).find((r) => r.id === roomId) ?? null;
  const course = (courses.data ?? []).find((c) => c.id === courseId) ?? null;
  const held = useHeldCertificates(
    { roomId: roomId || undefined, courseId: roomId ? undefined : courseId || undefined },
    canRelease && (!!roomId || !!courseId),
  );
  const heldCount = held.data?.total ?? 0;

  // A selection belongs to one page and one set of filters.
  useEffect(() => {
    setSelected([]);
  }, [page, released, roomId, courseId, status, templateId, q]);

  const mayAct = (c: Certificate) =>
    c.status === "issued" &&
    (mode === "all" || (!!userId && c.issued_by === userId) || (canRelease && isHeld(c)));
  const selectableIds = canRelease ? items.filter(isHeld).map((c) => c.id) : [];
  const allSelected = selectableIds.length > 0 && selectableIds.every((id) => selected.includes(id));
  const toggle = (id: string) =>
    setSelected((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]));

  function filterSelect(
    label: string,
    value: string,
    onChange: (v: string) => void,
    options: { value: string; label: string }[],
    testId: string,
  ) {
    return (
      <label className="flex flex-col gap-1 text-sm">
        <span className="font-medium text-[var(--color-text)]">{label}</span>
        <select
          className={SELECT_CLASS}
          value={value}
          data-testid={testId}
          onChange={(e) => {
            onChange(e.target.value);
            setPage(1);
          }}
        >
          <option value="">{t("certificates.issued.filterAll")}</option>
          {options.map((o) => (
            <option key={o.value} value={o.value}>
              {o.label}
            </option>
          ))}
        </select>
      </label>
    );
  }

  const releaseFilters = (
    <>
      {filterSelect(
        t("certificates.release.filter"),
        released,
        (v) => setReleased(v === "true" || v === "false" ? v : ""),
        [
          { value: "false", label: t("certificates.release.held") },
          { value: "true", label: t("certificates.release.handedOverShort") },
        ],
        "filter-released",
      )}
      {(rooms.data ?? []).length > 0
        ? filterSelect(
            t("certificates.issued.room"),
            roomId,
            setRoomId,
            (rooms.data ?? []).map((r) => ({ value: r.id, label: r.name })),
            "filter-room",
          )
        : null}
      {seesCourses && (courses.data ?? []).length > 0
        ? filterSelect(
            t("certificates.release.filterCourse"),
            courseId,
            setCourseId,
            (courses.data ?? []).map((c) => ({
              value: c.id,
              label: c.academic_year
                ? courseTitleWithYear(t, c, i18n.language || "ar")
                : courseTitle(t, c, i18n.language || "ar"),
            })),
            "filter-course",
          )
        : null}
    </>
  );

  return (
    <div className="@container space-y-4">
      {mode === "all" ? (
        <div className="flex flex-wrap items-end gap-3">
          <label className="flex min-w-[14rem] flex-1 flex-col gap-1 text-sm">
            <span className="font-medium text-[var(--color-text)]">{t("certificates.issued.searchLabel")}</span>
            <span className="relative">
              <Search className="pointer-events-none absolute start-3 top-1/2 size-4 -translate-y-1/2 text-[var(--color-text-muted)]" aria-hidden />
              <input
                type="search"
                value={search}
                onChange={(e) => {
                  setSearch(e.target.value);
                  setPage(1);
                }}
                placeholder={t("certificates.issued.search")}
                className={`${SELECT_CLASS} w-full ps-9`}
              />
            </span>
          </label>
          <label className="flex flex-col gap-1 text-sm">
            <span className="font-medium text-[var(--color-text)]">{t("certificates.issued.filterStatus")}</span>
            <select
              className={SELECT_CLASS}
              value={status}
              onChange={(e) => {
                setStatus(e.target.value);
                setPage(1);
              }}
            >
              <option value="">{t("certificates.issued.filterAll")}</option>
              {(["issued", "revoked", "replaced"] as const).map((s) => (
                <option key={s} value={s}>
                  {t(`certificates.status.${s}`)}
                </option>
              ))}
            </select>
          </label>
          {templates.length > 0 ? (
            <label className="flex flex-col gap-1 text-sm">
              <span className="font-medium text-[var(--color-text)]">{t("certificates.issued.filterTemplate")}</span>
              <select
                className={SELECT_CLASS}
                value={templateId}
                onChange={(e) => {
                  setTemplateId(e.target.value);
                  setPage(1);
                }}
              >
                <option value="">{t("certificates.issued.filterAll")}</option>
                {templates.map((tpl) => (
                  <option key={tpl.id} value={tpl.id}>
                    {tpl.name}
                  </option>
                ))}
              </select>
            </label>
          ) : null}
          {releaseFilters}
        </div>
      ) : (
        <div className="flex flex-wrap items-end gap-3">{releaseFilters}</div>
      )}

      {canRelease && (selected.length > 0 || (heldCount > 0 && (room || course))) ? (
        <div
          className="flex flex-wrap items-center gap-2 rounded-xl border border-amber-200 bg-amber-50/60 px-3 py-2"
          data-testid="release-bar"
        >
          {selected.length > 0 ? (
            <>
              <Button
                type="button"
                size="sm"
                onClick={() => setReleasing({ kind: "ids", ids: selected.slice(0, RELEASE_MAX_IDS) })}
                data-testid="release-selected"
              >
                <Send aria-hidden />
                {t("certificates.release.selected", { count: selected.length })}
              </Button>
              <Button type="button" size="sm" variant="outline" onClick={() => setSelected([])}>
                {t("certificates.release.clearSelection")}
              </Button>
            </>
          ) : null}
          {heldCount > 0 && room ? (
            <Button
              type="button"
              size="sm"
              variant={selected.length > 0 ? "outline" : "primary"}
              onClick={() => setReleasing({ kind: "room", roomId: room.id, name: room.name, count: heldCount })}
              data-testid="release-room"
            >
              <Send aria-hidden />
              {t("certificates.release.wholeRoom", { count: heldCount })}
            </Button>
          ) : heldCount > 0 && course ? (
            <Button
              type="button"
              size="sm"
              variant={selected.length > 0 ? "outline" : "primary"}
              onClick={() =>
                setReleasing({
                  kind: "course",
                  courseId: course.id,
                  name: i18n.language.startsWith("ar") ? course.name_ar : course.name_en || course.name_ar,
                  count: heldCount,
                })
              }
              data-testid="release-course"
            >
              <Send aria-hidden />
              {t("certificates.release.wholeCourse", { count: heldCount })}
            </Button>
          ) : null}
        </div>
      ) : null}

      {message ? (
        <p className="rounded-xl border border-[#1B5E20]/20 bg-[#E8F5E9] px-4 py-2 text-sm text-[#1B5E20]" role="status">
          {message}
        </p>
      ) : null}
      {rowError ? (
        <p className="rounded-xl border border-red-200 bg-red-50 px-4 py-2 text-sm text-red-700" role="alert">
          {rowError}
        </p>
      ) : null}

      {list.isError ? (
        <p className="text-sm text-red-600" role="alert">
          {certificateErrorMessage(t, list.error)}
        </p>
      ) : list.isLoading ? (
        <div className="h-32 animate-pulse rounded-2xl bg-gray-100" aria-busy />
      ) : items.length === 0 ? (
        <EmptyState
          title={mode === "all" ? t("certificates.issued.empty") : t("certificates.mine.issuedEmpty")}
          description={mode === "all" ? t("certificates.issued.emptyHint") : t("certificates.mine.issuedEmptyHint")}
        />
      ) : (
        <div className="overflow-x-auto rounded-2xl border border-gray-100 bg-[var(--color-surface)] shadow-sm">
          <table className="w-full min-w-[56rem] text-sm @max-4xl:block @max-4xl:min-w-0">
            <thead className="bg-[var(--color-bg)] text-start text-xs text-[var(--color-text-muted)] @max-4xl:block">
              <tr className="@max-4xl:block">
                {canRelease ? (
                  <th className="w-10 px-3 py-2 text-start font-medium @max-4xl:block @max-4xl:w-auto">
                    <label className="flex items-center gap-2">
                      <input
                        type="checkbox"
                        className="size-4 accent-[var(--color-primary)]"
                        aria-label={t("certificates.release.selectPage")}
                        checked={allSelected}
                        disabled={selectableIds.length === 0}
                        onChange={() =>
                          setSelected(allSelected ? [] : selectableIds)
                        }
                        data-testid="release-select-page"
                      />
                      <span className="@4xl:hidden" aria-hidden>{t("certificates.release.selectPage")}</span>
                    </label>
                  </th>
                ) : null}
                <th className={HEAD}>{t("certificates.issued.student")}</th>
                <th className={HEAD}>{t("certificates.issued.kind")}</th>
                <th className={HEAD}>{t("certificates.issued.room")}</th>
                <th className={HEAD}>{t("certificates.issued.date")}</th>
                <th className={HEAD}>{t("certificates.issued.serial")}</th>
                <th className={HEAD}>{t("certificates.issued.status")}</th>
                <th className={HEAD}>{t("certificates.issued.issuer")}</th>
                <th className={HEAD}>{t("certificates.issued.actions")}</th>
              </tr>
            </thead>
            <tbody className="@max-4xl:block">
              {items.map((c) => (
                <tr key={c.id} className="border-t border-gray-100 align-top @max-4xl:flex @max-4xl:flex-wrap @max-4xl:gap-x-2 @max-4xl:p-3" data-testid={`issued-row-${c.id}`}>
                  {canRelease ? (
                    <td className="px-3 py-2 @max-4xl:p-0 @max-4xl:pt-0.5 @max-4xl:empty:hidden">
                      {isHeld(c) ? (
                        <input
                          type="checkbox"
                          className="size-4 accent-[var(--color-primary)]"
                          aria-label={t("certificates.release.selectOne", { name: c.printed_name })}
                          checked={selected.includes(c.id)}
                          onChange={() => toggle(c.id)}
                          data-testid={`release-select-${c.id}`}
                        />
                      ) : null}
                    </td>
                  ) : null}
                  <td className="px-3 py-2 @max-4xl:min-w-0 @max-4xl:flex-1 @max-4xl:p-0">
                    <div className="font-medium text-[var(--color-text)]">{c.printed_name}</div>
                    {c.name_changed ? (
                      <span
                        className="mt-1 inline-flex rounded-full border border-amber-200 bg-amber-50 px-2 py-0.5 text-xs font-semibold text-amber-900"
                        title={t("certificates.issued.nameChangedHint", { name: c.current_full_name ?? "" })}
                      >
                        {t("certificates.issued.nameChanged")}
                      </span>
                    ) : null}
                  </td>
                  <td className={CELL} data-label={t("certificates.issued.kind")}>
                    <div>
                      <div>{kindLabel(t, c.kind)}</div>
                      {c.template_name ? (
                        <div className="text-xs text-[var(--color-text-muted)]">{c.template_name}</div>
                      ) : null}
                    </div>
                  </td>
                  <td className={CELL} data-label={t("certificates.issued.room")}>{c.room_name ?? t("certificates.issued.noRoom")}</td>
                  <td className={`${CELL} whitespace-nowrap`} data-label={t("certificates.issued.date")}>{formatIssuedOn(c.issued_on, i18n.language)}</td>
                  <td className={`${CELL} whitespace-nowrap`} data-label={t("certificates.issued.serial")}>
                    <span className="font-mono text-xs" dir="ltr">
                      {c.serial}
                    </span>
                  </td>
                  <td className={CELL} data-label={t("certificates.issued.status")}>
                    <div>
                      <div className="flex flex-wrap gap-1">
                        <CertificateStatusBadge status={c.status} />
                        <CertificateReleaseBadge status={c.status} released={isHandedOver(c)} />
                      </div>
                      {c.status === "replaced" && c.replaced_by_serial ? (
                        <div className="mt-1 text-xs text-[var(--color-text-muted)]">
                          {t("certificates.issued.replacedBy", { serial: ltr(c.replaced_by_serial) })}
                        </div>
                      ) : null}
                    </div>
                  </td>
                  <td className={CELL} data-label={t("certificates.issued.issuer")}>{c.issued_by_name ?? ""}</td>
                  <td className="px-3 py-2 @max-4xl:basis-full @max-4xl:px-0 @max-4xl:pb-0">
                    <div className="flex flex-wrap items-center gap-1.5">
                      <CertificateFileButtons cert={c} size="xs" showCopy={false} onError={setRowError} />
                      {canRelease && isHeld(c) ? (
                        <Button
                          type="button"
                          size="xs"
                          onClick={() => setReleasing({ kind: "ids", ids: [c.id] })}
                          data-testid={`release-one-${c.id}`}
                        >
                          <Send aria-hidden />
                          {t("certificates.release.one")}
                        </Button>
                      ) : null}
                      {mayAct(c) ? (
                        <>
                          <Button type="button" variant="outline" size="xs" onClick={() => setReissuing(c)}>
                            <RotateCcw aria-hidden />
                            {t("certificates.actions.reissue")}
                          </Button>
                          <Button
                            type="button"
                            variant="destructive"
                            size="xs"
                            onClick={() => setRevoking(c)}
                          >
                            <XCircle aria-hidden />
                            {t("certificates.actions.revoke")}
                          </Button>
                        </>
                      ) : null}
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      )}

      {pages > 1 ? (
        <div className="flex items-center justify-between gap-3">
          <p className="text-sm text-[var(--color-text-muted)]">
            {t("certificates.issued.pageInfo", { page, pages })}
          </p>
          <div className="flex gap-2">
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={page <= 1 || list.isFetching}
              onClick={() => setPage((p) => Math.max(1, p - 1))}
            >
              <ChevronRight className="rtl:rotate-0 ltr:rotate-180" aria-hidden />
              {t("certificates.issued.previous")}
            </Button>
            <Button
              type="button"
              variant="outline"
              size="sm"
              disabled={page >= pages || list.isFetching}
              onClick={() => setPage((p) => Math.min(pages, p + 1))}
            >
              {t("certificates.issued.next")}
              <ChevronLeft className="rtl:rotate-0 ltr:rotate-180" aria-hidden />
            </Button>
          </div>
        </div>
      ) : null}

      <ReleaseCertificatesDialog
        request={releasing}
        emailsWaiting={emailsWaiting}
        emailLimit={emailLimit}
        onClose={() => setReleasing(null)}
        onDone={(m) => {
          setSelected([]);
          setMessage(m);
        }}
      />
      <RevokeCertificateDialog cert={revoking} onClose={() => setRevoking(null)} onDone={setMessage} />
      <ReissueCertificateDialog cert={reissuing} onClose={() => setReissuing(null)} onDone={setMessage} />
    </div>
  );
}
