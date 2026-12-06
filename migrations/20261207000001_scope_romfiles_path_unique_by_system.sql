-- no-transaction
PRAGMA foreign_keys = OFF;

BEGIN TRANSACTION;

CREATE TABLE romfiles_new (
    id INTEGER NOT NULL PRIMARY KEY,
    path VARCHAR NOT NULL,
    size BIGINT NOT NULL DEFAULT 0,
    parent_id INTEGER REFERENCES romfiles(id) ON DELETE SET NULL,
    romfile_type INTEGER NOT NULL DEFAULT 0,
    system_id INTEGER REFERENCES systems(id) ON DELETE SET NULL
);

INSERT INTO romfiles_new (id, path, size, parent_id, romfile_type, system_id)
SELECT id, path, size, parent_id, romfile_type, system_id FROM romfiles;

DROP TABLE romfiles;

ALTER TABLE romfiles_new RENAME TO romfiles;

CREATE INDEX IF NOT EXISTS romfiles_path ON romfiles (path);
CREATE INDEX IF NOT EXISTS romfiles_system_id ON romfiles (system_id);
CREATE UNIQUE INDEX romfiles_path_global_unique ON romfiles (path) WHERE system_id IS NULL;
CREATE UNIQUE INDEX romfiles_path_system_unique ON romfiles (path, system_id) WHERE system_id IS NOT NULL;

COMMIT;

PRAGMA foreign_keys = ON;
