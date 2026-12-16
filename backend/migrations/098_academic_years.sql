-- AF-046 phase B1: academic years, and one seat per student per academic year.
--
-- Several مقررات may run in one academic year; a student holds at most one
-- pending or approved seat among all the series of one year (owner, 2026-12-15).
-- The year was free text on each course (`courses.academic_year`); it becomes a
-- small record, `academic_years`, with a normalised key so that «1448»,
-- «١٤٤٨هـ» and « 1448 » are one year. The text column stays and the server keeps
-- it equal to the year's name.
--
-- `enrollments.academic_year_id` is the year of the enrolment's series (NULL for
-- a free halaqah). Its own trigger reads it from rooms joined to courses by
-- NEW.room_id (not from NEW.course_id), so the order in which this trigger and
-- 075's fire does not matter; 075's follow trigger (a room changes course)
-- updates enrollments.course_id, which fires this one. A trigger on courses
-- follows a course whose year changes.
--
-- Unlike 075 this migration deletes nothing: if a student already holds two
-- pending or approved seats in one year it stops with a message, and staff
-- decide which seat she keeps.
--
-- Idempotent (IF NOT EXISTS, CREATE OR REPLACE, ON CONFLICT, guarded DO blocks),
-- so a rollback and redeploy can apply it again.

-- The key of a year text: lower case; Arabic-Indic and Persian digits to
-- Western; tatweel removed; every whitespace removed; one trailing «ه» (what is
-- left of «هـ» once the tatweel is gone) removed. `courses::years::key` in the
-- server implements the same rule.
CREATE OR REPLACE FUNCTION academic_year_key(t TEXT) RETURNS TEXT
LANGUAGE sql IMMUTABLE STRICT PARALLEL SAFE AS $$
    SELECT regexp_replace(
        regexp_replace(
            replace(
                translate(lower(t), '٠١٢٣٤٥٦٧٨٩۰۱۲۳۴۵۶۷۸۹', '01234567890123456789'),
                'ـ', ''
            ),
            '[ \t\n\r\f\v\u0085   -     　]', '', 'g'
        ),
        'ه$', ''
    )
$$;

CREATE TABLE IF NOT EXISTS academic_years (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name        TEXT NOT NULL,
    name_key    TEXT NOT NULL UNIQUE,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    created_by  UUID NULL REFERENCES users(id) ON DELETE SET NULL
);

-- One year per distinct key of the courses' year texts, named after the text of
-- the oldest course with that key.
INSERT INTO academic_years (name, name_key, created_at)
SELECT DISTINCT ON (academic_year_key(c.academic_year))
       btrim(c.academic_year), academic_year_key(c.academic_year), c.created_at
FROM courses c
ORDER BY academic_year_key(c.academic_year), c.created_at ASC, c.id ASC
ON CONFLICT (name_key) DO NOTHING;

ALTER TABLE courses ADD COLUMN IF NOT EXISTS academic_year_id UUID NULL
    REFERENCES academic_years(id) ON DELETE RESTRICT;

UPDATE courses c SET academic_year_id = y.id
FROM academic_years y
WHERE c.academic_year_id IS NULL AND y.name_key = academic_year_key(c.academic_year);

DO $$
BEGIN
    IF EXISTS (
        SELECT 1 FROM information_schema.columns
        WHERE table_name = 'courses' AND column_name = 'academic_year_id' AND is_nullable = 'YES'
    ) THEN
        ALTER TABLE courses ALTER COLUMN academic_year_id SET NOT NULL;
    END IF;
END $$;

CREATE INDEX IF NOT EXISTS courses_academic_year_id_idx ON courses (academic_year_id);

-- A course inserted with the text only (an older client, a seed script): its
-- year is found by key, or made from the text when no key matches.
CREATE OR REPLACE FUNCTION courses_fill_academic_year_id() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.academic_year_id IS NULL THEN
        INSERT INTO academic_years (name, name_key)
        VALUES (btrim(NEW.academic_year), academic_year_key(NEW.academic_year))
        ON CONFLICT (name_key) DO NOTHING;
        NEW.academic_year_id := (
            SELECT y.id FROM academic_years y WHERE y.name_key = academic_year_key(NEW.academic_year)
        );
    END IF;
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS courses_fill_academic_year_trg ON courses;
CREATE TRIGGER courses_fill_academic_year_trg
    BEFORE INSERT ON courses
    FOR EACH ROW EXECUTE FUNCTION courses_fill_academic_year_id();

-- The year of each enrolment.
ALTER TABLE enrollments ADD COLUMN IF NOT EXISTS academic_year_id UUID NULL
    REFERENCES academic_years(id) ON DELETE SET NULL;

CREATE OR REPLACE FUNCTION enrollments_set_academic_year_id() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    NEW.academic_year_id := (
        SELECT c.academic_year_id FROM rooms r JOIN courses c ON c.id = r.course_id WHERE r.id = NEW.room_id
    );
    RETURN NEW;
END;
$$;

DROP TRIGGER IF EXISTS enrollments_academic_year_trg ON enrollments;
CREATE TRIGGER enrollments_academic_year_trg
    BEFORE INSERT OR UPDATE OF room_id, course_id, academic_year_id ON enrollments
    FOR EACH ROW EXECUTE FUNCTION enrollments_set_academic_year_id();

CREATE OR REPLACE FUNCTION courses_follow_academic_year_id() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    UPDATE enrollments SET academic_year_id = NEW.academic_year_id
    WHERE room_id IN (SELECT r.id FROM rooms r WHERE r.course_id = NEW.id);
    RETURN NULL;
END;
$$;

DROP TRIGGER IF EXISTS courses_academic_year_follow_trg ON courses;
CREATE TRIGGER courses_academic_year_follow_trg
    AFTER UPDATE OF academic_year_id ON courses
    FOR EACH ROW WHEN (OLD.academic_year_id IS DISTINCT FROM NEW.academic_year_id)
    EXECUTE FUNCTION courses_follow_academic_year_id();

-- Back-fill (the trigger sets the value whatever the SET says).
UPDATE enrollments e SET academic_year_id = c.academic_year_id
FROM rooms r JOIN courses c ON c.id = r.course_id
WHERE r.id = e.room_id AND e.academic_year_id IS DISTINCT FROM c.academic_year_id;

-- Stop, deleting nothing, when a student holds two seats in one year.
DO $$
DECLARE
    students INTEGER;
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_indexes WHERE indexname = 'enrollments_one_seat_per_year') THEN
        SELECT COUNT(*) INTO students FROM (
            SELECT student_id, academic_year_id FROM enrollments
            WHERE academic_year_id IS NOT NULL AND status IN ('pending', 'approved')
            GROUP BY student_id, academic_year_id
            HAVING COUNT(*) > 1
        ) twice;
        IF students > 0 THEN
            RAISE EXCEPTION 'AF-046: % student(s) hold two pending or approved seats in one academic year; nothing was changed. Decide which seat each keeps, then deploy again. Pre-check: SELECT e.student_id, c.academic_year, COUNT(*) FROM enrollments e JOIN rooms r ON r.id=e.room_id JOIN courses c ON c.id=r.course_id WHERE e.status IN (''pending'',''approved'') GROUP BY 1,2 HAVING COUNT(*)>1;', students;
        END IF;
    END IF;
END $$;

CREATE UNIQUE INDEX IF NOT EXISTS enrollments_one_seat_per_year
    ON enrollments (student_id, academic_year_id)
    WHERE academic_year_id IS NOT NULL AND status IN ('pending', 'approved');
