# import-roms

Import a [DAT](import-dats.md) first: without one there is nothing to match against, and the import stops before it touches a file.

| | Your files |
| --- | --- |
| **Reads** | The files you give it |
| **Moves** | **The files that match**, out of where they were and into your library. An archive of several games is extracted, and stays where it is |
| **Replaces** | Nothing: a file whose place is taken stays where it is |
| **Deletes** | Empty files. With `--delete`, also the files nothing matches and copies of those you have |

```sh
oxyromon import-roms /path/to/dumps                        # every system you have a DAT for
oxyromon import-roms --system "%Game Boy" /path/to/dumps    # one system
oxyromon import-roms --trash --unattended skip /path/to/dumps  # without asking, unmatched files to Trash
```

Hashes files and directories and moves those that match the database into their system's directory.
A plain file, or a zip or 7z, whose name is not valid UTF-8 does not stop the import: it is still matched by its hash and moved to the name in the DAT. A path that cannot be stored as text is skipped with a warning.
The system is usually detected, but you can narrow the search with `--system`, by a case-insensitive name, `%` standing for any part of it: `--system "%Game Boy"`.
`--system` is also needed to match headered ROMs, for the Nintendo Entertainment System (Headerless), Famicom Disk System, Atari 7800 and Atari Lynx.

## What happens to each file

Files are moved as they are, except archives holding several games, which are extracted.
When the system has a `PREFER_FORMAT`, imported ROMs are then converted to it, unless you pass `--as-is`.
Files the database already lists are skipped, unless you pass `-f`, which imports them again.
An imported file never replaces another one with other bytes at its place in the library, be it another game's of the same name, that of a system sharing the directory, or one the database does not know: both are left where they are, and the output says so.
Copies of files already imported, and files nothing matches, are left where they are, moved to `Trash` with `-t` or deleted with `-d`.
Outside `Trash`, a file the library uses, an imported ROM's, a playlist or a patch, is left where it is, as is a symlink to it, even with `-f` on the library itself: a damaged one is for [check-roms](check-roms.md) to deal with. A file the library reaches through a symlink, or whose name on disk differs from the database's in case, or in how an HFS+ disk stores its accents, may not be recognised when it is damaged or empty, or when another system lists it by other hashes; nor may a symlink to a library file in that last case.
Files needing a choice, such as JB folders or ambiguous matches, prompt by default, and `-u` skips them or picks the first match instead.
With `-t` or `-d`, an archive holding files already imported stays when a game still lacks another of its files, or when one was skipped. A CD's CHD or ORE, or a CIA, stays when one of its files was skipped; otherwise it goes when a track, or a file of the CIA, matches nothing, even if the library lacks the others. A GD-ROM's CHD also stays when one of its tracks is a ROM the library lacks, or when its GDI tracks cannot be read. When `--system` matches several systems, each is searched in turn. `-t` and `-d` then only take the files that every one of them has no use for: a file one of them imports, skips or fails to read stays out of the `Trash`.

The last line sums the import up: the game imported, and whether it is still incomplete, or how many ROMs of how many games. When there are several files, it then counts those added, already present, without a match, with several matches to choose from, and failed. An archive counts as one file. When it is the only one, the files inside it are counted too, unless all were added.

## Supported files

Consoles accept every No-Intro and Redump format, 7Z, ZIP, CHD, CIA, CSO, NSZ, ORE, RVZ, WUX, ZSO, [JB folders](../ps3.md) and [Wii U title folders](../wii-u.md#updates-and-dlc).
A Dreamcast GD-ROM's CHD is matched by its tracks extracted as CUE/BIN, then, when one of them matches nothing, as GDI, for a game that lists a `.gdi`. The CHD holds neither that sheet nor the set's other files, such as `IP.BIN`: the game is partial until they are imported too.
A Wii U title folder's files are committed one at a time, as each is moved: when one fails, the files moved before it keep their new paths and count towards their game's completion, and importing the folder again picks up the rest.
Arcade systems accept uncompressed files, ZIP and [CHD](../arcade.md#importing-roms).
A PS3 system update is imported as [PlayStation 3](../ps3.md#rebuilding-the-redump-iso) describes.

## Merged arcade sets

With `--in-place` (requires `--system` matching a single Split or Merged arcade system), existing merged arcade ZIPs already stored beneath the system's or global `ROM_DIRECTORY` are stream-verified and registered where they sit instead of being extracted to split; once adopted they behave as ordinary managed files for `sort-roms` and `rebuild-roms`. Pass `--force` with `--in-place` to re-verify an already-registered archive and refresh its ROM links. See [Arcade](../arcade.md#adopting-merged-sets-in-place).

## Usage

```text
{{#include help/import-roms.txt}}
```
