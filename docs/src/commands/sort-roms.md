# sort-roms

Moves games between the system directory, `1G1R` and `Trash`, according to your settings, in regions, 1G1R or hybrid mode.
See [Sorting and 1G1R](../sorting.md) for the modes, the election and the settings, and [Arcade](../arcade.md#sorting) for arcade systems.
`--regions` and `--1g1r` override `REGIONS_ALL` and `REGIONS_ONE` for one run, and `--wanted` lists the games you are missing.

After moving a ROM or removing a clone stub, `sort-roms` removes empty subfolders only inside the ROM and system directories.
It keeps the ROM directory, each system directory and each `Trash` directory even when empty.

```text
{{#include help/sort-roms.txt}}
```
