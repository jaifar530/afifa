-- AF-024 phase D: claims of the reminder stages (build note B6), and the
-- switch that lets a مشرفة take attendance for her أميرات (D34).
--
-- Every stage claims its row first (INSERT ... ON CONFLICT DO NOTHING on
-- claim_key) and only then queues the e-mail, in the same transaction, so a
-- job that runs twice (or the scheduler tick and `run-jobs` at once) sends
-- once. Keys (one table, so a stage is once per حلقة whoever receives it):
--   title:<session>:<days before>        a title stage of an untitled حلقة
--   title_digest:<أميرة>:<date>          her one title e-mail of the day
--   course_reminder:<session>:<student>  the one reminder of a course حلقة
--   attendance_teacher:<session>         the one attendance e-mail to the أميرة
--   attendance_notice:<session>          the حلقة was reported to the مشرفة
--   attendance_notice_digest:<user>:<date>  her one notice e-mail of the day
--   title_app:<session>:<days before>    the same stage, in the in-app list
-- notification_id: the queued e-mail, so confirming attendance can drop a
-- reminder that is still waiting in the queue. Fix pass 1 (finding 1): when
-- the worker drops a queued e-mail (the daily budget), the claims linked to
-- it are deleted, so a later run can claim that stage again; the sheet shows
-- "sent" only when the linked e-mail was sent.
-- Idempotent (IF NOT EXISTS, ON CONFLICT DO NOTHING).
CREATE TABLE IF NOT EXISTS reminder_claims (
    claim_key        TEXT PRIMARY KEY,
    kind             TEXT NOT NULL,
    session_id       UUID NULL REFERENCES sessions(id) ON DELETE CASCADE,
    user_id          UUID NULL REFERENCES users(id) ON DELETE CASCADE,
    for_date         DATE NULL,
    notification_id  UUID NULL REFERENCES notifications(id) ON DELETE SET NULL,
    created_at       TIMESTAMPTZ NOT NULL DEFAULT NOW()
);
CREATE INDEX IF NOT EXISTS reminder_claims_session_idx ON reminder_claims (session_id, kind)
    WHERE session_id IS NOT NULL;

-- On by default (study D34, question 19); shown on the role-permissions page.
INSERT INTO app_settings (key, value)
VALUES ('role.supervisor_edit_attendance', 'true'::jsonb)
ON CONFLICT (key) DO NOTHING;
