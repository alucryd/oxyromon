# import-roms

Hashes files and directories and moves those that match the database into their system's directory.
A plain file, or a zip or 7z, whose name is not valid UTF-8 does not stop the import: it is still matched by its hash and moved to the name in the DAT. A path that cannot be stored as text is skipped with a warning.
The system is usually detected, but you can narrow the search with `-s`, by a case-insensitive partial name.
`-s` is also needed to match headered ROMs, for the Nintendo Entertainment System (Headerless), Famicom Disk System, Atari 7800 and Atari Lynx.

Files are moved as they are, except archives holding several games, which are extracted.
When the system has a `PREFER_FORMAT`, imported ROMs are then converted to it, unless you pass `--as-is`.
Files needing a choice, such as JB folders or ambiguous matches, prompt by default, and `-u` skips them or picks the first match instead.

Consoles accept every No-Intro and Redump format, 7Z, ZIP, CHD, CIA, CSO, NSZ, ORE, RVZ, WUX, ZSO, [JB folders](../ps3.md), [Wii U title folders](../wii-u.md#updates-and-dlc) and GDI folders.
A GDI folder, one holding a single `.gdi` sheet and no subfolder, archive or CHD, is imported as a unit when its sheet matches a game: its files are matched within that game only, so that tracks and companion files such as `IP.BIN` that several games share go to it, and its other files are imported one by one. When the sheet matches no game, or its track names cannot be read, all its files are imported one by one.
When the game already has the sheet, the files it still lacks are added to it, those it already has are left where they are, even with `-t` or `-d`, and any others are imported one by one.
Added files go to the game's folder: when the files it already has are elsewhere, run [`sort-roms`](sort-roms.md) to bring them together before converting the game to CHD.
A GDI set's file that the game still lacks, but whose place in the game's folder another file already has, is left where it is with a warning, even with `-t` or `-d`, whether its folder is imported as a unit or its files one by one; when an archive is extracted, such a file is skipped with the same warning, unless the one in its place has the same bytes, which is then taken for the game's.
A GD-ROM CHD is taken for a GDI set only when its game lists a `.gdi`.
When the sheet matches several games and none is chosen, the folder is left as it is, even with `-t` or `-d`; this includes several games that already have the sheet, if more than one of them still lacks files.
A Wii U title folder's files are committed one at a time, as each is moved: when one fails, the files moved before it keep their new paths and count towards their game's completion, and importing the folder again picks up the rest.
Arcade systems accept uncompressed files, ZIP and [CHD](../arcade.md#importing-roms).
With `--in-place` (requires `-s` matching a single Split or Merged arcade system), existing merged arcade ZIPs already stored beneath the system's or global `ROM_DIRECTORY` are stream-verified and registered where they sit instead of being extracted to split; once adopted they behave as ordinary managed files for `sort-roms` and `rebuild-roms`. Pass `--force` with `--in-place` to re-verify an already-registered archive and refresh its ROM links. See [Arcade](../arcade.md#adopting-merged-sets-in-place).
A PS3 system update is imported as [PlayStation 3](../ps3.md#rebuilding-the-redump-iso) describes.

```text
{{#include help/import-roms.txt}}
```
