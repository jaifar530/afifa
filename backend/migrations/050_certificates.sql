-- AF-018: certificates (plan section 8.1). Four new tables, no change to an
-- existing one. Images live in the database (BYTEA) so the daily dump backs
-- them up; certificate files are rendered on demand from each certificate's
-- snapshot and never stored. Text columns with CHECK instead of enum types.
-- Number 050 leaves a gap for other work; renumber at merge time if needed.
-- Re-runnable (IF NOT EXISTS), like 038 to 043.

CREATE TABLE IF NOT EXISTS certificate_assets (
    id            UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    sha256        TEXT NOT NULL UNIQUE,
    mime          TEXT NOT NULL CHECK (mime IN ('image/png', 'image/jpeg')),
    width_px      INT  NOT NULL CHECK (width_px BETWEEN 1 AND 6000),
    height_px     INT  NOT NULL CHECK (height_px BETWEEN 1 AND 6000),
    byte_size     INT  NOT NULL CHECK (byte_size > 0),
    data          BYTEA NOT NULL,
    original_name TEXT,
    created_by    UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at    TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS certificate_templates (
    id                 UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name               TEXT NOT NULL,
    kind               TEXT NOT NULL CHECK (kind IN ('completion', 'memorization', 'attendance', 'appreciation')),
    status             TEXT NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'published', 'archived')),
    teachers_can_issue BOOLEAN NOT NULL DEFAULT false,
    doc                JSONB NOT NULL,
    version            INT  NOT NULL DEFAULT 1,
    created_by         UUID REFERENCES users(id) ON DELETE SET NULL,
    created_at         TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at         TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE IF NOT EXISTS certificates (
    id             UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    -- 'AF' + 10 Crockford base32 characters, upper case, no hyphens.
    serial         TEXT NOT NULL UNIQUE,
    template_id    UUID REFERENCES certificate_templates(id) ON DELETE SET NULL,
    student_id     UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    room_id        UUID REFERENCES rooms(id) ON DELETE SET NULL,
    issued_by      UUID REFERENCES users(id) ON DELETE SET NULL,
    kind           TEXT NOT NULL CHECK (kind IN ('completion', 'memorization', 'attendance', 'appreciation')),
    printed_name   TEXT NOT NULL,
    achievement    TEXT,
    grade          TEXT,
    issued_on      DATE NOT NULL,
    hijri_year     INT NOT NULL CHECK (hijri_year BETWEEN 1400 AND 1600),
    hijri_month    INT NOT NULL CHECK (hijri_month BETWEEN 1 AND 12),
    hijri_day      INT NOT NULL CHECK (hijri_day BETWEEN 1 AND 30),
    -- {"doc": template document, "values": {placeholder: value}, "template_name": text}
    snapshot       JSONB NOT NULL,
    render_version INT NOT NULL DEFAULT 1,
    status         TEXT NOT NULL DEFAULT 'issued' CHECK (status IN ('issued', 'revoked', 'replaced')),
    revoked_at     TIMESTAMPTZ,
    revoked_by     UUID REFERENCES users(id) ON DELETE SET NULL,
    revoke_reason  TEXT,
    replaced_by    UUID REFERENCES certificates(id) ON DELETE SET NULL,
    -- The student opened "my certificates" after it was issued.
    seen_at        TIMESTAMPTZ,
    created_at     TIMESTAMPTZ NOT NULL DEFAULT now()
);
CREATE INDEX IF NOT EXISTS certificates_student_idx ON certificates (student_id, created_at DESC);
CREATE INDEX IF NOT EXISTS certificates_room_idx ON certificates (room_id);
CREATE INDEX IF NOT EXISTS certificates_template_idx ON certificates (template_id);
CREATE INDEX IF NOT EXISTS certificates_issued_by_idx ON certificates (issued_by);

-- Which template or certificate uses which asset, so an asset in use cannot
-- be deleted. Rewritten when a template is saved, written once per issued
-- certificate.
CREATE TABLE IF NOT EXISTS certificate_asset_refs (
    asset_id       UUID NOT NULL REFERENCES certificate_assets(id) ON DELETE RESTRICT,
    template_id    UUID REFERENCES certificate_templates(id) ON DELETE CASCADE,
    certificate_id UUID REFERENCES certificates(id) ON DELETE CASCADE,
    CHECK ((template_id IS NULL) <> (certificate_id IS NULL))
);
CREATE INDEX IF NOT EXISTS certificate_asset_refs_asset_idx ON certificate_asset_refs (asset_id);
CREATE INDEX IF NOT EXISTS certificate_asset_refs_template_idx ON certificate_asset_refs (template_id);
CREATE INDEX IF NOT EXISTS certificate_asset_refs_certificate_idx ON certificate_asset_refs (certificate_id);
