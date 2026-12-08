-- Per-release facts the DAT names don't carry, as the oxyromon-metadata
-- repository ships them and `import-metadata` reads them. Releases are keyed
-- by ROM SHA1, which DAT renames leave alone; `video_standard` marks the
-- systems where refresh rate matters, for the refresh-rate criterion.
CREATE TABLE IF NOT EXISTS annotations (
    id INTEGER NOT NULL PRIMARY KEY,
    name VARCHAR NOT NULL,
    version VARCHAR NOT NULL,
    system_id INTEGER NOT NULL UNIQUE,
    video_standard BOOLEAN NOT NULL DEFAULT 0,
    FOREIGN KEY (system_id) REFERENCES systems(id) ON DELETE CASCADE
);

CREATE TABLE IF NOT EXISTS annotation_releases (
    id INTEGER NOT NULL PRIMARY KEY,
    sha1 VARCHAR NOT NULL,
    name VARCHAR NOT NULL,
    languages VARCHAR NOT NULL,
    refresh_rate VARCHAR,
    annotation_id INTEGER NOT NULL,
    FOREIGN KEY (annotation_id) REFERENCES annotations(id) ON DELETE CASCADE
);

CREATE INDEX IF NOT EXISTS annotation_releases_sha1 ON annotation_releases (sha1);
CREATE INDEX IF NOT EXISTS annotation_releases_annotation_id ON annotation_releases (annotation_id);
