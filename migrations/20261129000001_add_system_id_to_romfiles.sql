ALTER TABLE romfiles ADD COLUMN system_id INTEGER REFERENCES systems(id) ON DELETE SET NULL;

CREATE INDEX IF NOT EXISTS romfiles_system_id ON romfiles (system_id);

UPDATE romfiles
SET system_id = (
    SELECT MIN(games.system_id)
    FROM roms
    JOIN games ON games.id = roms.game_id
    WHERE roms.romfile_id = romfiles.id
)
WHERE system_id IS NULL;

UPDATE romfiles
SET system_id = (
    SELECT MIN(games.system_id)
    FROM games
    WHERE games.playlist_id = romfiles.id
)
WHERE system_id IS NULL;

UPDATE romfiles
SET system_id = (
    SELECT MIN(games.system_id)
    FROM patches
    JOIN roms ON roms.id = patches.rom_id
    JOIN games ON games.id = roms.game_id
    WHERE patches.romfile_id = romfiles.id
)
WHERE system_id IS NULL;

UPDATE romfiles
SET system_id = (
    SELECT parent.system_id
    FROM romfiles AS parent
    WHERE parent.id = romfiles.parent_id
)
WHERE system_id IS NULL AND parent_id IS NOT NULL;
