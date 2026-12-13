-- AF-024 phase B: places of حضوري series, the series columns on rooms and the
-- week columns on sessions.
--
-- places: kept by the admin (any institution) and by مشرفات (institutions of
-- their أميرات). institution_code holds an institutions.code without a foreign
-- key, like users.university_code (migration 040): the API is the gate.
--
-- A series (سلسلة حلقات) is a rooms row with course_id set; course_id NULL is
-- a free halaqah as before. The weekly slot is stored on the room
-- (series_weekday 0 = Monday ... 6 = Sunday, as schedules.day_of_week;
-- series_start_minute in the course zone; series_duration_minutes). A series
-- is a draft (invisible to students, no حلقات yet) or confirmed (every week
-- generated).
--
-- sessions.sequence_no is the week number of a course حلقة (1..N); NULL for
-- other sessions. sessions.place_id overrides the series' place for one حلقة
-- (NULL = the series' place). sessions.title stays nullable: an untitled
-- course حلقة shows «الحلقة N».
-- Idempotent (IF NOT EXISTS, guarded DO blocks), so a rollback and redeploy can apply it again.
CREATE TABLE IF NOT EXISTS places (
    id                UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    institution_code  TEXT NOT NULL,
    name_ar           TEXT NOT NULL,
    enabled           BOOLEAN NOT NULL DEFAULT TRUE,
    created_by        UUID NULL REFERENCES users(id) ON DELETE SET NULL,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at        TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT places_name_per_institution UNIQUE (institution_code, name_ar)
);
CREATE INDEX IF NOT EXISTS places_institution_idx ON places (institution_code);

ALTER TABLE rooms ADD COLUMN IF NOT EXISTS course_id UUID NULL REFERENCES courses(id) ON DELETE RESTRICT;
ALTER TABLE rooms ADD COLUMN IF NOT EXISTS delivery_mode TEXT NOT NULL DEFAULT 'online'
    CHECK (delivery_mode IN ('online', 'in_person'));
ALTER TABLE rooms ADD COLUMN IF NOT EXISTS institution_code TEXT NULL;
ALTER TABLE rooms ADD COLUMN IF NOT EXISTS place_id UUID NULL REFERENCES places(id) ON DELETE RESTRICT;
ALTER TABLE rooms ADD COLUMN IF NOT EXISTS series_state TEXT NULL
    CHECK (series_state IN ('draft', 'confirmed'));
ALTER TABLE rooms ADD COLUMN IF NOT EXISTS series_weekday SMALLINT NULL
    CHECK (series_weekday BETWEEN 0 AND 6);
ALTER TABLE rooms ADD COLUMN IF NOT EXISTS series_start_minute SMALLINT NULL
    CHECK (series_start_minute BETWEEN 0 AND 1439);
ALTER TABLE rooms ADD COLUMN IF NOT EXISTS series_duration_minutes INTEGER NULL
    CHECK (series_duration_minutes BETWEEN 10 AND 300);
ALTER TABLE rooms ADD COLUMN IF NOT EXISTS series_added_by UUID NULL REFERENCES users(id) ON DELETE SET NULL;
CREATE INDEX IF NOT EXISTS rooms_course_idx ON rooms (course_id) WHERE course_id IS NOT NULL;

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'rooms_series_complete') THEN
        ALTER TABLE rooms ADD CONSTRAINT rooms_series_complete CHECK (
            course_id IS NULL OR (
                series_state IS NOT NULL
                AND series_weekday IS NOT NULL
                AND series_start_minute IS NOT NULL
                AND series_duration_minutes IS NOT NULL
            )
        );
    END IF;
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'rooms_in_person_place') THEN
        ALTER TABLE rooms ADD CONSTRAINT rooms_in_person_place CHECK (
            delivery_mode = 'online' OR course_id IS NULL OR place_id IS NOT NULL
        );
    END IF;
END $$;

ALTER TABLE sessions ADD COLUMN IF NOT EXISTS sequence_no INTEGER NULL CHECK (sequence_no >= 1);
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS place_id UUID NULL REFERENCES places(id) ON DELETE RESTRICT;
