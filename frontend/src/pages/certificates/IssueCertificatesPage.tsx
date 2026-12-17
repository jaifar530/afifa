// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-018: «إصدار شهادات» (`/certificates/issue`, `certificates_issue`). Four
// steps (plan section 6): template → halaqah and students → text and dates →
// preview and confirm. A student whose four-part name is incomplete cannot
// be ticked. The Hijri date is computed in the browser and editable. A
// `409 certificate_duplicate` asks «صدرت شهادة مماثلة اليوم، إصدار أخرى؟» and
// sends again with `force`. Admins may also pick one student without a room.
// AF-047: the confirm step asks whoever may hand over (`certificates_release`)
// when the student sees it: «لاحقًا، عندما أسلّمها بنفسي» (the default: held)
// or «الآن» (handed over at once; only then the e-mail box applies, within
// the 40-mail rule). An أميرة has no choice: her مشرفة or the platform team
// hands over.
// AF-049 A5: in a course series the الإنجاز box starts on the server's
// `achievement_default` («حفظ سورة الملك», «مقرر سورة الملك»), editable; a
// typed text wins. A template printing the مقرر's fields says when they stay
// empty (a free halaqah, or a مقرر with no سورة for «سورة المقرر»).

import { useEffect, useMemo, useRef, useState } from "react";
import { Link, useSearchParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { Check, CheckCircle2 } from "lucide-react";
import { cn } from "@/lib/utils";
import { PageShell } from "../../components/layout/PageShell";
import { Button } from "../../components/ui/Button";
import { Modal } from "../../components/ui/Modal";
import { AuthedImage } from "../../components/certificates/AuthedImage";
import {
  fetchIssuePreview,
  fetchTemplatePreview,
  issueCertificates,
  useCertificateTemplate,
  useCertificateTemplates,
  useHeldCertificates,
  useIssueCandidates,
} from "../../data/certificates";
import { overEmailLimit } from "../../components/certificates/ReleaseCertificatesDialog";
import { useRoomsList } from "../../data/rooms";
import { formatDayTime } from "../../components/attendance/format";
import { DEFAULT_TIMEZONE } from "../../lib/sessionTime";
import { useUsersList } from "../../data/users";
import { useDebouncedValue } from "../../hooks/useDebouncedValue";
import { useAuthStore } from "../../stores/authStore";
import { can } from "../../lib/permissions";
import { certificateKeys } from "../../lib/queryKeys";
import { apiErrorCode, apiErrorStatus, certificateErrorMessage, isCancelled } from "../../lib/certificateErrors";
import { formatHijriFor, formatIssuedOn, kindLabel, ltr } from "../../lib/certificateFormat";
import {
  ACHIEVEMENT_MAX,
  courseFieldsIn,
  courseFieldsNote,
  docNeeds,
  docPlaceholders,
  GRADE_MAX,
  ISSUE_MAX_STUDENTS,
  needsFromPlaceholders,
  type Certificate,
  type HijriParts,
  type IssueBody,
  type IssueNeeds,
  type CandidateAttendance,
} from "../../lib/certificates";
import { isHijriInRange, isIssueDateAllowed, issueDateRange, todayIn, toHijri } from "../../lib/hijri";

const STEPS = ["template", "students", "details", "confirm"] as const;
type Step = (typeof STEPS)[number];

const FIELD =
  "h-11 w-full rounded-xl border border-input bg-[var(--color-surface)] px-3.5 text-base outline-none focus-visible:border-ring focus-visible:ring-2 focus-visible:ring-ring/50 md:text-sm";

/** A student the form can tick: from the room's candidates or the admin's search. */
interface Pickable {
  id: string;
  full_name: string;
  email?: string | null;
  name_parts_pending: boolean;
  existingSerial?: string | null;
  /** AF-024 phase D: her share of the series' confirmed حلقات (attendance templates). */
  attendance?: CandidateAttendance;
}

type HijriInput = { y: string; m: string; d: string };

function hijriInput(h: HijriParts | null): HijriInput {
  return h ? { y: String(h.y), m: String(h.m), d: String(h.d) } : { y: "", m: "1", d: "" };
}

function parseHijri(h: HijriInput): HijriParts | null {
  const out = { y: Number(h.y), m: Number(h.m), d: Number(h.d) };
  return isHijriInRange(out) ? out : null;
}

function Stepper({ step }: { step: Step }) {
  const { t } = useTranslation();
  const index = STEPS.indexOf(step);
  return (
    <nav aria-label={t("certificates.issue.stepOf", { n: index + 1, total: STEPS.length })}>
      <p className="mb-2 text-sm text-[var(--color-text-muted)] sm:hidden">
        {t("certificates.issue.stepOf", { n: index + 1, total: STEPS.length })}
      </p>
      <ol className="flex flex-wrap gap-2">
        {STEPS.map((s, i) => (
          <li
            key={s}
            aria-current={i === index ? "step" : undefined}
            className={cn(
              "flex items-center gap-2 rounded-full border px-3 py-1 text-sm",
              i === index && "border-[var(--color-primary)] bg-[var(--color-primary-tint)] font-semibold text-[var(--color-primary)]",
              i < index && "border-[#1B5E20]/30 bg-[#E8F5E9] text-[#1B5E20]",
              i > index && "border-gray-200 text-[var(--color-text-muted)]",
            )}
          >
            <span className="inline-flex size-5 items-center justify-center rounded-full bg-white/70 text-xs">
              {i < index ? <Check className="size-3.5" aria-hidden /> : i + 1}
            </span>
            {t(`certificates.issue.steps.${s}`)}
          </li>
        ))}
      </ol>
    </nav>
  );
}

function StudentRow({
  student,
  checked,
  onToggle,
  showEmail,
}: {
  student: Pickable;
  checked: boolean;
  onToggle: (id: string) => void;
  showEmail: boolean;
}) {
  const { t } = useTranslation();
  const id = `issue-student-${student.id}`;
  return (
    <li
      className={cn(
        "flex items-start gap-3 border-t border-gray-100 px-3 py-2.5 first:border-t-0",
        student.name_parts_pending && "bg-gray-50",
      )}
      data-testid={`issue-row-${student.id}`}
    >
      <input
        id={id}
        type="checkbox"
        className="mt-1 size-4 accent-[var(--color-primary)]"
        checked={checked}
        disabled={student.name_parts_pending}
        onChange={() => onToggle(student.id)}
      />
      <label htmlFor={id} className="min-w-0 flex-1">
        <span className={cn("block font-medium", student.name_parts_pending && "text-[var(--color-text-muted)]")}>
          {student.full_name}
        </span>
        {showEmail && student.email ? (
          <span className="block truncate text-xs text-[var(--color-text-muted)]" dir="ltr">
            {student.email}
          </span>
        ) : null}
        {student.name_parts_pending ? (
          <span className="block text-xs font-medium text-amber-800">{t("certificates.issue.namePending")}</span>
        ) : null}
        {student.attendance ? (
          <span className="block text-xs text-[var(--color-text-muted)]" data-testid={`issue-attendance-${student.id}`}>
            {t("certificates.issue.attendanceShare", {
              attended: student.attendance.attended,
              counted: student.attendance.counted,
              percent: student.attendance.percent ?? 0,
            })}
            {!student.attendance.eligible ? (
              <span className="ms-1 font-medium text-amber-800">
                · {t("certificates.issue.attendanceBelow", { required: student.attendance.required })}
              </span>
            ) : null}
          </span>
        ) : null}
        {student.existingSerial ? (
          <span className="block text-xs text-[var(--color-text-muted)]">
            {t("certificates.issue.alreadyHas", { serial: ltr(student.existingSerial) })}
          </span>
        ) : null}
      </label>
    </li>
  );
}

export function IssueCertificatesPage() {
  const { t, i18n } = useTranslation();
  const qc = useQueryClient();
  const [params] = useSearchParams();
  const user = useAuthStore((s) => s.user);
  const isAdmin = can(user, "certificates_all");
  const readsTemplates = can(user, "certificate_templates");
  // AF-047: she may hand over at issue; otherwise the certificates are always held.
  const mayRelease = can(user, "certificates_release");

  const [step, setStep] = useState<Step>("template");
  const [templateId, setTemplateId] = useState<string | null>(params.get("template_id"));
  const [mode, setMode] = useState<"room" | "single">("room");
  const [roomId, setRoomId] = useState<string | null>(params.get("room_id"));
  const [selected, setSelected] = useState<string[]>([]);
  const [single, setSingle] = useState<Pickable | null>(null);
  const [search, setSearch] = useState("");
  const debouncedSearch = useDebouncedValue(search, 300);
  const [achievement, setAchievement] = useState("");
  /** AF-049 A5: the text last put in the box from `achievement_default` ("" for none). */
  const prefilledRef = useRef("");
  const [grade, setGrade] = useState("");
  const today = useMemo(() => todayIn(), []);
  const range = issueDateRange(today);
  const [issuedOn, setIssuedOn] = useState(today);
  const [hijri, setHijri] = useState<HijriInput>(() => hijriInput(toHijri(today)));
  const [overrides, setOverrides] = useState<Record<string, { achievement: string; grade: string }>>({});
  const [showOverrides, setShowOverrides] = useState(false);
  const [noEmail, setNoEmail] = useState(false);
  const [releaseNow, setReleaseNow] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [askDuplicate, setAskDuplicate] = useState(false);
  const [issued, setIssued] = useState<Certificate[] | null>(null);
  const [preview, setPreview] = useState<{ src: string | null; sample: boolean; loading: boolean }>({
    src: null,
    sample: false,
    loading: false,
  });

  const templatesQuery = useCertificateTemplates();
  const templates = useMemo(
    () => (templatesQuery.data ?? []).filter((tpl) => tpl.status === "published"),
    [templatesQuery.data],
  );
  const template = templates.find((tpl) => tpl.id === templateId) ?? null;
  const templateDetail = useCertificateTemplate(templateId ?? undefined, readsTemplates && !!templateId);
  const needs: IssueNeeds | null = templateDetail.data
    ? docNeeds(templateDetail.data.doc)
    : template?.placeholders
      ? needsFromPlaceholders(template.placeholders)
      : null;
  // AF-049 A5: the مقرر's fields the template prints (from its doc, else the list's keys).
  const courseFields = courseFieldsIn(
    templateDetail.data ? docPlaceholders(templateDetail.data.doc) : (template?.placeholders ?? []),
  );

  // Its own cache key: the Rooms page keeps `{stats, rooms}` under the plain role key.
  const rooms = useRoomsList(`certificates-issue-rooms:${user?.role ?? ""}`, { active: true, limit: 200 });
  const room = (rooms.data ?? []).find((r) => r.id === roomId) ?? null;
  const candidatesQuery = useIssueCandidates(templateId, roomId, mode === "room" && step !== "template");
  const candidates: Pickable[] = useMemo(
    () =>
      (candidatesQuery.data ?? []).map((c) => ({
        id: c.id,
        full_name: c.full_name || c.short_name,
        email: c.email,
        name_parts_pending: c.name_parts_pending,
        existingSerial: c.existing.find((e) => e.status === "issued")?.serial ?? null,
        attendance: c.attendance,
      })),
    [candidatesQuery.data],
  );
  // AF-049 A5: the الإنجاز the server proposes for this template and series
  // («حفظ سورة الملك», «مقرر سورة الملك»; the same for every candidate).
  const achievementDefault =
    mode === "room"
      ? ((candidatesQuery.data ?? []).map((c) => c.achievement_default?.trim() ?? "").find((s) => s.length > 0) ?? null)
      : null;
  const courseNote = mode === "room" ? courseFieldsNote(courseFields, room) : null;
  const achievementSuggested = !!achievementDefault && achievement === achievementDefault;
  // AF-047: certificate e-mails already waiting (the 40-mail rule), read on the confirm step.
  const waiting = useHeldCertificates({}, mayRelease && step === "confirm");
  const searchEnabled = isAdmin && mode === "single" && debouncedSearch.trim().length >= 2;
  const searchQuery = useUsersList({ search: debouncedSearch, role: "student", limit: 10, enabled: searchEnabled });

  // All ticked when a room's list arrives, except those whose name is incomplete.
  useEffect(() => {
    if (mode !== "room") return;
    // AF-024 phase D: a student below the مقرر's attendance share starts unticked.
    setSelected(candidates.filter((c) => !c.name_parts_pending && c.attendance?.eligible !== false).map((c) => c.id));
  }, [candidates, mode]);

  // A template that prints the room or teacher name cannot be issued without a room.
  useEffect(() => {
    if (needs?.room && mode === "single") setMode("room");
  }, [needs?.room, mode]);

  // AF-049 A5: the box starts on the server's proposal (editable). It follows
  // the series and template she picks while she has not typed her own; a text
  // she typed always stays (and wins on the server too).
  useEffect(() => {
    setAchievement((current) => {
      const untouched = current === "" || current === prefilledRef.current;
      if (!untouched) return current;
      prefilledRef.current = achievementDefault ?? "";
      return achievementDefault ?? "";
    });
  }, [achievementDefault]);

  const students: Pickable[] =
    mode === "single" ? (single && !single.name_parts_pending ? [single] : []) : candidates.filter((c) => selected.includes(c.id));
  const count = students.length;
  const release = mayRelease && releaseNow;
  const emailLimited =
    release && overEmailLimit(count, waiting.data?.certificate_emails_waiting, waiting.data?.certificate_email_limit);
  const sendEmail = release && !noEmail && !emailLimited;
  const hijriParts = parseHijri(hijri);
  const dateOk = isIssueDateAllowed(issuedOn, today);
  const achievementMissing = !!needs?.achievement && !achievement.trim() && students.some((s) => !overrides[s.id]?.achievement.trim());
  const gradeMissing = !!needs?.grade && !grade.trim() && students.some((s) => !overrides[s.id]?.grade.trim());

  const canNext: Record<Step, boolean> = {
    template: !!template,
    students:
      count > 0 && count <= ISSUE_MAX_STUDENTS && (mode === "single" ? !needs?.room : !!roomId),
    details: dateOk && !!hijriParts && !achievementMissing && !gradeMissing,
    confirm: true,
  };

  function buildBody(force = false, only?: Pickable[]): IssueBody {
    const list = only ?? students;
    return {
      template_id: templateId!,
      ...(mode === "room" && roomId ? { room_id: roomId } : {}),
      issued_on: issuedOn,
      hijri: hijriParts!,
      ...(achievement.trim() ? { achievement: achievement.trim() } : {}),
      ...(grade.trim() ? { grade: grade.trim() } : {}),
      students: list.map((s) => {
        const o = overrides[s.id];
        return {
          id: s.id,
          ...(o?.achievement.trim() ? { achievement: o.achievement.trim() } : {}),
          ...(o?.grade.trim() ? { grade: o.grade.trim() } : {}),
        };
      }),
      send_email: sendEmail,
      release,
      ...(force ? { force: true } : {}),
    };
  }

  // The confirm step's render for the first student (contract deviation 1c), with fallbacks.
  useEffect(() => {
    if (step !== "confirm" || students.length === 0 || !hijriParts || !templateId) return;
    const controller = new AbortController();
    setPreview({ src: null, sample: false, loading: true });
    const body = buildBody(false, [students[0]!]);
    fetchIssuePreview(body, controller.signal)
      .then((r) => setPreview({ src: `data:image/png;base64,${r.png_base64}`, sample: false, loading: false }))
      .catch(async (err: unknown) => {
        if (controller.signal.aborted || isCancelled(err)) return;
        const status = apiErrorStatus(err);
        const doc = templateDetail.data?.doc;
        if (readsTemplates && doc && (status === 404 || status === 405)) {
          try {
            const r = await fetchTemplatePreview(
              { doc, width_px: 1400, sample: { student_id: students[0]!.id } },
              controller.signal,
            );
            if (!controller.signal.aborted) {
              setPreview({ src: `data:image/png;base64,${r.png_base64}`, sample: true, loading: false });
            }
            return;
          } catch {
            /* fall through */
          }
        }
        if (!controller.signal.aborted) setPreview({ src: null, sample: false, loading: false });
      });
    return () => controller.abort();
  }, [step]);

  async function submit(force = false) {
    setBusy(true);
    setError(null);
    try {
      const created = await issueCertificates(buildBody(force));
      setIssued(created);
      setAskDuplicate(false);
      await qc.invalidateQueries({ queryKey: certificateKeys.all });
    } catch (err) {
      if (apiErrorCode(err) === "certificate_duplicate" && !force) {
        setAskDuplicate(true);
      } else {
        setAskDuplicate(false);
        setError(certificateErrorMessage(t, err));
      }
    } finally {
      setBusy(false);
    }
  }

  function reset() {
    setIssued(null);
    setStep("template");
    setSelected([]);
    setSingle(null);
    // AF-049 A5: the same template and series propose the same الإنجاز again.
    prefilledRef.current = achievementDefault ?? "";
    setAchievement(achievementDefault ?? "");
    setGrade("");
    setOverrides({});
    setReleaseNow(false);
    setError(null);
  }

  function changeDate(value: string) {
    setIssuedOn(value);
    const h = toHijri(value);
    if (h) setHijri(hijriInput(h));
  }

  const toggle = (id: string) =>
    setSelected((prev) => (prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]));
  const selectable = candidates.filter((c) => !c.name_parts_pending);

  if (issued) {
    const heldCount = issued.filter((c) => !c.released_at).length;
    const issuedList = isAdmin ? "/admin/certificates?tab=issued" : "/certificates?tab=issued";
    return (
      <PageShell
      helpScreen="certificates-issue" title={t("certificates.issue.title")}>
        <section
          className="space-y-4 rounded-2xl border border-[#1B5E20]/25 bg-[#E8F5E9] p-5 text-[#1B5E20]"
          role="status"
          data-testid="issue-done"
        >
          <div className="flex items-center gap-3">
            <CheckCircle2 className="size-7" aria-hidden />
            <div>
              <h2 className="text-lg font-bold">{t("certificates.issue.doneTitle")}</h2>
              <p className="text-sm" data-testid="issue-done-body">
                {heldCount > 0
                  ? t("certificates.issue.doneHeld", { count: issued.length })
                  : t("certificates.issue.doneBody", { count: issued.length })}
              </p>
            </div>
          </div>
          <ul className="space-y-1 text-sm text-[var(--color-text)]">
            {issued.map((c) => (
              <li key={c.id} className="flex flex-wrap items-center gap-2">
                <span>{c.printed_name}</span>
                <Link to={`/c/${encodeURIComponent(c.serial)}`} className="font-mono text-[var(--color-primary)] underline" dir="ltr">
                  {c.serial}
                </Link>
              </li>
            ))}
          </ul>
          <div className="flex flex-wrap gap-2">
            <Button type="button" onClick={reset}>
              {t("certificates.issue.issueMore")}
            </Button>
            {heldCount > 0 && mayRelease ? (
              <Button asChild variant="outline">
                <Link to={`${issuedList}&released=false`} data-testid="issue-view-held">
                  {t("certificates.issue.viewHeld")}
                </Link>
              </Button>
            ) : (
              <Button asChild variant="outline">
                <Link to={issuedList}>{t("certificates.issue.viewIssued")}</Link>
              </Button>
            )}
          </div>
        </section>
      </PageShell>
    );
  }

  return (
    <PageShell
      helpScreen="certificates-issue" title={t("certificates.issue.title")} description={t("certificates.issue.description")}>
      <Stepper step={step} />

      <section className="space-y-4 rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-4 shadow-sm sm:p-6">
        {step === "template" ? (
          <fieldset className="space-y-3">
            <legend className="mb-2 text-base font-semibold">{t("certificates.issue.chooseTemplate")}</legend>
            {templatesQuery.isLoading ? (
              <div className="h-24 animate-pulse rounded-xl bg-gray-100" aria-busy />
            ) : templates.length === 0 ? (
              <p className="text-sm text-[var(--color-text-muted)]" data-testid="issue-no-templates">
                {t("certificates.issue.noTemplates")} {readsTemplates ? t("certificates.issue.noTemplatesAdmin") : null}
              </p>
            ) : (
              <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
                {templates.map((tpl) => {
                  const checked = tpl.id === templateId;
                  return (
                    <li key={tpl.id}>
                      <label
                        className={cn(
                          "flex h-full cursor-pointer flex-col overflow-hidden rounded-xl border bg-white",
                          checked ? "border-[var(--color-primary)] ring-2 ring-[var(--color-primary)]/30" : "border-gray-200",
                        )}
                      >
                        {readsTemplates ? (
                          <AuthedImage
                            path={`certificate-templates/${tpl.id}/thumb.png`}
                            alt={t("certificates.templates.thumbAlt", { name: tpl.name })}
                            className="aspect-[297/210] w-full border-b border-gray-100"
                          />
                        ) : null}
                        <span className="flex items-start gap-2 p-3">
                          <input
                            type="radio"
                            name="issue-template"
                            className="mt-1 accent-[var(--color-primary)]"
                            checked={checked}
                            onChange={() => {
                              setTemplateId(tpl.id);
                              setSelected([]);
                            }}
                          />
                          <span className="min-w-0">
                            <span className="block font-medium">{tpl.name}</span>
                            <span className="block text-xs text-[var(--color-text-muted)]">{kindLabel(t, tpl.kind)}</span>
                          </span>
                        </span>
                      </label>
                    </li>
                  );
                })}
              </ul>
            )}
          </fieldset>
        ) : null}

        {step === "students" ? (
          <div className="space-y-4">
            {isAdmin ? (
              <div className="flex flex-wrap gap-4 text-sm" role="radiogroup">
                <label className="flex items-center gap-2">
                  <input
                    type="radio"
                    name="issue-mode"
                    className="accent-[var(--color-primary)]"
                    checked={mode === "room"}
                    onChange={() => setMode("room")}
                  />
                  {t("certificates.issue.modeRoom")}
                </label>
                <label className={cn("flex items-center gap-2", needs?.room && "opacity-50")}>
                  <input
                    type="radio"
                    name="issue-mode"
                    className="accent-[var(--color-primary)]"
                    checked={mode === "single"}
                    disabled={!!needs?.room}
                    onChange={() => setMode("single")}
                  />
                  {t("certificates.issue.modeSingle")}
                </label>
              </div>
            ) : null}
            {needs?.room && isAdmin ? (
              <p className="text-sm text-[var(--color-text-muted)]">
                {t(courseFields.only ? "certificates.issue.roomRequiredCourse" : "certificates.issue.roomRequired")}
              </p>
            ) : null}

            {mode === "room" ? (
              <>
                <label className="block text-sm">
                  <span className="mb-1.5 block font-medium">{t("certificates.issue.room")}</span>
                  <select
                    className={FIELD}
                    value={roomId ?? ""}
                    onChange={(e) => {
                      setRoomId(e.target.value || null);
                      setSelected([]);
                    }}
                  >
                    <option value="">{t("certificates.issue.chooseRoom")}</option>
                    {(rooms.data ?? []).map((r) => (
                      <option key={r.id} value={r.id}>
                        {r.name}
                      </option>
                    ))}
                    {roomId && !room && !rooms.isLoading ? <option value={roomId}>{roomId}</option> : null}
                  </select>
                </label>
                {courseNote ? (
                  <p className="rounded-lg bg-amber-50 p-2 text-sm text-amber-900" role="note" data-testid="issue-course-note">
                    {t(`certificates.issue.${courseNote}`)}
                  </p>
                ) : null}
                {!roomId ? null : candidatesQuery.isLoading ? (
                  <div className="h-24 animate-pulse rounded-xl bg-gray-100" aria-busy />
                ) : candidatesQuery.isError ? (
                  <p className="text-sm text-red-600" role="alert">
                    {certificateErrorMessage(t, candidatesQuery.error)}
                  </p>
                ) : candidates.length === 0 ? (
                  <p className="text-sm text-[var(--color-text-muted)]">{t("certificates.issue.noStudents")}</p>
                ) : (
                  <div className="space-y-2">
                    {(candidates[0]?.attendance?.open_sessions ?? 0) > 0 ? (
                      <div className="rounded-lg bg-amber-50 p-2 text-sm text-amber-900" data-testid="issue-attendance-open">
                        <p>{t("certificates.issue.attendanceOpen", { count: candidates[0]?.attendance?.open_sessions ?? 0 })}</p>
                        {(candidates[0]?.attendance?.open_list ?? []).length > 0 ? (
                          <ul className="mt-1 space-y-0.5" data-testid="issue-open-list">
                            {(candidates[0]?.attendance?.open_list ?? []).map((s) => (
                              <li key={s.id}>
                                <Link
                                  className="font-medium underline underline-offset-2"
                                  to={`/sessions/${s.id}/attendance`}
                                >
                                  <bdi>
                                    {s.title?.trim() ||
                                      (s.sequence_no
                                        ? t("courses.sessionN", { n: s.sequence_no })
                                        : t("sessions.untitledTitle"))}
                                  </bdi>
                                </Link>{" "}
                                · {formatDayTime(s.scheduled_at, room?.timezone ?? DEFAULT_TIMEZONE, i18n.language || "ar")}
                              </li>
                            ))}
                          </ul>
                        ) : null}
                      </div>
                    ) : null}
                    <div className="flex flex-wrap items-center justify-between gap-2 text-sm">
                      <span className="text-[var(--color-text-muted)]" aria-live="polite">
                        {t("certificates.issue.selectedCount", { count: selected.length })}
                      </span>
                      <Button
                        type="button"
                        variant="ghost"
                        size="xs"
                        onClick={() =>
                          setSelected(selected.length === selectable.length ? [] : selectable.map((c) => c.id))
                        }
                      >
                        {selected.length === selectable.length
                          ? t("certificates.issue.selectNone")
                          : t("certificates.issue.selectAll")}
                      </Button>
                    </div>
                    <ul className="max-h-[28rem] overflow-y-auto rounded-xl border border-gray-100">
                      {candidates.map((c) => (
                        <StudentRow
                          key={c.id}
                          student={c}
                          checked={selected.includes(c.id)}
                          onToggle={toggle}
                          showEmail={isAdmin}
                        />
                      ))}
                    </ul>
                    {selected.length > ISSUE_MAX_STUDENTS ? (
                      <p className="text-sm text-red-600" role="alert">
                        {t("certificates.issue.tooMany", { max: ISSUE_MAX_STUDENTS })}
                      </p>
                    ) : null}
                  </div>
                )}
              </>
            ) : (
              <div className="space-y-3">
                {single ? (
                  <div className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-gray-200 px-3 py-2">
                    <div>
                      <p className="font-medium">{t("certificates.issue.picked", { name: single.full_name })}</p>
                      {single.name_parts_pending ? (
                        <p className="text-xs font-medium text-amber-800">{t("certificates.issue.namePending")}</p>
                      ) : null}
                    </div>
                    <Button type="button" variant="outline" size="xs" onClick={() => setSingle(null)}>
                      {t("certificates.issue.change")}
                    </Button>
                  </div>
                ) : (
                  <>
                    <label className="block text-sm">
                      <span className="mb-1.5 block font-medium">{t("certificates.issue.searchStudent")}</span>
                      <input
                        type="search"
                        className={FIELD}
                        value={search}
                        onChange={(e) => setSearch(e.target.value)}
                      />
                    </label>
                    {!searchEnabled ? (
                      <p className="text-xs text-[var(--color-text-muted)]">{t("certificates.issue.searchHint")}</p>
                    ) : (searchQuery.data?.items ?? []).length === 0 && !searchQuery.isFetching ? (
                      <p className="text-sm text-[var(--color-text-muted)]">{t("certificates.issue.searchEmpty")}</p>
                    ) : (
                      <ul className="rounded-xl border border-gray-100">
                        {(searchQuery.data?.items ?? []).map((u) => (
                          <li
                            key={u.id}
                            className="flex items-center justify-between gap-2 border-t border-gray-100 px-3 py-2 first:border-t-0"
                          >
                            <div className="min-w-0">
                              <p className="truncate font-medium">{u.full_name || u.name}</p>
                              <p className="truncate text-xs text-[var(--color-text-muted)]" dir="ltr">
                                {u.email}
                              </p>
                              {u.name_parts_pending ? (
                                <p className="text-xs font-medium text-amber-800">{t("certificates.issue.namePending")}</p>
                              ) : null}
                            </div>
                            <Button
                              type="button"
                              size="xs"
                              variant="outline"
                              disabled={u.name_parts_pending}
                              onClick={() =>
                                setSingle({
                                  id: u.id,
                                  full_name: u.full_name || u.name,
                                  email: u.email,
                                  name_parts_pending: u.name_parts_pending,
                                })
                              }
                            >
                              {t("certificates.issue.pick")}
                            </Button>
                          </li>
                        ))}
                      </ul>
                    )}
                  </>
                )}
              </div>
            )}
          </div>
        ) : null}

        {step === "details" ? (
          <div className="space-y-5">
            <div className="grid gap-4 sm:grid-cols-2">
              <label className="block text-sm">
                <span className="mb-1.5 block font-medium">
                  {t("certificates.issue.achievement")}{" "}
                  <span className="text-xs font-normal text-[var(--color-text-muted)]">
                    ({needs?.achievement ? t("certificates.issue.required") : t("certificates.issue.optional")})
                  </span>
                </span>
                <input
                  className={FIELD}
                  value={achievement}
                  maxLength={ACHIEVEMENT_MAX}
                  placeholder={t("certificates.issue.achievementPlaceholder")}
                  onChange={(e) => setAchievement(e.target.value)}
                  aria-invalid={achievementMissing}
                  aria-describedby={achievementSuggested ? "issue-achievement-suggested" : undefined}
                  data-testid="issue-achievement"
                />
                {achievementSuggested ? (
                  <span
                    id="issue-achievement-suggested"
                    className="mt-1 block text-xs text-[var(--color-text-muted)]"
                    data-testid="issue-achievement-suggested"
                  >
                    {t("certificates.issue.achievementSuggested")}
                  </span>
                ) : null}
              </label>
              <label className="block text-sm">
                <span className="mb-1.5 block font-medium">
                  {t("certificates.issue.grade")}{" "}
                  <span className="text-xs font-normal text-[var(--color-text-muted)]">
                    ({needs?.grade ? t("certificates.issue.required") : t("certificates.issue.optional")})
                  </span>
                </span>
                <input
                  className={FIELD}
                  value={grade}
                  maxLength={GRADE_MAX}
                  placeholder={t("certificates.issue.gradePlaceholder")}
                  onChange={(e) => setGrade(e.target.value)}
                  aria-invalid={gradeMissing}
                />
              </label>
            </div>
            {achievementMissing || gradeMissing ? (
              <p className="text-sm text-red-600" role="alert">
                {t("certificates.issue.fieldRequired")}
              </p>
            ) : null}

            <div className="grid gap-4 sm:grid-cols-2">
              <label className="block text-sm">
                <span className="mb-1.5 block font-medium">{t("certificates.issue.dateGregorian")}</span>
                <input
                  type="date"
                  className={FIELD}
                  value={issuedOn}
                  min={range.min}
                  max={range.max}
                  onChange={(e) => changeDate(e.target.value)}
                  aria-invalid={!dateOk}
                />
                <span className="mt-1 block text-xs text-[var(--color-text-muted)]">{t("certificates.issue.dateHint")}</span>
                {!dateOk ? (
                  <span className="mt-1 block text-sm text-red-600" role="alert">
                    {t("certificates.issue.dateInvalid", { min: range.min, max: range.max })}
                  </span>
                ) : null}
              </label>
              <fieldset className="text-sm">
                <legend className="mb-1.5 font-medium">{t("certificates.issue.hijri")}</legend>
                <div className="grid grid-cols-[4.5rem_1fr_5.5rem] gap-2">
                  <label>
                    <span className="sr-only">{t("certificates.issue.hijriDay")}</span>
                    <input
                      inputMode="numeric"
                      className={FIELD}
                      value={hijri.d}
                      aria-label={t("certificates.issue.hijriDay")}
                      onChange={(e) => setHijri({ ...hijri, d: e.target.value.replace(/\D/g, "").slice(0, 2) })}
                    />
                  </label>
                  <label>
                    <span className="sr-only">{t("certificates.issue.hijriMonth")}</span>
                    <select
                      className={FIELD}
                      value={hijri.m}
                      aria-label={t("certificates.issue.hijriMonth")}
                      onChange={(e) => setHijri({ ...hijri, m: e.target.value })}
                    >
                      {Array.from({ length: 12 }, (_, i) => (
                        <option key={i + 1} value={String(i + 1)}>
                          {t(`certificates.hijriMonths.m${i + 1}`)}
                        </option>
                      ))}
                    </select>
                  </label>
                  <label>
                    <span className="sr-only">{t("certificates.issue.hijriYear")}</span>
                    <input
                      inputMode="numeric"
                      className={FIELD}
                      value={hijri.y}
                      aria-label={t("certificates.issue.hijriYear")}
                      onChange={(e) => setHijri({ ...hijri, y: e.target.value.replace(/\D/g, "").slice(0, 4) })}
                    />
                  </label>
                </div>
                <span className="mt-1 block text-xs text-[var(--color-text-muted)]">{t("certificates.issue.hijriHint")}</span>
                {!hijriParts ? (
                  <span className="mt-1 block text-sm text-red-600" role="alert">
                    {t("certificates.issue.hijriInvalid")}
                  </span>
                ) : null}
                <Button
                  type="button"
                  variant="link"
                  size="xs"
                  className="px-0"
                  onClick={() => setHijri(hijriInput(toHijri(issuedOn)))}
                >
                  {t("certificates.issue.hijriRecompute")}
                </Button>
              </fieldset>
            </div>

            {students.length > 1 ? (
              <div className="rounded-xl border border-gray-100">
                <button
                  type="button"
                  className="flex w-full items-center justify-between px-3 py-2 text-start text-sm font-medium"
                  aria-expanded={showOverrides}
                  onClick={() => setShowOverrides((v) => !v)}
                >
                  {t("certificates.issue.perStudent")}
                  <span aria-hidden>{showOverrides ? "−" : "+"}</span>
                </button>
                {showOverrides ? (
                  <div className="space-y-2 border-t border-gray-100 p-3">
                    <p className="text-xs text-[var(--color-text-muted)]">{t("certificates.issue.perStudentHint")}</p>
                    {students.map((s) => (
                      <div key={s.id} className="grid gap-2 sm:grid-cols-[1fr_1fr_10rem] sm:items-center">
                        <span className="text-sm font-medium">{s.full_name}</span>
                        <input
                          className={FIELD}
                          maxLength={ACHIEVEMENT_MAX}
                          aria-label={`${t("certificates.issue.achievement")} · ${s.full_name}`}
                          placeholder={achievement || t("certificates.issue.achievement")}
                          value={overrides[s.id]?.achievement ?? ""}
                          onChange={(e) =>
                            setOverrides((o) => ({
                              ...o,
                              [s.id]: { achievement: e.target.value, grade: o[s.id]?.grade ?? "" },
                            }))
                          }
                        />
                        <input
                          className={FIELD}
                          maxLength={GRADE_MAX}
                          aria-label={`${t("certificates.issue.grade")} · ${s.full_name}`}
                          placeholder={grade || t("certificates.issue.grade")}
                          value={overrides[s.id]?.grade ?? ""}
                          onChange={(e) =>
                            setOverrides((o) => ({
                              ...o,
                              [s.id]: { achievement: o[s.id]?.achievement ?? "", grade: e.target.value },
                            }))
                          }
                        />
                      </div>
                    ))}
                  </div>
                ) : null}
              </div>
            ) : null}
          </div>
        ) : null}

        {step === "confirm" ? (
          <div className="grid gap-5 lg:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
            <div className="space-y-2">
              <h2 className="text-base font-semibold">
                {students[0]
                  ? t("certificates.issue.previewFor", { name: students[0].full_name })
                  : t("certificates.issue.previewTitle")}
              </h2>
              <div className="flex aspect-[297/210] items-center justify-center overflow-hidden rounded-xl border border-gray-100 bg-[var(--color-bg)]">
                {preview.loading ? (
                  <p className="text-sm text-[var(--color-text-muted)]">{t("certificates.issue.previewLoading")}</p>
                ) : preview.src ? (
                  <img src={preview.src} alt={t("certificates.issue.previewTitle")} className="h-full w-full object-contain" />
                ) : (
                  <p className="px-4 text-center text-sm text-[var(--color-text-muted)]">
                    {t("certificates.issue.previewUnavailable")}
                  </p>
                )}
              </div>
              {preview.sample ? (
                <p className="text-xs text-[var(--color-text-muted)]">{t("certificates.issue.previewSample")}</p>
              ) : null}
            </div>
            <div className="space-y-3 text-sm">
              <dl className="space-y-2">
                <div>
                  <dt className="text-[var(--color-text-muted)]">{t("certificates.issue.steps.template")}</dt>
                  <dd className="font-medium">
                    {template?.name} · {kindLabel(t, template?.kind)}
                  </dd>
                </div>
                {mode === "room" && room ? (
                  <div>
                    <dt className="text-[var(--color-text-muted)]">{t("certificates.issue.room")}</dt>
                    <dd className="font-medium">{room.name}</dd>
                  </div>
                ) : null}
                {achievement.trim() ? (
                  <div>
                    <dt className="text-[var(--color-text-muted)]">{t("certificates.issue.achievement")}</dt>
                    <dd className="font-medium">{achievement}</dd>
                  </div>
                ) : null}
                {grade.trim() ? (
                  <div>
                    <dt className="text-[var(--color-text-muted)]">{t("certificates.issue.grade")}</dt>
                    <dd className="font-medium">{grade}</dd>
                  </div>
                ) : null}
                <div>
                  <dt className="text-[var(--color-text-muted)]">{t("certificates.issue.dateGregorian")}</dt>
                  <dd className="font-medium">
                    {formatIssuedOn(issuedOn, i18n.language)} · {formatHijriFor(t, hijriParts)}
                  </dd>
                </div>
              </dl>
              <p className="text-base font-semibold" data-testid="issue-summary">
                {t("certificates.issue.summary", { count })}
              </p>
              {mayRelease ? (
                <fieldset className="space-y-2 rounded-xl border border-gray-100 p-3" data-testid="issue-release">
                  <legend className="px-1 text-sm font-semibold">{t("certificates.issue.releaseTitle")}</legend>
                  <label className="flex items-start gap-2">
                    <input
                      type="radio"
                      name="release"
                      className="mt-1 size-4 accent-[var(--color-primary)]"
                      checked={!releaseNow}
                      onChange={() => setReleaseNow(false)}
                      data-testid="issue-release-later"
                    />
                    <span>
                      <span className="block font-medium">{t("certificates.issue.releaseLater")}</span>
                      <span className="block text-xs text-[var(--color-text-muted)]">
                        {t("certificates.issue.releaseLaterHint")}
                      </span>
                    </span>
                  </label>
                  <label className="flex items-start gap-2">
                    <input
                      type="radio"
                      name="release"
                      className="mt-1 size-4 accent-[var(--color-primary)]"
                      checked={releaseNow}
                      onChange={() => setReleaseNow(true)}
                      data-testid="issue-release-now"
                    />
                    <span>
                      <span className="block font-medium">{t("certificates.issue.releaseNow")}</span>
                      <span className="block text-xs text-[var(--color-text-muted)]">
                        {t("certificates.issue.releaseNowHint")}
                      </span>
                    </span>
                  </label>
                </fieldset>
              ) : (
                <p
                  className="rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs text-amber-900"
                  role="note"
                  data-testid="issue-teacher-note"
                >
                  {t("certificates.issue.teacherNote")}
                </p>
              )}
              {release ? (
                <>
                  <p data-testid="issue-email-count">
                    {t("certificates.issue.emailCount", { count: sendEmail ? count : 0 })}
                  </p>
                  {emailLimited ? (
                    <p
                      className="rounded-lg border border-amber-200 bg-amber-50 px-3 py-2 text-xs text-amber-900"
                      role="note"
                      data-testid="issue-email-limit"
                    >
                      {t("certificates.release.emailLimit")}
                    </p>
                  ) : (
                    <>
                      <p className="text-xs text-[var(--color-text-muted)]">
                        {noEmail ? t("certificates.issue.noEmailNote") : t("certificates.issue.emailNote")}
                      </p>
                      <label className="flex items-center gap-2">
                        <input
                          type="checkbox"
                          className="size-4 accent-[var(--color-primary)]"
                          checked={noEmail}
                          onChange={(e) => setNoEmail(e.target.checked)}
                          data-testid="issue-no-email"
                        />
                        {t("certificates.issue.noEmail")}
                      </label>
                    </>
                  )}
                </>
              ) : (
                <p className="text-xs text-[var(--color-text-muted)]" data-testid="issue-held-note">
                  {t("certificates.issue.heldNoEmail")}
                </p>
              )}
            </div>
          </div>
        ) : null}

        {error ? (
          <p className="text-sm text-red-600" role="alert">
            {error}
          </p>
        ) : null}

        <div className="flex flex-wrap justify-between gap-2 border-t border-gray-100 pt-4">
          <Button
            type="button"
            variant="outline"
            disabled={step === "template" || busy}
            onClick={() => setStep(STEPS[Math.max(0, STEPS.indexOf(step) - 1)]!)}
          >
            {t("certificates.issue.back")}
          </Button>
          {step === "confirm" ? (
            <Button type="button" loading={busy} disabled={count === 0} onClick={() => void submit(false)}>
              {t("certificates.issue.issue")}
            </Button>
          ) : (
            <Button
              type="button"
              disabled={!canNext[step]}
              onClick={() => {
                setError(null);
                setStep(STEPS[STEPS.indexOf(step) + 1]!);
              }}
            >
              {t("certificates.issue.next")}
            </Button>
          )}
        </div>
      </section>

      <Modal open={askDuplicate} title={t("certificates.issue.duplicateTitle")} onClose={() => setAskDuplicate(false)}>
        <div className="space-y-4">
          <p className="text-sm" data-testid="issue-duplicate">
            {t("certificates.issue.duplicateBody")}
          </p>
          <div className="flex flex-wrap justify-end gap-2">
            <Button type="button" variant="outline" onClick={() => setAskDuplicate(false)}>
              {t("certificates.issue.duplicateCancel")}
            </Button>
            <Button type="button" loading={busy} onClick={() => void submit(true)}>
              {t("certificates.issue.duplicateConfirm")}
            </Button>
          </div>
        </div>
      </Modal>
    </PageShell>
  );
}
