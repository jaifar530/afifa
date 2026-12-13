-- AF-024 phase B: two role switches next to AF-019's `role.*` keys, shown on
-- the admin's role-permissions page.
-- role.teacher_change_series_time (off): the أميرة may ask to move a whole
--   series (used by the change-request phase).
-- role.teacher_change_place (on): the أميرة changes the place of one حلقة or
--   of all future ones without approval.
-- The code has the same defaults (a missing row means the default), so the
-- rows only make the defaults visible in the table.
-- Idempotent (ON CONFLICT DO NOTHING): a value the admin already set stays.
INSERT INTO app_settings (key, value)
VALUES ('role.teacher_change_series_time', 'false'::jsonb),
       ('role.teacher_change_place', 'true'::jsonb)
ON CONFLICT (key) DO NOTHING;
