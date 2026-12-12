-- AF-019 phase 4: which supervisor oversees which teacher (study 6.1, 7).
-- A teacher has at most one supervisor (the primary key); a supervisor has
-- any number of teachers. Role integrity (left side a teacher, right side a
-- supervisor) is kept by the application in the same transaction as each
-- write. Re-runnable.
CREATE TABLE IF NOT EXISTS teacher_supervision (
    teacher_id    UUID PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    supervisor_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    assigned_by   UUID REFERENCES users(id) ON DELETE SET NULL,
    assigned_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (teacher_id <> supervisor_id)
);
CREATE INDEX IF NOT EXISTS teacher_supervision_supervisor_idx ON teacher_supervision (supervisor_id);
