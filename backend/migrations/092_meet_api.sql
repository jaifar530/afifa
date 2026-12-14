-- SPDX-License-Identifier: AGPL-3.0-or-later
-- AF-035: Google Meet rooms made by Afifa through the Meet REST API, the
-- lifetime list of Google grants, and the columns the attendance read from
-- Google needs (plan 5.3, build notes 1.1). Idempotent (IF NOT EXISTS and
-- ON CONFLICT): deploy.sh rollback forgets the migration record but keeps the
-- tables and columns, so a later deploy can apply this file again.

-- Where the stored Meet link came from: pasted by a person (AF-030) or made
-- by Afifa in the أميرة's Google account.
ALTER TABLE rooms    ADD COLUMN IF NOT EXISTS meet_link_source TEXT NOT NULL DEFAULT 'pasted'
                     CHECK (meet_link_source IN ('pasted','google'));
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS meet_link_source TEXT
                     CHECK (meet_link_source IN ('pasted','google'));

CREATE TABLE IF NOT EXISTS meet_spaces (
    id           UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    owner_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,   -- the أميرة whose Google account owns it
    room_id      UUID NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    session_id   UUID REFERENCES sessions(id) ON DELETE CASCADE,         -- NULL = the سلسلة's room
    space_name   TEXT NOT NULL UNIQUE,                                   -- 'spaces/…', the permanent key
    meeting_uri  TEXT NOT NULL,                                          -- copied into meet_link
    access_type  TEXT NOT NULL,                                          -- as Google last reported it
    state        TEXT NOT NULL DEFAULT 'active' CHECK (state IN ('active','retired','lost','unmanaged')),
    created_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    checked_at   TIMESTAMPTZ,
    retired_at   TIMESTAMPTZ,
    last_error   TEXT,
    rest_closed  BOOLEAN NOT NULL DEFAULT true                           -- false: Google refused the closing patch (5.4)
);
-- one row per user for ever: Google's 100-user limit does not give a place back (5.7)
CREATE TABLE IF NOT EXISTS google_grants (
    user_id          UUID PRIMARY KEY,                -- no foreign key: the row outlives the account
    first_granted_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    first_scope      TEXT NOT NULL
);
CREATE UNIQUE INDEX IF NOT EXISTS meet_spaces_one_active_room
    ON meet_spaces (room_id) WHERE state = 'active' AND session_id IS NULL;
CREATE UNIQUE INDEX IF NOT EXISTS meet_spaces_one_active_session
    ON meet_spaces (session_id) WHERE state = 'active' AND session_id IS NOT NULL;

-- Everyone who holds a Google grant today took a place of Google's 100 (the
-- calendar permission was the only one asked so far). The calendar's own
-- lifetime list (AF-009) also holds those who disconnected since: they keep
-- their place too.
INSERT INTO google_grants (user_id, first_granted_at, first_scope)
SELECT c.user_id, COALESCE(g.first_granted_at, c.connected_at),
       'https://www.googleapis.com/auth/calendar.events.owned'
FROM google_credentials c
LEFT JOIN google_calendar_grants g ON g.user_id = c.user_id
ON CONFLICT (user_id) DO NOTHING;
INSERT INTO google_grants (user_id, first_granted_at, first_scope)
SELECT g.user_id, g.first_granted_at, 'https://www.googleapis.com/auth/calendar.events.owned'
FROM google_calendar_grants g
ON CONFLICT (user_id) DO NOTHING;

-- the حلقة: her start, how its sheet was confirmed, and the state of the reading from Google (5.9)
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS started_at TIMESTAMPTZ;
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS attendance_confirmed_how TEXT
    CHECK (attendance_confirmed_how IN ('teacher','auto_matched','auto_closed'));
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS meet_attendance_state TEXT
    CHECK (meet_attendance_state IN ('pending','read','none'));
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS meet_attendance_read_at TIMESTAMPTZ;
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS meet_records_expire_at TIMESTAMPTZ;
-- when the reader runs next for this حلقة, and how many times it has run
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS meet_attendance_next_at TIMESTAMPTZ;
ALTER TABLE sessions ADD COLUMN IF NOT EXISTS meet_attendance_tries SMALLINT NOT NULL DEFAULT 0;
ALTER TABLE session_attendance ADD COLUMN IF NOT EXISTS present_seconds INTEGER;
ALTER TABLE session_attendance ADD COLUMN IF NOT EXISTS matched_by TEXT
    CHECK (matched_by IN ('google_id','remembered','teacher'));
ALTER TABLE session_attendance ADD COLUMN IF NOT EXISTS meet_first_joined_at TIMESTAMPTZ;
ALTER TABLE session_attendance ADD COLUMN IF NOT EXISTS meet_last_left_at TIMESTAMPTZ;
ALTER TABLE courses ADD COLUMN IF NOT EXISTS meet_min_presence_percent SMALLINT NOT NULL DEFAULT 50
    CHECK (meet_min_presence_percent BETWEEN 0 AND 100);

-- everyone Google reported for a حلقة; rows of people who are not Afifa users are deleted after 30 days
CREATE TABLE IF NOT EXISTS meet_participants (
    id                UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    session_id        UUID NOT NULL REFERENCES sessions(id) ON DELETE CASCADE,
    conference_record TEXT NOT NULL,                 -- 'conferenceRecords/…'
    participant       TEXT NOT NULL,                 -- Google's name of the participant
    kind              TEXT NOT NULL CHECK (kind IN ('signed_in','anonymous','phone')),
    google_user_id    TEXT,                          -- the part after 'users/', kept and compared as TEXT
    display_name      TEXT,
    first_joined_at   TIMESTAMPTZ,
    last_left_at      TIMESTAMPTZ,
    present_seconds   INTEGER,
    intervals         JSONB,                         -- her sessions, cut to the window
    matched_user_id   UUID REFERENCES users(id) ON DELETE SET NULL,
    matched_as        TEXT CHECK (matched_as IN ('student','teacher','staff','other_user')),
    matched_by        TEXT CHECK (matched_by IN ('google_id','remembered','teacher')),
    resolution        TEXT CHECK (resolution IN ('assigned','not_registered')),
    resolved_by       UUID REFERENCES users(id) ON DELETE SET NULL,
    resolved_at       TIMESTAMPTZ,
    UNIQUE (conference_record, participant)
);
CREATE INDEX IF NOT EXISTS meet_participants_session_idx ON meet_participants (session_id);

-- a Google account the أميرة assigned to a student (or marked as her own), remembered for that سلسلة
CREATE TABLE IF NOT EXISTS meet_identities (
    room_id        UUID NOT NULL REFERENCES rooms(id) ON DELETE CASCADE,
    google_user_id TEXT NOT NULL,
    user_id        UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    known_as       TEXT NOT NULL DEFAULT 'student' CHECK (known_as IN ('student','teacher')),
    confirmed_by   UUID REFERENCES users(id) ON DELETE SET NULL,
    confirmed_at   TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (room_id, google_user_id)
);
