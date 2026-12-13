-- AF-024 phase C: a seat taken by a switch (study D16) is recorded as such.
--
-- enrollments.enrolled_via gains 'series_switch': the student moved herself to
-- another series of the same course inside the registration window. Her own
-- first subscription stays 'self_join' (or 'share_link'), a staff add or move
-- stays 'teacher_added'.
-- Idempotent: the CHECK is dropped and added again with the full list.

ALTER TABLE enrollments DROP CONSTRAINT IF EXISTS enrollments_enrolled_via_check;
ALTER TABLE enrollments ADD CONSTRAINT enrollments_enrolled_via_check
    CHECK (enrolled_via IN ('unknown', 'teacher_added', 'self_join', 'share_link', 'series_switch'));
