-- SPDX-License-Identifier: AGPL-3.0-or-later
-- AF-035 phase B3 (build notes 1.1 "093_… and up", 1.4, 1.6): the attendance
-- reading from Google Meet.
--
-- 1. `sessions.meet_attendance_state` (092) allowed 'pending' | 'read' |
--    'none', while the contract (the sheet's `meet.state`) and phase B2 (an
--    early end on its page) use 'waiting' for "not read yet". Both are
--    accepted: the reader treats NULL, 'pending' and 'waiting' alike.
-- 2. `sessions.meet_unregistered_count`: how many participants who were not
--    Afifa users were recorded as «غير مسجّلة» for the حلقة. Their
--    `meet_participants` rows are deleted 30 days after the حلقة (plan
--    5.9.10); the count stays on the sheet («غير مسجّلات: n»).
-- 3. A participant row is keyed by the حلقة too: one meeting in a series'
--    room can overlap the windows of two حلقات close together (the window
--    runs 15 minutes before to 30 minutes after), and each keeps its own
--    times, cut to its own window.
--
-- Idempotent: the check is dropped and added again; IF EXISTS / IF NOT EXISTS.
ALTER TABLE sessions DROP CONSTRAINT IF EXISTS sessions_meet_attendance_state_check;
ALTER TABLE sessions ADD CONSTRAINT sessions_meet_attendance_state_check
    CHECK (meet_attendance_state IN ('pending', 'waiting', 'read', 'none'));
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS meet_unregistered_count INTEGER NOT NULL DEFAULT 0;
ALTER TABLE meet_participants DROP CONSTRAINT IF EXISTS meet_participants_conference_record_participant_key;
CREATE UNIQUE INDEX IF NOT EXISTS meet_participants_session_record_participant
    ON meet_participants (session_id, conference_record, participant);
