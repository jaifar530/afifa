// SPDX-License-Identifier: AGPL-3.0-or-later

// AF-019 phase 4: one of her teachers (`/supervision/teachers/:id`), for the
// supervisor (in scope) and the admin. Header: contact, last seen, Calendar,
// qiraat, supervisor. Tabs: الحلقات (to the existing room page), الطالبات
// (to the existing progress page), الحلقات (last and next 30 days).
// Phase 5: «إنشاء حلقة لها» (`supervision_manage`) and «استماع» on a live
// session.
// AF-049 S2: each student's furthest آية in her مقرر's سورة («الآية 12 من 30»).

import { useState } from "react";
import { Link, useNavigate, useParams } from "react-router-dom";
import { useTranslation } from "react-i18next";
import axios from "axios";
import { PageShell } from "../../components/layout/PageShell";
import { PageCard } from "../../components/layout/PageCard";
import { Badge } from "../../components/ui/Badge";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "../../components/ui/tabs";
import {
  useSupervisedTeacher,
  useSupervisedTeacherStudents,
  type TeacherDetail,
  type TeacherSession,
  type TeacherStudent,
} from "../../data/supervision";
import { surahProgressOf } from "../../lib/surahProgress";
import { cn } from "@/lib/utils";
import { QIRAAT_OPTIONS } from "../../data/qiraat";
import { useLocaleDate } from "../../hooks/useLocaleDate";
import { can } from "../../lib/permissions";
import { liveEntry } from "../../lib/joinableLive";
import { liveSessionPath } from "../../lib/sessionNav";
import { useAuthStore } from "../../stores/authStore";
import { Button } from "../../components/ui/Button";
import { RoomFormModal } from "../../components/rooms/RoomFormModal";
import { TeacherSeriesSection } from "../../components/courses/TeacherSeriesSection";
import { sessionTitle } from "../../lib/sessionTitle";

type Tab = "rooms" | "students" | "sessions";

const TAB_CLASS =
  "flex-none rounded-none border-b-2 border-transparent px-3 py-2 data-[state=active]:border-[var(--color-primary)] data-[state=active]:bg-transparent data-[state=active]:shadow-none";

function Row({ label, children }: { label: string; children: React.ReactNode }) {
  return (
    <div className="flex min-w-0 flex-wrap items-baseline justify-between gap-x-3 gap-y-1 py-2">
      <dt className="text-sm text-[var(--color-text-muted)]">{label}</dt>
      <dd className="min-w-0 break-words text-sm text-[var(--color-text)]">{children}</dd>
    </div>
  );
}

function Header({ teacher }: { teacher: TeacherDetail }) {
  const { t } = useTranslation();
  const { mediumTime } = useLocaleDate();
  const qiraat = teacher.qiraat_taught.map((slug) => QIRAAT_OPTIONS.find((q) => q.slug === slug)?.ar ?? slug);
  return (
    <PageCard>
      <dl className="divide-y divide-gray-100">
        <Row label={t("supervision.teacher.contact")}>
          <span className="flex min-w-0 max-w-full flex-col items-end gap-0.5">
            <a href={`mailto:${teacher.email}`} dir="ltr" className="max-w-full break-all text-[var(--color-primary)]">
              {teacher.email}
            </a>
            {teacher.phone ? (
              <a href={`tel:${teacher.phone}`} dir="ltr" className="text-[var(--color-primary)]">
                {teacher.phone}
              </a>
            ) : null}
          </span>
        </Row>
        <Row label={t("supervision.teacher.lastSeen")}>
          {teacher.last_seen_at ? mediumTime(teacher.last_seen_at) : t("supervision.teacher.neverSeen")}
        </Row>
        <Row label={t("supervision.teacher.calendar")}>
          {teacher.calendar_connected ? t("supervision.teacher.calendarOn") : t("supervision.teacher.calendarOff")}
        </Row>
        <Row label={t("supervision.teacher.qiraat")}>
          {qiraat.length > 0 ? (
            <span className="flex flex-wrap justify-end gap-1.5">
              {qiraat.map((q) => (
                <Badge key={q} variant="blue">
                  {q}
                </Badge>
              ))}
            </span>
          ) : (
            t("supervision.card.none")
          )}
        </Row>
        <Row label={t("supervision.teacher.supervisor")}>{teacher.supervisor?.name ?? t("users.supervisor.none")}</Row>
      </dl>
    </PageCard>
  );
}

function RoomsTab({ teacher }: { teacher: TeacherDetail }) {
  const { t } = useTranslation();
  const { medium } = useLocaleDate();
  if (teacher.rooms.length === 0) {
    return <p className="py-6 text-center text-sm text-[var(--color-text-muted)]">{t("supervision.teacher.rooms.empty")}</p>;
  }
  return (
    <ul className="grid gap-3 sm:grid-cols-2">
      {teacher.rooms.map((r) => (
        <li key={r.id}>
          <Link
            to={`/rooms/${r.id}`}
            className="flex min-w-0 flex-col gap-1.5 rounded-2xl border border-gray-100 bg-[var(--color-surface)] p-4 shadow-sm hover:border-[var(--color-primary)]"
          >
            <span className="flex min-w-0 items-center justify-between gap-2">
              <span className="truncate font-semibold text-[var(--color-text)]">{r.name}</span>
              <span className="flex shrink-0 gap-1">
                {!r.is_active ? <Badge variant="gray">{t("supervision.teacher.rooms.archived")}</Badge> : null}
                <Badge variant="outline">
                  {r.is_public ? t("supervision.teacher.rooms.public") : t("supervision.teacher.rooms.private")}
                </Badge>
              </span>
            </span>
            <span className="text-xs text-[var(--color-text-muted)]">
              {t("supervision.teacher.rooms.enrolled", { count: r.enrolled_count, max: r.max_students })}
            </span>
            {r.pending_count > 0 ? (
              <span className="text-xs text-amber-900">{t("supervision.teacher.rooms.pending", { count: r.pending_count })}</span>
            ) : null}
            <span className="text-xs text-[var(--color-text-muted)]">
              {t("supervision.card.nextSession")}: {r.next_session_at ? medium(r.next_session_at) : t("supervision.card.none")}
            </span>
          </Link>
        </li>
      ))}
    </ul>
  );
}

/** AF-049 S2: «الآية 12 من 30» in the مقرر's سورة; «لم تبدأ بعد» when seated
 * with nothing counted; «—» when she has no such مقرر. */
function SurahProgressCell({ row, none }: { row: TeacherStudent; none: string }) {
  const { t } = useTranslation();
  const p = surahProgressOf(row);
  return (
    <div data-testid="student-surah-progress">
      <dt className="text-[var(--color-text-muted)]">{t("supervision.teacher.students.surahProgress")}</dt>
      <dd className="text-[var(--color-text)]">
        {p === null
          ? none
          : p.furthest === null
            ? t("supervision.teacher.students.surahNotStarted")
            : t("recitations.reachedAyahHers", { n: p.furthest, total: p.total })}
      </dd>
    </div>
  );
}

function StudentsTab({ teacherId, active }: { teacherId: string; active: boolean }) {
  const { t } = useTranslation();
  const { medium } = useLocaleDate();
  const query = useSupervisedTeacherStudents(teacherId, active);
  const none = t("supervision.card.none");
  if (query.isPending) {
    return (
      <div className="flex justify-center py-6">
        <div className="h-6 w-6 animate-spin rounded-full border-4 border-[var(--color-primary)] border-t-transparent" />
      </div>
    );
  }
  if (query.isError) {
    return (
      <p className="text-sm text-red-600" role="alert">
        {t("supervision.teacher.students.loadError")}
      </p>
    );
  }
  const rows = query.data ?? [];
  // AF-049 S2: «التقدّم في السورة» beside «آخر تلاوة» once any of her students
  // sits in a مقرر with a سورة; the others read «—» there.
  const withSurah = rows.some((s) => surahProgressOf(s) !== null);
  if (rows.length === 0) {
    return <p className="py-6 text-center text-sm text-[var(--color-text-muted)]">{t("supervision.teacher.students.empty")}</p>;
  }
  // A list of cards: it reads on a phone without sideways scrolling.
  return (
    <ul className="divide-y divide-gray-100" data-testid="teacher-students">
      {rows.map((s) => (
        <li key={s.id} className="flex min-w-0 flex-col gap-1 py-3">
          <Link
            to={`/students/${s.id}/progress`}
            className="truncate font-medium text-[var(--color-primary)] underline-offset-4 hover:underline"
            aria-label={t("supervision.teacher.students.openProgress", { name: s.full_name || s.name })}
          >
            {s.full_name || s.name}
          </Link>
          <dl
            className={cn(
              "grid grid-cols-2 gap-x-3 gap-y-1 text-xs",
              withSurah ? "sm:grid-cols-3 lg:grid-cols-5" : "sm:grid-cols-4",
            )}
          >
            <div className="min-w-0">
              <dt className="text-[var(--color-text-muted)]">{t("supervision.teacher.students.halaqah")}</dt>
              <dd className="truncate text-[var(--color-text)]">{s.rooms.map((r) => r.name).join("، ") || none}</dd>
            </div>
            <div>
              <dt className="text-[var(--color-text-muted)]">{t("supervision.teacher.students.since")}</dt>
              <dd className="text-[var(--color-text)]">{s.since ? medium(s.since) : none}</dd>
            </div>
            <div>
              <dt className="text-[var(--color-text-muted)]">{t("supervision.teacher.students.attendance")}</dt>
              <dd className="text-[var(--color-text)]">{s.attendance_rate == null ? none : `${Math.round(s.attendance_rate)}%`}</dd>
            </div>
            <div>
              <dt className="text-[var(--color-text-muted)]">{t("supervision.teacher.students.lastRecitation")}</dt>
              <dd className="text-[var(--color-text)]">{s.last_recitation_at ? medium(s.last_recitation_at) : none}</dd>
            </div>
            {withSurah ? <SurahProgressCell row={s} none={none} /> : null}
          </dl>
          <p className="flex min-w-0 flex-wrap gap-x-3 text-xs">
            <span className="sr-only">{t("supervision.teacher.students.contact")}</span>
            <a href={`mailto:${s.email}`} dir="ltr" className="truncate text-[var(--color-primary)]">
              {s.email}
            </a>
            {s.phone ? (
              <a href={`tel:${s.phone}`} dir="ltr" className="text-[var(--color-primary)]">
                {s.phone}
              </a>
            ) : null}
          </p>
        </li>
      ))}
    </ul>
  );
}

function SessionList({ title, items, teacherId }: { title: string; items: TeacherSession[]; teacherId: string }) {
  const { t } = useTranslation();
  const { mediumTime } = useLocaleDate();
  const user = useAuthStore((s) => s.user);
  return (
    <section>
      <h3 className="mb-2 text-sm font-semibold text-[var(--color-text)]">{title}</h3>
      {items.length === 0 ? (
        <p className="text-sm text-[var(--color-text-muted)]">{t("supervision.teacher.sessions.empty")}</p>
      ) : (
        <ul className="divide-y divide-gray-100">
          {items.map((s) => (
            <li key={s.id} className="flex min-w-0 flex-wrap items-center justify-between gap-2 py-2">
              <Link to={`/sessions/${s.id}`} className="min-w-0 truncate text-sm text-[var(--color-primary)]">
                {sessionTitle(t, s)} · {s.room_name}
              </Link>
              {s.status === "in_progress" ? (
                <Link
                  to={liveSessionPath(s.id)}
                  className="rounded-full bg-red-600 px-3 py-1 text-xs font-semibold text-white hover:bg-red-600/90"
                  data-testid={`teacher-session-live-${s.id}`}
                >
                  {liveEntry({ teacher_id: teacherId }, user) === "listen"
                    ? t("liveSession.listen")
                    : t("liveSession.banner.join")}
                </Link>
              ) : null}
              <span className="text-xs text-[var(--color-text-muted)]">
                {mediumTime(s.scheduled_at)}
                {s.status === "cancelled" ? ` · ${t("sessions.cancelled")}` : null}
                {s.status === "completed"
                  ? ` · ${t("supervision.teacher.sessions.attendance", { attended: s.attended_count, total: s.attendance_count })}`
                  : null}
              </span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function SessionsTab({ teacher, now }: { teacher: TeacherDetail; now: number }) {
  const { t } = useTranslation();
  const upcoming = teacher.sessions
    .filter((s) => new Date(s.scheduled_at).getTime() >= now && s.status !== "completed")
    .sort((a, b) => a.scheduled_at.localeCompare(b.scheduled_at));
  const recent = teacher.sessions
    .filter((s) => !upcoming.includes(s))
    .sort((a, b) => b.scheduled_at.localeCompare(a.scheduled_at));
  return (
    <div className="space-y-6">
      <SessionList title={t("supervision.teacher.sessions.upcoming")} items={upcoming} teacherId={teacher.id} />
      <SessionList title={t("supervision.teacher.sessions.recent")} items={recent} teacherId={teacher.id} />
    </div>
  );
}

export function TeacherDetailPage() {
  const { t } = useTranslation();
  const { id } = useParams<{ id: string }>();
  const user = useAuthStore((s) => s.user);
  const query = useSupervisedTeacher(id);
  const navigate = useNavigate();
  const [tab, setTab] = useState<Tab>("rooms");
  const [createOpen, setCreateOpen] = useState(false);
  const [now] = useState(() => Date.now());
  const isAdmin = can(user, "scope_all");
  const listCrumb = isAdmin
    ? { label: t("nav.supervision"), to: "/admin/supervision" }
    : { label: t("nav.myTeachers"), to: "/supervision/teachers" };

  if (query.isPending) {
    return (
      <div className="flex justify-center py-16">
        <div className="h-10 w-10 animate-spin rounded-full border-4 border-[var(--color-primary)] border-t-transparent" />
      </div>
    );
  }
  if (query.isError || !query.data) {
    const missing = axios.isAxiosError(query.error) && query.error.response?.status === 404;
    const message = missing ? t("supervision.teacher.notFound") : t("supervision.teacher.loadError");
    return (
      <PageShell
      helpScreen="supervision-teacher" backTo={{ to: listCrumb.to, label: listCrumb.label }} title={message}>
        <PageCard className="text-center">
          <p className="text-[var(--color-text-muted)]">{message}</p>
        </PageCard>
      </PageShell>
    );
  }

  const teacher = query.data;
  const name = teacher.full_name || teacher.name;
  return (
    <PageShell
      helpScreen="supervision-teacher"
      backTo={{ to: listCrumb.to, label: listCrumb.label }}
      breadcrumb={[{ label: t("nav.home"), to: "/" }, listCrumb, { label: name }]}
      title={name}
      titleAside={<Badge variant="blue">{t("auth.teacher")}</Badge>}
      contentClassName="space-y-6"
    >
      <Header teacher={teacher} />
      {/* AF-019 phase 5: organising her teachers' halaqat (`supervisor_manage`). */}
      {can(user, "supervision_manage") ? (
        <div className="flex justify-end">
          <Button type="button" variant="primary" onClick={() => setCreateOpen(true)} data-testid="create-room-for-teacher">
            {t("supervision.teacher.createRoom")}
          </Button>
        </div>
      ) : null}
      <RoomFormModal
        open={createOpen}
        mode="create"
        room={null}
        choosesTeacher={false}
        forTeacher={{ id: teacher.id, name }}
        onClose={() => setCreateOpen(false)}
        onSaved={(created) => {
          void query.refetch();
          if (created) void navigate(`/rooms/${created.id}`);
        }}
      />
      {/* AF-024: her series in the current مقرر and «إضافة سلسلة لأميرة». */}
      {can(user, "series_manage") ? (
        <TeacherSeriesSection teacherId={teacher.id} teacherName={name} institutionCode={teacher.institution_code} />
      ) : null}
      <Tabs value={tab} onValueChange={(v) => setTab(v as Tab)}>
        <TabsList className="h-auto w-full flex-wrap justify-start gap-1 bg-transparent p-0">
          <TabsTrigger value="rooms" className={TAB_CLASS}>
            {t("supervision.teacher.tabs.rooms")} ({teacher.rooms.length})
          </TabsTrigger>
          <TabsTrigger value="students" className={TAB_CLASS}>
            {t("supervision.teacher.tabs.students")} ({teacher.students_count})
          </TabsTrigger>
          <TabsTrigger value="sessions" className={TAB_CLASS}>
            {t("supervision.teacher.tabs.sessions")}
          </TabsTrigger>
        </TabsList>
        <TabsContent value="rooms" className="pt-4">
          <RoomsTab teacher={teacher} />
        </TabsContent>
        <TabsContent value="students" className="pt-4">
          <StudentsTab teacherId={teacher.id} active={tab === "students"} />
        </TabsContent>
        <TabsContent value="sessions" className="pt-4">
          <SessionsTab teacher={teacher} now={now} />
        </TabsContent>
      </Tabs>
    </PageShell>
  );
}
