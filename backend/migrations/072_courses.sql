-- AF-024 phase B: المقرر (the course of an academic year), its break ranges and
-- the launch invitations sent to the أميرات.
-- State (draft, preparing, registration, running, finished, archived) is never
-- stored: it is derived from the dates and the two flags (src/courses).
-- Instants are UTC (TIMESTAMPTZ); the teaching days and the breaks are dates in
-- the course zone. "Registration opens before teaching ends" needs the zone, so
-- the server checks it (courses::validate_dates); the two simple orders are
-- checked here too. Overlapping courses are refused by the server under an
-- advisory lock.
-- The attendance values (late_after_minutes ... attendance_certificate_percent)
-- are stored now and used by the attendance phase.
-- Idempotent (IF NOT EXISTS), like 038-050, so a rollback and redeploy can apply it again.
CREATE TABLE IF NOT EXISTS courses (
    id                                 UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name_ar                            TEXT NOT NULL,
    name_en                            TEXT NULL,
    academic_year                      TEXT NOT NULL,
    timezone                           TEXT NOT NULL DEFAULT 'Asia/Muscat',
    registration_opens_at              TIMESTAMPTZ NOT NULL,
    registration_closes_at             TIMESTAMPTZ NOT NULL,
    teaching_starts_on                 DATE NOT NULL,
    teaching_ends_on                   DATE NOT NULL,
    default_capacity                   INTEGER NOT NULL DEFAULT 15 CHECK (default_capacity BETWEEN 1 AND 500),
    default_duration_minutes           INTEGER NOT NULL DEFAULT 60 CHECK (default_duration_minutes BETWEEN 10 AND 300),
    late_after_minutes                 INTEGER NOT NULL DEFAULT 10 CHECK (late_after_minutes BETWEEN 0 AND 120),
    attendance_reminder_after_minutes  INTEGER NOT NULL DEFAULT 60 CHECK (attendance_reminder_after_minutes BETWEEN 0 AND 1440),
    attendance_notice_hour             SMALLINT NOT NULL DEFAULT 8 CHECK (attendance_notice_hour BETWEEN 0 AND 23),
    teacher_attendance_edit_days       INTEGER NOT NULL DEFAULT 7 CHECK (teacher_attendance_edit_days BETWEEN 0 AND 365),
    attendance_certificate_percent     SMALLINT NOT NULL DEFAULT 75 CHECK (attendance_certificate_percent BETWEEN 0 AND 100),
    published_at                       TIMESTAMPTZ NULL,
    archived_at                        TIMESTAMPTZ NULL,
    cloned_from_id                     UUID NULL REFERENCES courses(id) ON DELETE SET NULL,
    created_by                         UUID NULL REFERENCES users(id) ON DELETE SET NULL,
    created_at                         TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at                         TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT courses_registration_order CHECK (registration_opens_at < registration_closes_at),
    CONSTRAINT courses_teaching_order CHECK (teaching_starts_on <= teaching_ends_on)
);
CREATE INDEX IF NOT EXISTS courses_registration_opens_idx ON courses (registration_opens_at);

-- Holidays and exam weeks: no حلقة is generated on a date inside a range.
CREATE TABLE IF NOT EXISTS course_breaks (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    course_id   UUID NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
    starts_on   DATE NOT NULL,
    ends_on     DATE NOT NULL,
    label       TEXT NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT course_breaks_order CHECK (starts_on <= ends_on)
);
CREATE INDEX IF NOT EXISTS course_breaks_course_idx ON course_breaks (course_id);

-- The launch e-mail («أضيفي حلقاتك»): one row per course and أميرة. A send is
-- claimed by one upsert whose WHERE allows it only when the last send is an
-- hour old, so a double click (or two admins) never mails twice.
CREATE TABLE IF NOT EXISTS course_invitations (
    course_id      UUID NOT NULL REFERENCES courses(id) ON DELETE CASCADE,
    teacher_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    first_sent_at  TIMESTAMPTZ NOT NULL,
    last_sent_at   TIMESTAMPTZ NOT NULL,
    sent_count     INTEGER NOT NULL DEFAULT 1,
    last_sent_by   UUID NULL REFERENCES users(id) ON DELETE SET NULL,
    PRIMARY KEY (course_id, teacher_id)
);
