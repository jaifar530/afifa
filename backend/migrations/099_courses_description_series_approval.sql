-- AF-046 phase B2 (build notes 1.1): a course's short description and its
-- place in the list of open courses; the approval of an أميرة's series by her
-- مشرفة (setting `courses.series_approval`, off by default).
--
-- `rooms.series_approval`: NULL = never under approval (counts as approved);
-- 'pending' and 'returned' series are not offered to students. Migration 073's
-- `series_state` (draft / confirmed) is not touched: approval is a column of
-- its own. Existing rows stay NULL.
--
-- New file only; re-runnable (IF NOT EXISTS, guarded constraint).

ALTER TABLE courses ADD COLUMN IF NOT EXISTS description_ar TEXT NULL;
ALTER TABLE courses ADD COLUMN IF NOT EXISTS description_en TEXT NULL;
ALTER TABLE courses ADD COLUMN IF NOT EXISTS sort_order INTEGER NOT NULL DEFAULT 0;

ALTER TABLE rooms ADD COLUMN IF NOT EXISTS series_approval TEXT NULL;
ALTER TABLE rooms ADD COLUMN IF NOT EXISTS series_approval_note TEXT NULL;
ALTER TABLE rooms ADD COLUMN IF NOT EXISTS series_submitted_at TIMESTAMPTZ NULL;
ALTER TABLE rooms ADD COLUMN IF NOT EXISTS series_approval_at TIMESTAMPTZ NULL;
ALTER TABLE rooms ADD COLUMN IF NOT EXISTS series_approval_by UUID NULL REFERENCES users(id) ON DELETE SET NULL;

DO $$
BEGIN
    IF NOT EXISTS (
        SELECT 1 FROM pg_constraint WHERE conname = 'rooms_series_approval_check'
    ) THEN
        ALTER TABLE rooms ADD CONSTRAINT rooms_series_approval_check
            CHECK (series_approval IN ('pending', 'approved', 'returned'));
    END IF;
END
$$;

CREATE INDEX IF NOT EXISTS rooms_series_approval_waiting_idx
    ON rooms (course_id) WHERE series_approval IN ('pending', 'returned');
