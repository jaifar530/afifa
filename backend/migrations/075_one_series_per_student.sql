-- AF-024 phase C: one series per student (owner comment C3, study D15, note B3).
--
-- enrollments.course_id is the course of the enrolment's room (NULL for a free
-- halaqah). A trigger keeps it equal to rooms.course_id on every insert and on
-- every update of room_id or course_id; a second trigger follows a room whose
-- course_id changes. The partial unique index allows at most one pending or
-- approved enrolment per student and course, so a handler that forgot the rule
-- fails on the index instead of giving her a second seat. The API answers that
-- failure `already_in_series`, never a 500.
--
-- Rows that would break the index can only exist where phase B ran and a
-- student was added by hand to two series of one course (production has no
-- course yet). They are resolved before the index is created: the earliest
-- approved row is kept (else the earliest pending one), the others are deleted
-- and counted in a NOTICE.
-- Idempotent (IF NOT EXISTS, CREATE OR REPLACE, guarded DO block), so a rollback
-- and redeploy can apply it again.

ALTER TABLE enrollments ADD COLUMN IF NOT EXISTS course_id UUID NULL REFERENCES courses(id) ON DELETE SET NULL;

CREATE OR REPLACE FUNCTION enrollments_set_course_id() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    SELECT r.course_id INTO NEW.course_id FROM rooms r WHERE r.id = NEW.room_id;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS enrollments_course_id_trg ON enrollments;
CREATE TRIGGER enrollments_course_id_trg
    BEFORE INSERT OR UPDATE OF room_id, course_id ON enrollments
    FOR EACH ROW EXECUTE FUNCTION enrollments_set_course_id();

CREATE OR REPLACE FUNCTION rooms_follow_course_id() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    UPDATE enrollments SET course_id = NEW.course_id WHERE room_id = NEW.id;
    RETURN NULL;
END;
$$;

DROP TRIGGER IF EXISTS rooms_course_id_follow_trg ON rooms;
CREATE TRIGGER rooms_course_id_follow_trg
    AFTER UPDATE OF course_id ON rooms
    FOR EACH ROW WHEN (OLD.course_id IS DISTINCT FROM NEW.course_id)
    EXECUTE FUNCTION rooms_follow_course_id();

UPDATE enrollments e SET course_id = r.course_id
FROM rooms r
WHERE r.id = e.room_id AND e.course_id IS DISTINCT FROM r.course_id;

DO $$
DECLARE
    removed INTEGER;
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_indexes WHERE indexname = 'enrollments_one_series_per_course') THEN
        WITH ranked AS (
            SELECT id, ROW_NUMBER() OVER (
                PARTITION BY student_id, course_id
                ORDER BY (status = 'approved') DESC, enrolled_at ASC, id ASC
            ) AS rn
            FROM enrollments
            WHERE course_id IS NOT NULL AND status IN ('pending', 'approved')
        )
        DELETE FROM enrollments WHERE id IN (SELECT id FROM ranked WHERE rn > 1);
        GET DIAGNOSTICS removed = ROW_COUNT;
        IF removed > 0 THEN
            RAISE NOTICE 'AF-024: % enrolment(s) removed so that each student keeps one series per course', removed;
        END IF;
    END IF;
END $$;

CREATE UNIQUE INDEX IF NOT EXISTS enrollments_one_series_per_course
    ON enrollments (student_id, course_id)
    WHERE course_id IS NOT NULL AND status IN ('pending', 'approved');
