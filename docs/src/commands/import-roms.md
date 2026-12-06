# import-roms

Hashes files and directories and moves those that match the database into their system's directory.
The system is usually detected, but you can narrow the search with `-s`, by a case-insensitive partial name.
`-s` is also needed to match headered ROMs, for the Nintendo Entertainment System (Headerless), Famicom Disk System, Atari 7800 and Atari Lynx.

Files are moved as they are, except archives holding several games, which are extracted.
When the system has a `PREFER_FORMAT`, imported ROMs are then converted to it, unless you pass `--as-is`.
Files needing a choice, such as JB folders or ambiguous matches, prompt by default, and `-u` skips them or picks the first match instead.

Consoles accept every No-Intro and Redump format, 7Z, ZIP, CHD, CIA, CSO, NSZ, ORE, RVZ, WUX, ZSO, [JB folders](../ps3.md) and [Wii U title folders](../wii-u.md#updates-and-dlc).
Arcade systems accept uncompressed files, ZIP and CHD.
With `--in-place` (requires `-s` matching a single Split or Merged arcade system), existing merged arcade ZIPs already stored beneath the system's or global `ROM_DIRECTORY` are verified and registered where they sit — without moving, renaming, rewriting, extracting, or deleting anything, even on a read-only library. Pass `--force` with `--in-place` to re-verify an already-registered archive and refresh its ROM links. See [Arcade](../arcade.md#adopting-merged-sets-in-place).
A PS3 system update is imported as [PlayStation 3](../ps3.md#rebuilding-the-redump-iso) describes.

```text
{{#include help/import-roms.txt}}
```
