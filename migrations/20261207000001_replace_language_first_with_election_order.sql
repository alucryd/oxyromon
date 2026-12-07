-- ELECTION_ORDER replaces LANGUAGE_FIRST, ordering the criteria of the 1G1R
-- election, and the language settings are renamed to match the REGIONS_ALL /
-- REGIONS_ONE pair: LANGUAGES_ALL filters, LANGUAGES_ONE orders the ranking.
UPDATE settings SET key = 'LANGUAGES_ALL' WHERE key = 'LANGUAGES';
UPDATE settings SET key = 'LANGUAGES_ONE' WHERE key = 'PREFERRED_LANGUAGES';
-- A language-first election becomes language|region, its opposite region:
-- each LANGUAGE_FIRST row becomes an ELECTION_ORDER row at its own scope, so
-- a per-system opt-out of a global language-first keeps ruling its system.
UPDATE settings SET key = 'ELECTION_ORDER', value = 'language|region' WHERE key = 'LANGUAGE_FIRST' AND value = 'true';
UPDATE settings SET key = 'ELECTION_ORDER', value = 'region' WHERE key = 'LANGUAGE_FIRST';
-- The global default: today's behaviour, region above everything.
INSERT OR IGNORE INTO settings ("key", value) VALUES('ELECTION_ORDER', 'region');
