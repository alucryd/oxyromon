# convert-roms

Converts ROM files between lossless formats and back to their originals:

- Any original format to and from 7Z and ZIP.
- CUE/BIN, GDI and ISO to and from CHD, with CHDs restored to their original split CUE/BIN or GDI set; a GDI set keeps its sheet and companion files, such as `IP.BIN`, loose in a folder named after the game, next to the CHD unless [`GAME_SUBFOLDERS`](../directory-layout.md) puts the CHD in that folder too.
- ISO to and from CSO, ZSO and RVZ; a GDI set is skipped, even with `.iso` tracks.
- GameCube, Wii, PlayStation 2, PlayStation 3, PSP, Xbox and Xbox 360 ISOs, CUE/BIN and CHD to and from [ORE](../ore.md), with OREs restored to their cue sheet and tracks; an ISO of another system is skipped, and so is a GDI set, loose, archived or in a CHD.
- Cartridge ROMs, loose or in an archive, to and from ORE, restored under their name: every ROM of a cartridge system ORE knows by its DAT's name, the Atari consoles, ColecoVision, Odyssey 2, PC Engine and SuperGrafx, the Nintendo handhelds and consoles from the NES to the 3DS, its cards but not its eShop's CIAs, the NeoGeo Pocket, the Sega consoles from the SG-1000 to the 32X, and the WonderSwan, headerless or not, BIOSes included; in any other system, Game Boy, Game Boy Advance, DS, 3DS, N64 and Mega Drive ROMs ORE recognises by their header, the rest skipped.
- Floppy images, loose or in an archive, to and from ORE, restored under their name: the Amiga's and the Atari ST's IPFs and the Famicom Disk System's and the 64DD's disks.
- A game of several ROMs, a floppy game's disks or a cartridge's chips, as one ORE, as an archive holds them, each ROM a file of it, and back as the folder of its ROMs; the OREs a ROM each of an earlier build are gathered into one.
- NSP to and from NSZ.
- [Wii U](../wii-u.md) discs between ISO and WUX, and Wii U discs and eShop titles to and from ORE (legacy lossless WUAs also convert out to ISO, WUX, ORE, 7Z or ZIP).
- [PS3](../ps3.md) JB folders to their Redump ISO with `ORIGINAL`, and the ISO back to its JB folder with `JB`; a JB folder converts to `ORE` the same way, as the ISO it rebuilds.
- PS3 PlayStation Network entries, a PKG and its RAP when the DAT lists one, to and from ORE.

Games and systems are selected by case-insensitive name with SQL `LIKE` wildcards (`%` and `_`) using `-g`/`--game` and `-s`/`--system`, and both flags can be repeated.
To target titles containing `%` or `_` unambiguously, pass `--game-exact <NAME>` instead; it matches the exact case-sensitive catalog title, cannot be combined with `--game`, and executes every matched game without prompting when repeated.
After each conversion the converted file is integrity-checked, a ROM in a ZIP archive against each of the CRC32, MD5 and SHA1 its DAT lists unless that DAT declares a header, and the conversion reverted if the check fails; `--no-check` skips that check.
A conversion is committed before the files it replaced are deleted: when a deletion fails, or the run is interrupted after the commit, the database already points at the converted file, the old file stays on disk as a stray, and `convert-roms` stops there.
A GDI game that cannot be converted to or from CHD, because a file is missing or corrupt, is skipped with a warning and the others still convert.
A game held in several CHDs is skipped, whatever its system.
A CHD game with other loose ROMs beside its CHD, a GDI set's companion files aside, is not converted to 7Z or ZIP: the archive would lack them.
A DVD, hard disk, LaserDisc, single-track CD or GDI CHD is not converted to `ORIGINAL` when a file it would write already exists, such as another ISO of its game with the CHD's name.
Nor is a GDI game converted to CHD, or its archive to `ORIGINAL`, when a file it would write already exists.
That file may be left over from an interrupted conversion: delete it to convert the game, or run [`purge-roms --foreign`](purge-roms.md), which deletes every file the database doesn't know.
A GDI game with some of its files in `Trash` and others not is not converted to 7Z or ZIP, nor is its CHD to `ORIGINAL` when only the CHD or only the sheet is there: good files could end up in `Trash`, where [`purge-roms --trash`](purge-roms.md) deletes them.
`--save` also stores the format as each processed system's `PREFER_FORMAT`, so future imports follow it.
Each format's settings are in [Formats](../formats.md#settings).

```text
{{#include help/convert-roms.txt}}
```
