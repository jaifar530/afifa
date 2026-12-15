-- SPDX-License-Identifier: AGPL-3.0-or-later
-- AF-035 fix pass 1 (review 3): the Meet attendance reader backs off after
-- Google refused or was slow (or Afifa's own per-user limiter said no):
-- 5, 10, 20, 40 minutes ... at most 2 hours between tries, kept in
-- `sessions.meet_attendance_next_at`. This column counts the failed tries in
-- a row (a try that got further than the one before counts as the first);
-- a reading that finds a meeting, or none, sets it back to 0.
--
-- Idempotent: IF NOT EXISTS.
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS meet_attendance_failures SMALLINT NOT NULL DEFAULT 0;
