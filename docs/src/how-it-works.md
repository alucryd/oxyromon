# How it works

oxyROMon compares the files you have with a list of every known-good dump, then files each one where it belongs.
The list comes from a DAT; the comparison is by size and checksum, so what a file is called does not matter.

![A DAT file fills the catalog. A new file is opened, hashed and matched against it: a known dump moves to its system's directory, an unknown one or a copy stays where it is, or goes to Trash on request. Sorting then sends each game to 1G1R, the system directory or Trash.](diagrams/library.svg)

## The words used here

- **DAT:** a file listing the known-good dumps of one system, published by a group such as No-Intro or Redump.
- **System:** what importing a DAT creates, `Nintendo - Game Boy` for instance. It has its own directory and can have its own [settings](configuration.md).
- **Game:** one entry of the DAT. The European and American releases of a title are two games, which [1G1R](sorting.md) can group.
- **ROM:** one file a game is made of. A cartridge game usually has one; a CD game has a cue sheet and one per track.
- **ROM file:** a file on your disk, holding one ROM or several. A ZIP, a CHD and an ORE are each a single ROM file.
- **Catalog:** every system, game and ROM oxyROMon knows, whether you own them or not. It lives in the database.

A game is **complete** when you have all of its ROMs, **incomplete** when some are missing, and **wanted** when your settings keep it but you don't have it whole.
Games your settings discard are **ignored**, and don't count towards a system's completion.

## What happens to your files

1. **[`import-dats`](commands/import-dats.md)** fills the catalog. It needs no ROM.
2. **[`import-roms`](commands/import-roms.md)** opens each file, archives and compressed images included, and looks its contents up in the catalog.
   A match is **moved** to its system's directory under the DAT's name, so import from a copy if the source must stay as it is.
   Anything else is left alone, unless you ask for `Trash` or deletion.
3. **[`sort-roms`](commands/sort-roms.md)** applies your region and language preferences: see [Sorting and 1G1R](sorting.md).
4. **[`convert-roms`](commands/convert-roms.md)** changes the format, and checks the new file before it removes the old one.
5. **[`check-roms`](commands/check-roms.md)** hashes your files again whenever you want to know they are still good.

A file sorting or checking rejects goes to a `Trash` directory, where it stays until you run [`purge-roms --trash`](commands/purge-roms.md).

## What is stored where

- **The database**, `oxyromon.db`, holds the catalog, your settings, and which file holds which ROM. [Configuration](configuration.md#environment-variables) says where it lives.
- **Your library**, under `ROM_DIRECTORY`, holds the files, in a [plain directory tree](directory-layout.md) any emulator or frontend can read.

Move or rename files with oxyROMon rather than by hand, so that the database follows.
If files did change behind its back, see [Troubleshooting](troubleshooting.md#files-were-moved-or-deleted-by-hand).
