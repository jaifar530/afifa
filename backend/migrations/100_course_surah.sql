-- AF-049 (plan 6.2): the مقرر is one سورة. `courses.surah` is the number of
-- that سورة (1..114); NULL for a مقرر made by name only (older rows, or the
-- API without a سورة), which stays valid. `name_ar` stays NOT NULL: with a
-- سورة and no name the server writes «سورة <name>».
--
-- Nothing to fill; no index. The one-مقرر-a-year rule depends on the setting
-- `courses.parallel` and is checked by the server under the courses' lock,
-- not here.
--
-- New file only; re-runnable (IF NOT EXISTS, guarded constraint).

ALTER TABLE courses ADD COLUMN IF NOT EXISTS surah SMALLINT NULL;

DO $$
BEGIN
    IF NOT EXISTS (SELECT 1 FROM pg_constraint WHERE conname = 'courses_surah_check') THEN
        ALTER TABLE courses ADD CONSTRAINT courses_surah_check CHECK (surah BETWEEN 1 AND 114);
    END IF;
END
$$;
