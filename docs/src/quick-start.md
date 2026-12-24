# Quick start

oxyROMon organizes a library one system at a time, and a system is created from a Logiqx DAT file, the list of every known-good dump of that system.

## 1. Get DAT files

- Cartridge-based consoles and older computers: [Dat-o-Matic](https://datomatic.no-intro.org/) (No-Intro).
- Disc-based consoles: [Redump](https://redump.info/), or let [`download-dats`](commands/download-dats.md) fetch them for you.
- MAME: [Progetto-Snaps](https://www.progettosnaps.net/index.php).
- FBNeo: harder to find, [libretro](https://git.libretro.com/libretro/FBNeo/-/tree/master/dats) has some.

## 2. Tell oxyROMon where your library lives and what to keep

```sh
oxyromon config --set ROM_DIRECTORY /path/to/Emulation  # where your library lives
oxyromon config --add REGIONS_ALL US                    # regions to keep, one at a time
oxyromon config --add REGIONS_ALL EU
oxyromon config --add REGIONS_ALL JP
oxyromon config --add REGIONS_ONE US                    # 1G1R regions, by preference
oxyromon config --add REGIONS_ONE EU
```

Regions use TOSEC's [two-letter codes](https://www.tosecdev.org/tosec-naming-convention).
`REGIONS_ALL` keeps every game from those regions, and `REGIONS_ONE` keeps one game per title, the first region in the list winning: see [Sorting and 1G1R](sorting.md).

## 3. Import, then sort

```sh
oxyromon import-dats "Nintendo - Game Boy (20260101-000000).dat"
oxyromon import-roms ~/Downloads/roms
oxyromon sort-roms --system "%Game Boy"
```

ROM files that match the database are **moved** into their system's directory, the rest are left alone: import from a copy if the source must stay as it is.
`sort-roms` then distributes them according to your settings, after showing you every move and asking.
With no region set, it keeps every complete game in the system directory.
Add `--wanted` to see which games you are still missing.

## Where to go from there

- [How it works](how-it-works.md) explains the words used here and what happens to each file.
- [`convert-roms`](commands/convert-roms.md) switches formats, to save space or to suit your emulators, and `PREFER_FORMAT` does it as ROMs are imported: see [Formats](formats.md).
- [`check-roms`](commands/check-roms.md) verifies integrity.
- [`purge-roms`](commands/purge-roms.md) empties the `Trash` directories and forgets files you deleted by hand.
- [`export-roms`](commands/export-roms.md) writes copies for real hardware, leaving your library untouched.
- [`oxyromon server`](web-ui.md) does much of this from a browser.
- [Keeping a library up to date](maintenance.md) covers new DATs, checks and backups, and [Troubleshooting](troubleshooting.md) what can go wrong.
