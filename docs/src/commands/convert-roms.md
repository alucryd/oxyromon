# convert-roms

Converts ROM files between lossless formats and back to their originals.

| | Your files |
| --- | --- |
| **Reads** | The files of the games you pick |
| **Moves** | Nothing |
| **Replaces** | Each file, by its converted one |
| **Deletes** | The original, once the new file passed its check, or without one with `--no-check`. To `7Z` and `ZIP`, a file several games share goes with the last of them |

```sh
oxyromon convert-roms --system "%PlayStation" --format CHD --all
```

## What converts to what

- Any original format to and from 7Z and ZIP.
- CUE/BIN and ISO to and from CHD, with CHDs restored to their original split CUE/BIN.
- Dreamcast GDI sets, loose or in a 7Z or ZIP, [to and from CHD](../formats.md#notes-per-format), the `.gdi` sheet staying loose in the set's folder.
- ISO to and from CSO, ZSO and RVZ.
- GameCube, Wii, PlayStation 2, PlayStation 3, PSP, Xbox and Xbox 360 ISOs, CUE/BIN and CHD to and from [ORE](../ore.md), with OREs restored to their cue sheet and tracks; an ISO of another system is skipped, and so is a game with a cue sheet its ORE would leave out: any beside a DVD's CHD, or a second one of a CD.
- Cartridge ROMs, loose or in an archive, to and from ORE, restored under their name: every ROM of a cartridge system ORE knows by its DAT's name, the Atari consoles, ColecoVision, Odyssey 2, PC Engine and SuperGrafx, the Nintendo handhelds and consoles from the NES to the 3DS, its cards but not its eShop's CIAs, the NeoGeo Pocket, the Sega consoles from the SG-1000 to the 32X, and the WonderSwan, headerless or not, BIOSes included; in any other system, Game Boy, Game Boy Advance, DS, 3DS, N64 and Mega Drive ROMs ORE recognises by their header, the rest skipped.
- Floppy images, loose or in an archive, to and from ORE, restored under their name: the Amiga's and the Atari ST's IPFs and the Famicom Disk System's and the 64DD's disks.
- A game of several ROMs, a floppy game's disks or a cartridge's chips, as one ORE, as an archive holds them, each ROM a file of it, and back as the folder of its ROMs; the OREs a ROM each of an earlier build are gathered into one.
- NSP to and from NSZ.
- [Wii U](../wii-u.md) discs between ISO and WUX, and Wii U discs and eShop titles to and from ORE (legacy lossless WUAs also convert out to ISO, WUX, ORE, 7Z or ZIP).
- [PS3](../ps3.md) JB folders to their Redump ISO with `ORIGINAL`, and the ISO back to its JB folder with `JB`; a JB folder converts to `ORE` the same way, as the ISO it rebuilds.
- PS3 PlayStation Network entries, a PKG and its RAP when the DAT lists one, to and from ORE.

## Examples

```sh
oxyromon convert-roms --system "%PlayStation" --format CHD --all               # a whole system
oxyromon convert-roms --system "%Game Boy" --game "%(Europe)%" --format 7Z     # some of its games
oxyromon convert-roms --system "%PlayStation 2" --format ORE --all --save      # and every later import
oxyromon convert-roms --system "%PlayStation" --format ORIGINAL --all          # back to CUE/BIN
```

`--recompress` converts files already in the format again, to apply new compression settings, and `--diff` prints what each conversion saved.

## Selecting games

Games and systems are selected by case-insensitive name with SQL `LIKE` wildcards (`%` and `_`) using `-g`/`--game` and `-s`/`--system`, and both flags can be repeated.
A name is matched whole: `%PlayStation` selects `Sony - PlayStation` but not `Sony - PlayStation 2`, and `PlayStation` alone selects neither.
To target titles containing `%` or `_` unambiguously, pass `--game-exact <NAME>` instead; it matches the exact case-sensitive catalog title, cannot be combined with `--game`, and executes every matched game without prompting when repeated.
A CHD or an ORE is made from one CUE sheet, so a CUE/BIN game with a BIN that sheet does not name, such as two discs with a sheet each, is skipped; so is, to CHD, a game with several sheets in an archive.
Dreamcast GDI sets are not converted to CSO, ZSO, RVZ or ORE, and one in a CHD is not recompressed; a loose one with `.iso` tracks gives a warning.
A game held in several CHDs is not converted.
A CD CHD whose DAT lists no CUE or GDI sheet is only recompressed.
A game with other loose ROMs beside its CHD, such as an `.sbi` file, is skipped with a warning to `7Z`, `ZIP` and `ORE`, which would leave them out, unless it is a GDI set, which `7Z` and `ZIP` take whole.
To `ORIGINAL` and with `--recompress`, its CHD is converted and those ROMs stay as they are; a single track or image is extracted under the CHD's name, and [`sort-roms`](sort-roms.md) gives it its own.

## What happens to the original

![The original is converted to a new file, which is read back and checked. When it matches, the database is updated, and only then is the original deleted. When it does not, the new file is deleted and the original stays.](../diagrams/conversion.svg)

After each conversion the converted file is integrity-checked, a ROM in a ZIP archive against each of the CRC32, MD5 and SHA1 its DAT lists unless that DAT declares a header, and the conversion reverted if the check fails; `--no-check` skips that check.
The folder of an arcade game, of a Wii U or 3DS title, or of a GDI set converted to 7Z or ZIP, is deleted with the game's files, unless another file is in it, such as the CHD of a game's disk or a file oxyROMon doesn't know: that file and the folder then stay.
The folder of a GDI set can stay, empty, when some of the set's loose files are not in it: run [`sort-roms`](sort-roms.md) first.
A conversion is committed before the files it replaced are deleted: when a deletion fails, or the run is interrupted after the commit, the database already points at the converted file, the old file stays on disk as a stray, and `convert-roms` stops there.
When several games share a loose file, such as a track of two CDs, `7Z` and `ZIP` put a copy in each game's archive, and the file is deleted once no game uses it.
`CHD` and `ORE` keep such a file too until no game uses it; for `ORE` that includes a CUE sheet. A game's only file is the exception: the new file takes its place for the other games too.
When several games share an archive, as a parent and its clones do in a [merged arcade set](../arcade.md#merging-strategies), `ORIGINAL` extracts each game's ROMs to a folder named after the game, so a file that two of them list ends up in both folders.
The archive is deleted once no game has ROMs in it: until then, when a game was not selected, is incomplete, was skipped or failed its check, the whole archive stays as it is, the ROMs already extracted included.
As with any archive, the files in it that the database links to no game, such as a BIOS or a parent's ROM that `import-roms --in-place` found in a set's ZIP and skipped, are deleted with it.
The exception, to `ORIGINAL` and for a GDI set to `CHD`, is an archive that holds every file another game of the system lacks, as when two games list the same files: it is kept, no longer in the database, and [`import-roms`](import-roms.md) adds it to that game. A message names both.
The other formats and `--recompress` skip these games with a warning, as the new file would hold one game's ROMs in place of an archive with those of all.
`ORIGINAL` also extracts a game to a folder named after it when it is alone in an archive that holds files of no game or of games already extracted.
`7Z` and `ZIP` also skip a game's loose files, with a warning, when the archive of its name already has a file of the same name as one of them: `oxyromon rebuild-roms --force --merging MERGED` puts a partly extracted merged arcade set back together, and an archive left over from an interrupted conversion can be deleted if it holds no other game's files.
To recompress a merged set, split it, recompress the games and merge them again:

```sh
oxyromon rebuild-roms --merging SPLIT
oxyromon convert-roms --system "FinalBurn Neo%" --format ZIP --all --recompress
oxyromon rebuild-roms --merging MERGED
```

A game is skipped with a warning when a file it would be converted to already exists, such as the `disc.chd` of another game whose CUE sheet is named `disc.cue` too: [`sort-roms`](sort-roms.md) names that file after its game, and the next run then converts the one that was skipped. `7Z` and `ZIP` add a game's files to an archive of its name instead, except as said above when it has a file of the same name.
When what is in the way of `ORIGINAL` is a loose file of another game, such as its `track02.bin`, `sort-roms` doesn't rename it: set [`GAME_SUBFOLDERS`](../directory-layout.md) to `always` first, and each game gets a folder of its own.
When the file is left over from an interrupted conversion, delete it to convert the game, or run [`purge-roms --foreign`](purge-roms.md), which deletes every file in the global `ROM_DIRECTORY` that the database doesn't know.
A CD CHD is not converted to `ORIGINAL` either when it holds more or fewer tracks than the ROMs linked to it, as when the DAT lists a disc of several tracks as one `.bin`, or when one of its tracks has the name that a later one is first extracted under: `Game.2.bin`, `Game.3.bin` and so on for `Game.chd`.

When only some of a game's files are in `Trash`, where [`check-roms`](check-roms.md) and [`sort-roms`](sort-roms.md) move files, the 7Z or ZIP archive made of its loose files, or the ORE made of its several ROMs, goes where it would if they were still beside the others, not in `Trash`.
With the check on, such a game is not archived while one of its files is damaged or missing.

## Settings

`--save` also stores the format as each processed system's `PREFER_FORMAT`, so future imports follow it.
Each format's settings are in [Formats](../formats.md#settings).

## Usage

```text
{{#include help/convert-roms.txt}}
```
