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

-- AF-024 fix pass 1 (finding 2): limits on mail a user can make the platform
-- send.
--
-- seat_changes: one row per seat change a student makes herself (subscribe,
-- switch, leave). At most 6 a day (Asia/Muscat) per student; the row of a
-- refused request is not written. Rows older than a few days are of no use.
--
-- mail_throttle: the last time a throttled e-mail went to someone, by key:
--   seat_mail:<student>               her seat confirmation (one an hour)
--   place_mail:<series>:<student>     a place change of one series (one an hour)
-- Taken with one INSERT ... ON CONFLICT DO UPDATE ... WHERE last_at <= now - 1h,
-- so two requests at once send one mail.
-- Idempotent (IF NOT EXISTS).
CREATE TABLE IF NOT EXISTS seat_changes (
    id          UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    student_id  UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    kind        TEXT NOT NULL CHECK (kind IN ('subscribe', 'switch', 'leave')),
    room_id     UUID NULL,
    created_at  TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX IF NOT EXISTS seat_changes_student_idx ON seat_changes (student_id, created_at);

CREATE TABLE IF NOT EXISTS mail_throttle (
    throttle_key  TEXT PRIMARY KEY,
    last_at       TIMESTAMPTZ NOT NULL
);
