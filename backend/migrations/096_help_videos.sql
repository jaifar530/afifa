-- AF-042: the help videos catalogue («فيديوهات الشرح»), which screens each
-- video explains, and who watched what.
-- The catalogue is data (edited in the admin, imported once), never a file in
-- the repository. The videos are served from our own server (provider
-- 'self'): file_key names the files <key>.mp4 and <key>.vtt (Arabic
-- subtitles) under HELP_VIDEOS_DIR, kept outside git.
-- audience is a rank (public < student < teacher < supervisor < staff); a
-- user sees every published row at or below her role's rank.
-- A published row must have a file key. Screen keys are the website's list
-- (data/helpScreens.ts); only their shape is checked here, so a key a later
-- release removes stays readable as an orphan.
-- Idempotent (IF NOT EXISTS), like 047, so a rollback and redeploy can apply it again.
CREATE TABLE IF NOT EXISTS help_videos (
    id                UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    code              TEXT NOT NULL UNIQUE CHECK (code ~ '^[A-Z]{1,3}[0-9]{2,3}$'),
    audience          TEXT NOT NULL CHECK (audience IN ('public', 'student', 'teacher', 'supervisor', 'staff')),
    group_key         TEXT NOT NULL CHECK (group_key ~ '^[a-z][a-z0-9-]{0,31}$'),
    sort_order        INTEGER NOT NULL DEFAULT 0,
    start_here        BOOLEAN NOT NULL DEFAULT FALSE,
    title_ar          TEXT NOT NULL,
    title_en          TEXT NULL,
    summary_ar        TEXT NULL,
    summary_en        TEXT NULL,
    keywords          TEXT NOT NULL DEFAULT '',
    provider          TEXT NOT NULL DEFAULT 'self' CHECK (provider IN ('self')),
    file_key          TEXT NULL CHECK (file_key ~ '^[A-Z]{1,3}/[A-Za-z0-9][A-Za-z0-9_-]{0,119}$'),
    orientation       TEXT NOT NULL DEFAULT 'landscape' CHECK (orientation IN ('landscape', 'portrait')),
    duration_seconds  INTEGER NOT NULL CHECK (duration_seconds > 0),
    status            TEXT NOT NULL DEFAULT 'hidden' CHECK (status IN ('published', 'hidden')),
    staff_note        TEXT NULL,
    created_at        TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at        TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_by        UUID NULL REFERENCES users(id) ON DELETE SET NULL,
    CONSTRAINT help_videos_published_has_file CHECK (status <> 'published' OR file_key IS NOT NULL)
);

CREATE TABLE IF NOT EXISTS help_video_screens (
    video_id       UUID NOT NULL REFERENCES help_videos(id) ON DELETE CASCADE,
    screen_key     TEXT NOT NULL CHECK (screen_key ~ '^[a-z0-9-]+(#[a-z0-9-]+)?$'),
    start_seconds  INTEGER NOT NULL DEFAULT 0 CHECK (start_seconds >= 0),
    sort_order     INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (video_id, screen_key)
);

CREATE INDEX IF NOT EXISTS help_video_screens_key_idx ON help_video_screens (screen_key);

CREATE TABLE IF NOT EXISTS help_video_views (
    user_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    video_id    UUID NOT NULL REFERENCES help_videos(id) ON DELETE CASCADE,
    watched_at  TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    PRIMARY KEY (user_id, video_id)
);

CREATE INDEX IF NOT EXISTS help_video_views_video_idx ON help_video_views (video_id);
