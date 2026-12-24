# sort-roms

Moves games between the system directory, `1G1R` and `Trash`, according to your settings, in regions, 1G1R or hybrid mode.
See [Sorting and 1G1R](../sorting.md) for the modes, the election and the settings, and [Arcade](../arcade.md#sorting) for arcade systems.
`--regions` and `--1g1r` override `REGIONS_ALL` and `REGIONS_ONE` for one run, and `--wanted` lists the games you are missing.
Declining the confirmation keeps the sorting states planning decided and updates the system's completion with them, without moving a file.
A file never replaces another one with other bytes at its new place, be it one the database knows or not: it stays where it is, with a warning, and the rest is sorted. If the place of a ROM or of one of its patches is taken, all of them stay. When the other file is itself about to move, it goes first; files in each other's place all stay. The next run moves the file if its place is free by then: move away a file of your own, set `GAME_SUBFOLDERS` to `always` when two games list a file of the same name, or run [`purge-roms --missing`](purge-roms.md) when the file there is gone and the database still lists it.

Games that list the same file, by name and contents, share one while they are in the same directory. When they no longer are, as after a change of `GAME_SUBFOLDERS` or of the regions, one of them keeps the file and the others get a copy, marked `(copy)` in the summary.

The copies are not joined again. When two of them go to one place, as after `GAME_SUBFOLDERS` is set back from `always` to `never` or once you stop using 1G1R, the run stops with an error before it moves a file of that system, and the systems after it are not sorted; with the earlier settings it works again. When each is in the other's place, as after a change of the 1G1R region, or one has the place of both, as after a region is added, they stay where they are, with a warning. `Trash` can then hold the file of a game you keep: don't run [`purge-roms --trash`](purge-roms.md) after such an error or warning. Sort with the earlier settings first.

A shared file that can't be read, or that matches none of the ROMs that share it, stays where it is for all of them, with a warning. A game whose own file was replaced there by another game's is listed as missing it, even when you decline the confirmation. A shared archive is not copied: it goes to the place of one of its games, `Trash` included, and the run can stop with an error at another's.

Every move is committed the moment it lands: when one fails, the files that moved before it keep their new paths in the database and on disk, only the failing file is reported, and running `sort-roms` again resumes with the files that have yet to move.

```sh
oxyromon sort-roms --all                                    # every system, by its settings
oxyromon sort-roms --system "%Game Boy" --wanted           # and list what is missing
oxyromon sort-roms --system "%Mega Drive%" --1g1r US EU    # other 1G1R regions, for this run only
```

```text
{{#include help/sort-roms.txt}}
```
