# sort-roms

Moves games between the system directory, `1G1R` and `Trash`, according to your settings, in regions, 1G1R or hybrid mode.

| | Your files |
| --- | --- |
| **Reads** | Nothing but the database |
| **Moves** | Files between the system directory, `1G1R` and `Trash` |
| **Replaces** | Nothing: a file whose place is taken stays where it is |
| **Deletes** | Only directories left empty, and [clone stubs](../arcade.md#clone-stubs) no longer needed |

See [Sorting and 1G1R](../sorting.md) for the modes, the election and the settings, and [Arcade](../arcade.md#sorting) for arcade systems.
`--regions` and `--1g1r` override `REGIONS_ALL` and `REGIONS_ONE` for one run, and `--wanted` lists the games you are missing.
Declining the confirmation keeps the sorting states planning decided and updates the system's completion with them, without moving a file.
A file never replaces another one with other bytes at its new place, be it one the database knows or not: it stays where it is, with a warning, and the rest is sorted. If the place of a ROM or of one of its patches is taken, all of them stay, except patches in `Trash`, which can leave it, as described below. When the other file is itself about to move, it goes first. Of two different files that go to one place, one moves and the other stays; two in each other's place both stay. Two patches stay with their ROM or archive, with a warning, if they or their [FLUX deltas](import-patches.md) would get one name, as those of two ROMs in one archive: extract the archive with [`convert-roms --format ORIGINAL`](convert-roms.md), or set `GAME_SUBFOLDERS` to `always` for two games that share a file. If the file that stays is in `Trash`, [`purge-roms --trash`](purge-roms.md) deletes it, even if you keep its game. The next run moves the file if its place is free by then: move away a file of your own, set `GAME_SUBFOLDERS` to `always` when two games list a file of the same name, or run [`purge-roms --missing`](purge-roms.md) when the file there is gone and the database still lists it.

Games that list the same file, by name and contents, share one while they are in the same directory. When they no longer are, as after a change of `GAME_SUBFOLDERS` or of the regions, one of them keeps the file and the others get a copy, marked `(copy)` in the summary. If a copy can't be made, as when another file has its place or that of one of its patches, its game uses the file the others have, and its patches stay where they are until it can be, except those in `Trash`.

Patches in `Trash` whose ROM can't go to its place move beside the file the ROM uses, if you keep the game and that file is not in `Trash`. They follow the ROM once its place is free. The FLUX delta of such a patch stays in `Trash` until the ROM moves or needs no move; the purge keeps it. A patch stays in `Trash`, with a warning, if its place beside that file is taken. So does a recipe if the place of one of its files is taken or behind a link. [`purge-roms --trash`](purge-roms.md) deletes both, even if you keep the game. A patch in `Trash` whose ROM is already at its place, as after you stop using 1G1R, goes back beside it in the same way, with its delta, except a merged clone's, whose ROM is in its parent's archive. If the place of the delta alone is taken, only the delta stays. A recipe without a file it needs stays as well, without a warning.

A file with the same bytes that the database already has at the new place is used instead of a move or a copy: the game is linked to it, and its patches move beside it. The file can be one of another system in the same folder. Two systems never get a copy each: if they want the file in different places, each sort moves it to its own system's. So two games with a copy each share one again when `GAME_SUBFOLDERS` goes back from `always` to `never`, or once you stop using 1G1R. Two such files in each other's place, as a changed 1G1R region leaves them, exchange their games. Nothing is deleted: a file no game uses any more stays until [`purge-roms`](purge-roms.md) removes it, with `--orphan`, or `--trash` if it is in `Trash`. An archive, a CHD or another converted file is never shared this way: it stays where it is, with the warning. Only when the other one has the same bytes and is of another system in the same folder does it move, onto that one, and so does a patch: both systems then list one file, and when sorting one of them moves it, the other's game no longer finds it.

Whose file a shared one is, is only checked when its games want it in different places. One that can't be read, or that matches none of the ROMs that share it, stays where it is for all of them, with a warning. A game whose own file was replaced there by another game's is listed as missing it, even when you decline the confirmation. Its patches then stay where they are, and [`purge-roms --trash`](purge-roms.md) deletes those in `Trash`. A shared archive is not copied: it goes to the place of one of its games, and the run can stop with an error at another's. It never goes to `Trash` while a game you keep uses it: a line in the output names that game. If that is a game of another system in the same folder, it counts as kept or not as when that system was last sorted. A merged set's archive that is already in `Trash` stays there while its parent is discarded, and [`purge-roms --trash`](purge-roms.md) deletes its clones' ROMs, even if you keep them: add `parent` to `REGIONS_ALL_ARCADE` for one sort to take it out.

The loose files of a Dreamcast GDI set move to [a folder of their own](../directory-layout.md), whatever `GAME_SUBFOLDERS` says.

Every move is committed the moment it lands: when one fails, the files that moved before it keep their new paths in the database and on disk, only the failing file is reported, and running `sort-roms` again resumes with the files that have yet to move.

```sh
oxyromon sort-roms --all                                    # every system, by its settings
oxyromon sort-roms --system "%Game Boy" --wanted           # and list what is missing
oxyromon sort-roms --system "%Mega Drive%" --1g1r US EU    # other 1G1R regions, for this run only
```

```text
{{#include help/sort-roms.txt}}
```
