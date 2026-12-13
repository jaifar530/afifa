-- AF-024 phase D: attendance (study section 12, owner comment C4; D27-D37).
--
-- session_attendance.status: present | late | excused | absent; NULL = not
-- decided yet. `attended` stays and follows the status (present or late), so
-- the reports that read it keep working; a trigger keeps the two in step on
-- every write, so a late join or a Meet press after the sheet was taken can
-- no longer flip a decided row. marked_by / marked_at: who set the status
-- last, and when.
--
-- sessions.attendance_confirmed_at / _by: attendance was taken («اعتماد
-- الحضور», D28) or the حلقة was closed as not held («لم تُعقد»: the reason in
-- not_held_reason). Either one makes the حلقة resolved; nothing chases it
-- any more.
--
-- Existing rows are mapped once, when the column is first added (so a re-run
-- cannot turn an undecided row with a join into `present`):
--   attendance_note = 'excused'           -> excused (attended becomes false)
--   attended AND attendance_note = 'late' -> late
--   attended                              -> present
--   anything else                         -> NULL (undecided)
-- legacy_attended keeps `attended` as it was on the rows whose `attended` the
-- mapping changes (excused rows that were present), so the mapping can be
-- undone; NULL elsewhere. Written once, with the mapping.
--
-- Two more triggers protect course حلقات (rooms.course_id set):
-- * an empty placeholder row (no status, not attended, never joined or
--   pressed) is not inserted for a حلقة that has already ended or was
--   resolved: the enrolment paths add a row to every `scheduled` session,
--   and an unstarted or حضوري حلقة stays `scheduled` for ever, so a student
--   who joins the series later would otherwise land on old sheets;
-- * a row of a resolved حلقة is kept when a statement deletes it directly
--   (a student leaving or being moved deletes her rows on `scheduled`
--   sessions); deleting the session or the user (a cascade) still removes it.
-- Idempotent (guarded DO block, IF NOT EXISTS, CREATE OR REPLACE).
DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_schema = current_schema() AND table_name = 'session_attendance' AND column_name = 'status'
    ) THEN
        ALTER TABLE session_attendance ADD COLUMN status TEXT NULL
            CHECK (status IN ('present', 'late', 'excused', 'absent'));
        -- Fix pass 1 (finding 16): the value before the mapping is kept on
        -- the rows the mapping changes, so it can be undone (taken in the
        -- same statement, from the row as it was).
        ALTER TABLE session_attendance ADD COLUMN IF NOT EXISTS legacy_attended BOOLEAN NULL;
        UPDATE session_attendance SET status = CASE
                WHEN attendance_note = 'excused' THEN 'excused'
                WHEN attended AND attendance_note = 'late' THEN 'late'
                ELSE 'present'
            END,
            legacy_attended = CASE WHEN attendance_note = 'excused' AND attended THEN true END
        WHERE attended OR attendance_note = 'excused';
        UPDATE session_attendance SET attended = false WHERE status = 'excused';
    END IF;
END $$;

ALTER TABLE session_attendance ADD COLUMN IF NOT EXISTS legacy_attended BOOLEAN NULL;
ALTER TABLE session_attendance ADD COLUMN IF NOT EXISTS marked_by UUID NULL REFERENCES users(id) ON DELETE SET NULL;
ALTER TABLE session_attendance ADD COLUMN IF NOT EXISTS marked_at TIMESTAMPTZ NULL;

ALTER TABLE sessions ADD COLUMN IF NOT EXISTS attendance_confirmed_at TIMESTAMPTZ NULL;
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS attendance_confirmed_by UUID NULL REFERENCES users(id) ON DELETE SET NULL;
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS not_held_reason TEXT NULL;
CREATE INDEX IF NOT EXISTS sessions_attendance_open_idx ON sessions (scheduled_at)
    WHERE attendance_confirmed_at IS NULL;

-- `attended` follows `status` (present or late). A student's first join
-- (the live room's or Meet's writer sets `attended` and `joined_at`) on a
-- sheet nobody has resolved wins, as it did before: the row goes back to
-- undecided and the sheet proposes again. A rejoin is no new evidence, and
-- a confirmed or «لم تُعقد» sheet keeps what was taken.
CREATE OR REPLACE FUNCTION afifa_attendance_follow_status() RETURNS trigger AS $$
BEGIN
    IF TG_OP = 'UPDATE' AND NEW.status IS NOT NULL
       AND NEW.status IS NOT DISTINCT FROM OLD.status
       AND NEW.attended AND NOT OLD.attended
       AND OLD.joined_at IS NULL AND NEW.joined_at IS NOT NULL
       AND NOT EXISTS (
           SELECT 1 FROM sessions s
           WHERE s.id = NEW.session_id
             AND (s.attendance_confirmed_at IS NOT NULL OR s.not_held_reason IS NOT NULL)
       ) THEN
        NEW.status := NULL;
        NEW.marked_by := NULL;
        NEW.marked_at := NULL;
        RETURN NEW;
    END IF;
    IF NEW.status IS NOT NULL THEN
        NEW.attended := NEW.status IN ('present', 'late');
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS session_attendance_follow_status ON session_attendance;
CREATE TRIGGER session_attendance_follow_status
    BEFORE INSERT OR UPDATE ON session_attendance
    FOR EACH ROW EXECUTE FUNCTION afifa_attendance_follow_status();

CREATE OR REPLACE FUNCTION afifa_attendance_skip_late_placeholder() RETURNS trigger AS $$
BEGIN
    IF NEW.status IS NULL AND NOT NEW.attended AND NEW.joined_at IS NULL
       AND COALESCE(NEW.join_clicks, 0) = 0 THEN
        IF EXISTS (
            SELECT 1 FROM sessions s JOIN rooms r ON r.id = s.room_id
            WHERE s.id = NEW.session_id AND r.course_id IS NOT NULL
              AND (s.attendance_confirmed_at IS NOT NULL
                   OR s.scheduled_at + make_interval(mins => s.duration_minutes) <= now())
        ) THEN
            RETURN NULL;
        END IF;
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS session_attendance_skip_late_placeholder ON session_attendance;
CREATE TRIGGER session_attendance_skip_late_placeholder
    BEFORE INSERT ON session_attendance
    FOR EACH ROW EXECUTE FUNCTION afifa_attendance_skip_late_placeholder();

CREATE OR REPLACE FUNCTION afifa_attendance_keep_resolved() RETURNS trigger AS $$
BEGIN
    IF pg_trigger_depth() = 1 AND EXISTS (
        SELECT 1 FROM sessions s JOIN rooms r ON r.id = s.room_id
        WHERE s.id = OLD.session_id AND r.course_id IS NOT NULL AND s.attendance_confirmed_at IS NOT NULL
    ) THEN
        RETURN NULL;
    END IF;
    RETURN OLD;
END;
$$ LANGUAGE plpgsql;

DROP TRIGGER IF EXISTS session_attendance_keep_resolved ON session_attendance;
CREATE TRIGGER session_attendance_keep_resolved
    BEFORE DELETE ON session_attendance
    FOR EACH ROW EXECUTE FUNCTION afifa_attendance_keep_resolved();
