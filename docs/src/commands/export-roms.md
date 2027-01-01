# export-roms

Like `convert-roms`, but writes copies to another directory and leaves your library untouched, so lossy formats are allowed.

| | Your files |
| --- | --- |
| **Reads** | The files of the games you pick |
| **Moves** | Nothing |
| **Replaces** | Files of the same name in the output directory, never your library's |
| **Deletes** | Nothing |

It is meant for real hardware, through an EverDrive or an optical drive emulator.

```sh
oxyromon export-roms --system "%Game Boy" --1g1r --format ORIGINAL --directory /path/to/sdcard
oxyromon export-roms --system "%GameCube" --format ISO --directory /path/to/sdcard
```

The output directory must exist.
An export stops before it writes anything when that directory is a folder of your library: one that holds its files, or one above them, up to `ROM_DIRECTORY`.

## Formats

An ORE, thin or not, exports as the files it holds to `ORIGINAL`, `7Z` and `ZIP`, as its ISO or cue sheet and tracks to `ISO` and `CHD`, and as a standalone ORE to `ORE`, a thin one detached from its store; `ORE` exports OREs only.
`7Z` and `ZIP` add a game to the archive that the same command made of a game of that name in another system, such as an arcade game's disk to its ROMs.
A library archive copied as it is replaces that archive instead, and so can a game exported with `--patch` or `--strip-header`.
An export started later always replaces it.
`PSV` writes a PS Vita VCI dump as a PSVgameSD one, as described in [PlayStation Vita](../vita.md#exporting-a-vci-dump-to-psv), and `NONPDRM` a PSVgameSD or VCI dump as a NoNpDrm folder, as described [there too](../vita.md#exporting-to-nonpdrm).
`ISO`, `WBFS`, `WUA` and `NUS` are described in [Formats](../formats.md#notes-per-format) and [Wii U](../wii-u.md), and `CIA` in [Nintendo 3DS](../3ds.md#exporting-to-cia).
A Dreamcast GDI set, loose, in a 7Z or ZIP, or with its tracks in a CHD, goes into a folder named after the game, as names such as `disc.gdi` and `track01.bin` repeat across games: `ORIGINAL` writes all its files there, and `GDI` its `.gdi` sheet and tracks, without others such as `IP.BIN`.
`CHD` puts its tracks in one CHD, named after the game, without the sheet: the CHD they are in already is copied, unless it is a delta of another disc's, which is made whole.
`7Z` and `ZIP` pack all its files in one archive.
`GDI` and `CHD` skip a set with a warning when its sheet is damaged, cannot be read or lists a track the game lacks, or when it has two sheets. Unless its CHD is copied, they do so too when a track starts before the end of the previous one, or when the sheet spells a track's name in another case than the file, where the file system tells them apart. `ORIGINAL`, `7Z` and `ZIP` take such a set as it is.
The tracks that come out of a CHD are checked first: the set is skipped with a warning when one is not what the DAT lists. A CHD that is copied is not checked; [`check-roms`](check-roms.md) does that. To every format, a set is skipped when a track that its sheet lists is not in that CHD.
`ORIGINAL`, `GDI` and `CHD` skip a set with a warning when a file they need is missing or cannot be read: `ORIGINAL` needs every file, `GDI` and `CHD` the sheet and its tracks, and from an archive all three need every file.
They do so too when a file of your library reached through a symlink, a folder in place of a file or a file in place of a folder is in the way; what an earlier export wrote then stays.
`7Z` and `ZIP` do both for a set in a CHD, and need every file. With a loose set, a missing file stops the run, as does a folder, or a symlink to an archive of your library, in the way.
An output directory that cannot be written and a full disk stop the run, except that a patch the disk has no room for counts as one that fails.
Two systems that each have a GDI set of the same name export it to the same folder or CHD, where the later one replaces the files of the same name.
A 7Z gets the files of both, even two of the same name, which a ZIP cannot hold: there, the later set is skipped with a warning when its tracks are in a CHD, and stops the run when it is loose or in a 7Z.
Dreamcast GDI sets are not exported to `CSO`, `ZSO`, `RVZ`, `WBFS` or `ISO`, where a loose one with `.iso` tracks gives a warning, as does one in a CHD to `ISO`.
A game held in several CHDs is not exported.
Any other game with loose ROMs beside its CHD, such as an `.sbi` file, exports to `CHD` as the CHD alone, and is skipped with a warning to `ORIGINAL`, `GDI`, `ISO`, `7Z` and `ZIP`.
A CD CHD of any other game whose DAT lists no CUE sheet is skipped with a warning to `GDI`, `ISO`, `7Z` and `ZIP`.
A CD CHD that holds more or fewer tracks than the ROMs linked to it, as when the DAT lists a disc of several tracks as one `.bin`, is skipped with a warning to `ORIGINAL`, `GDI`, `7Z` and `ZIP`.

## Selecting games

Games and systems are selected by case-insensitive name with SQL `LIKE` wildcards (`%` and `_`) using `-g`/`--game` and `-s`/`--system`, and both flags can be repeated.
To target titles containing `%` or `_` unambiguously, pass `--game-exact <NAME>` instead; it matches the exact case-sensitive catalog title, cannot be combined with `--game`, and executes every matched game without prompting when repeated.

## Headers

Pass `--strip-header` with `ORIGINAL`, `ZIP` or `7Z` to strip the system's DAT-declared header from exported ROMs while leaving your library untouched.
When a ROM's prefix matches every header rule, its header is removed; already-headerless ROMs are kept intact, and each exported ROM is verified against the DAT's unheadered size and hashes before being finalized.
Systems without a DAT-declared header are skipped with a warning.

## Patches

Pass `--patch` with `ORIGINAL`, `ZIP` or `7Z` to apply the patches imported with [`import-patches`](import-patches.md), for a flash cart or an emulator without softpatching.
An imported [alloy](../alloys.md) recipe is not a patch: `--patch` leaves it out.
A ROM's patches apply in the order they were imported, each to the previous one's output, as RetroArch applies `.ips`, `.ips1`, `.ips2`, and the result keeps the ROM's own name, a drop-in for the original; ROMs without patches export unchanged, and your library is untouched.
A disc held as a CHD, CSO, ZSO, RVZ, NSZ, WUX or ORE is patched once it is back to its plain image and tracks.
A BPS checks its source, and one made for the headerless ROM is applied to the ROM without its DAT-declared header, with a warning: the export does not put a header back, as a hack may change it.
IPS records nothing to check its source against, so it applies to the ROM as stored.
With `--strip-header` too, the header comes off after patching, which suits NES IPS hacks made for headered ROMs.
A patch may write at most four times its ROM's size plus 256 MiB, room for expansion hacks and disc translations, so that a malicious one cannot fill the disk.
When a patch fails, its ROM is not exported, nor is the rest of its game's archive, or of a disc kept in a CHD, rather than exported unpatched under the same name, and the export carries on.

## Usage

```text
{{#include help/export-roms.txt}}
```
