-- ROM names read from a DAT have `/` for separators, where a Windows tool's
-- DAT wrote `\`, such as No-Intro's NoNpDrm one
UPDATE roms SET name = REPLACE(name, '\', '/') WHERE INSTR(name, '\') > 0;
