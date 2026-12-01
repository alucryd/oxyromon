# Quick start

oxyROMon organizes a library one system at a time, and a system is created from a Logiqx DAT file, the list of every known-good dump of that system.

## 1. Get DAT files

- Cartridge-based consoles and older computers: [Dat-o-Matic](https://datomatic.no-intro.org/) (No-Intro).
- Disc-based consoles: [Redump](https://redump.info/), or let [`download-dats`](commands/download-dats.md) fetch them for you.
- MAME: [Progetto-Snaps](https://www.progettosnaps.net/index.php).
- FBNeo: harder to find, [libretro](https://git.libretro.com/libretro/FBNeo/-/tree/master/dats) has some.

## 2. Tell oxyROMon where your library lives and what to keep

```sh
oxyromon config -s ROM_DIRECTORY /path/to/Emulation  # where your library lives
oxyromon config -s REGIONS_ALL US,EU,JP              # regions to keep
oxyromon config -s REGIONS_ONE US,EU                 # 1G1R regions, by preference
```

Regions use TOSEC's [two-letter codes](https://www.tosecdev.org/tosec-naming-convention).
`REGIONS_ALL` keeps every game from those regions, and `REGIONS_ONE` keeps one game per title, the first region in the list winning: see [Sorting and 1G1R](sorting.md).

## 3. Import, then sort

```sh
oxyromon import-dats "Nintendo - Game Boy (20260101-000000).dat"
oxyromon import-roms ~/Downloads/roms
oxyromon sort-roms --system "Game Boy"
```

ROM files that match the database are moved into their system's directory, the rest are left alone.
`sort-roms` then distributes them according to your settings, and needs at least one region in `REGIONS_ALL` or `REGIONS_ONE`.
Add `--wanted` to see which games you are still missing.

## Where to go from there

- [`convert-roms`](commands/convert-roms.md) switches formats, to save space or to suit your emulators, and `PREFER_FORMAT` does it as ROMs are imported: see [Formats](formats.md).
- [`check-roms`](commands/check-roms.md) verifies integrity.
- [`purge-roms`](commands/purge-roms.md) empties the `Trash` directories and forgets files you deleted by hand.
- [`export-roms`](commands/export-roms.md) writes copies for real hardware, leaving your library untouched.
- [`oxyromon server`](web-ui.md) does much of this from a browser.
