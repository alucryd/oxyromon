# sort-roms

Moves games between the system directory, `1G1R` and `Trash`, according to your settings, in regions, 1G1R or hybrid mode.
See [Sorting and 1G1R](../sorting.md) for the modes, the election and the settings, and [Arcade](../arcade.md#sorting) for arcade systems.
`--regions` and `--1g1r` override `REGIONS_ALL` and `REGIONS_ONE` for one run, and `--wanted` lists the games you are missing.
Declining the confirmation keeps the sorting states planning decided and updates the system's completion with them, without moving a file.
Every move is committed the moment it lands: when one fails, the files that moved before it keep their new paths in the database and on disk, only the failing file is reported, and running `sort-roms` again resumes with the files that have yet to move.

```sh
oxyromon sort-roms --all                                    # every system, by its settings
oxyromon sort-roms --system "%Game Boy" --wanted           # and list what is missing
oxyromon sort-roms --system "%Mega Drive%" --1g1r US EU    # other 1G1R regions, for this run only
```

```text
{{#include help/sort-roms.txt}}
```
