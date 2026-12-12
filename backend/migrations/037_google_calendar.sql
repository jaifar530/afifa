-- SPDX-License-Identifier: AGPL-3.0-or-later
-- AF-009 Phases 2 and 3: Google Calendar sync (the teacher organises, approved
-- students are guests) and Google Meet as a session venue.
-- Idempotent (IF NOT EXISTS): deploy.sh rollback forgets the migration record but
-- keeps the tables and columns, so a later deploy can apply this file again.

-- One row per user who connected Google Calendar. The refresh token is
-- encrypted with AES-256-GCM (nonce || ciphertext || tag) using GOOGLE_TOKEN_KEY.
CREATE TABLE IF NOT EXISTS google_credentials (
    user_id                UUID PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
    google_sub             TEXT,
    google_email           TEXT,
    refresh_token_enc      BYTEA NOT NULL,
    key_version            SMALLINT NOT NULL DEFAULT 1,
    scopes                 TEXT NOT NULL,
    connected_at           TIMESTAMPTZ NOT NULL DEFAULT now(),
    last_refresh_at        TIMESTAMPTZ,
    last_error             TEXT,
    status                 TEXT NOT NULL DEFAULT 'active'
                           CHECK (status IN ('active', 'revoked', 'error')),
    paused_until           TIMESTAMPTZ,
    last_quota_exceeded_at TIMESTAMPTZ
);

-- Lifetime list of users who ever granted the calendar scope (the unverified
-- app limit counts users for the app's whole life). No FK on purpose.
CREATE TABLE IF NOT EXISTS google_calendar_grants (
    user_id          UUID PRIMARY KEY,
    first_granted_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

ALTER TABLE rooms ADD COLUMN IF NOT EXISTS venue TEXT NOT NULL DEFAULT 'livekit'
    CHECK (venue IN ('livekit', 'google_meet'));
ALTER TABLE rooms ALTER COLUMN timezone SET DEFAULT 'Asia/Muscat';

-- NULL = use the room's venue.
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS venue TEXT CHECK (venue IN ('livekit', 'google_meet'));
-- Written only by the calendar worker.
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS meet_url TEXT;

-- One row per Google event Afifa owns in a teacher's primary calendar.
-- unit_key: session:<id> | group:<recurrence_group_id> | sched:<room>:<start_min>:<duration>
CREATE TABLE IF NOT EXISTS google_event_links (
    id                  UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    organizer_id        UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    room_id             UUID NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    unit_key            TEXT NOT NULL,
    parent_key          TEXT,
    session_id          UUID REFERENCES sessions(id) ON DELETE SET NULL,
    recurrence_group_id UUID,
    schedule_id         UUID REFERENCES schedules(id) ON DELETE SET NULL,
    google_event_id     TEXT NOT NULL,
    series_start        TIMESTAMPTZ,
    series_until        TIMESTAMPTZ,
    instance_map        JSONB NOT NULL DEFAULT '{}'::jsonb,
    venue               TEXT NOT NULL DEFAULT 'livekit',
    meet_url            TEXT,
    meet_status         TEXT,
    meet_polls          INT NOT NULL DEFAULT 0,
    content_hash        TEXT,
    attendees_hash      TEXT,
    -- Guest list last written to Google, so the worker knows who is added and
    -- who is removed (AF-013: removals of users who turned invites off are sent
    -- with sendUpdates=none, every other change with all).
    attendee_emails     TEXT[],
    attendee_responses  JSONB,
    etag                TEXT,
    synced_at           TIMESTAMPTZ,
    created_at          TIMESTAMPTZ NOT NULL DEFAULT now(),
    UNIQUE (organizer_id, google_event_id),
    UNIQUE (organizer_id, unit_key)
);
CREATE INDEX IF NOT EXISTS idx_google_event_links_room ON google_event_links (room_id);
-- For a table created by an earlier version of this file.
ALTER TABLE google_event_links ADD COLUMN IF NOT EXISTS attendee_emails TEXT[];

-- Outbox. Every Google Calendar write goes through it; HTTP handlers never call
-- the Calendar API. Jobs name a target (a room, a teacher) and the worker brings
-- Google in line with the database.
CREATE TABLE IF NOT EXISTS calendar_sync_jobs (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    kind         TEXT NOT NULL,
    organizer_id UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    payload      JSONB NOT NULL,
    dedupe_key   TEXT,
    status       TEXT NOT NULL DEFAULT 'queued'
                 CHECK (status IN ('queued', 'running', 'done', 'failed', 'skipped')),
    attempts     INT NOT NULL DEFAULT 0,
    last_error   TEXT,
    run_after    TIMESTAMPTZ NOT NULL DEFAULT now(),
    locked_at    TIMESTAMPTZ,
    finished_at  TIMESTAMPTZ,
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS idx_calendar_sync_jobs_due ON calendar_sync_jobs (run_after) WHERE status = 'queued';
CREATE UNIQUE INDEX IF NOT EXISTS idx_calendar_sync_jobs_dedupe ON calendar_sync_jobs (dedupe_key)
    WHERE status = 'queued' AND dedupe_key IS NOT NULL;
CREATE INDEX IF NOT EXISTS idx_calendar_sync_jobs_organizer ON calendar_sync_jobs (organizer_id, created_at);

-- Refresh tokens waiting to be revoked at Google after a disconnect or an
-- account deletion. No FK: the user row may already be gone.
CREATE TABLE IF NOT EXISTS google_token_revocations (
    id                UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id           UUID,
    refresh_token_enc BYTEA NOT NULL,
    key_version       SMALLINT NOT NULL DEFAULT 1,
    attempts          INT NOT NULL DEFAULT 0,
    last_error        TEXT,
    run_after         TIMESTAMPTZ NOT NULL DEFAULT now(),
    created_at        TIMESTAMPTZ NOT NULL DEFAULT now()
);

ALTER TABLE session_attendance ADD COLUMN IF NOT EXISTS join_clicks INT NOT NULL DEFAULT 0;
-- livekit | meet_click | teacher | google_meet_api
ALTER TABLE session_attendance ADD COLUMN IF NOT EXISTS attendance_source TEXT;
