-- AF-024 phase E: the new year (study D1, 4.1). «نسخ من مقرر سابق» makes next
-- year's مقرر (courses.cloned_from_id, migration 072) and copies every
-- confirmed series of the source as a draft for the same أميرة.
-- rooms.cloned_from_id names the series a draft was copied from (NULL for a
-- series added by hand); a series is copied at most once into one course.
-- Idempotent (IF NOT EXISTS).
ALTER TABLE rooms ADD COLUMN IF NOT EXISTS cloned_from_id UUID NULL REFERENCES rooms(id) ON DELETE SET NULL;
CREATE UNIQUE INDEX IF NOT EXISTS rooms_one_copy_per_course
    ON rooms (course_id, cloned_from_id) WHERE cloned_from_id IS NOT NULL;
