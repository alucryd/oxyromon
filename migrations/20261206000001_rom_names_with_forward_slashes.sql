-- ROM names read from a DAT have `/` for separators, where a Windows tool's
-- DAT wrote `\`, such as No-Intro's NoNpDrm one; a game already holding the
-- name with `/` keeps both rather than fail the UNIQUE (name, game_id)
UPDATE roms SET name = REPLACE(name, '\', '/')
WHERE INSTR(name, '\') > 0
AND NOT EXISTS (
    SELECT 1 FROM roms other
    WHERE other.game_id = roms.game_id
    AND other.name = REPLACE(roms.name, '\', '/')
);
