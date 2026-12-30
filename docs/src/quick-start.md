# Quick start

oxyROMon organizes a library one system at a time, and a system is created from a Logiqx DAT file, the list of every known-good dump of that system.

## Choose how to use it

- **Desktop app**: a window on your computer, on Linux. [Install it](installation.md#desktop-app).
- **Browser**: the same interface, served by [`oxyromon server`](commands/server.md) on your computer or on a home server. [Install oxyromon](installation.md), or use [Docker](installation.md#docker).
- **Terminal**: every command, for scripts and large libraries. [Install oxyromon](installation.md).

All three share one library: you can start with one and move to another.

## 1. Get DAT files

- Cartridge-based consoles and older computers: [Dat-o-Matic](https://datomatic.no-intro.org/) (No-Intro).
- Disc-based consoles: [Redump](https://redump.info/), or let [`download-dats`](commands/download-dats.md) fetch them for you.
- MAME: [Progetto-Snaps](https://www.progettosnaps.net/index.php).
- FBNeo: harder to find, [libretro](https://git.libretro.com/libretro/FBNeo/-/tree/master/dats) has some.

## 2. Import your first game

Imagine a Game Boy dump called `dump_01.gb`. In this example, its size and checksum match a fictional game called *Signal Lake (USA)*.
Use your own DAT and matching files when following along.

### Web UI or desktop

Open the [desktop app or web UI](web-ui.md). Choose **Import a DAT** and select your file. **Which DAT do I need?** repeats the sources above.
With one system, the game list opens automatically. Choose **Import → ROMs…** and upload your dump. **Match against** says which systems are searched.
The browser sends a copy to the server and leaves your local file in place.
Select the game to see its expected ROMs and the actual files on disk.

To try it without files of your own, open **Try it with practice files** on the welcome screen. It gives you a small DAT, a renamed file that matches it and one that doesn't, and works offline.
The games are fictional and there is nothing to play. The DAT adds a system called *Practice - Fictional Handheld*, which you can delete from its menu.

### Command line

> **Use a copy for a trial run.** The CLI moves matching files out of the input directory.
> Put a copy of one game in a separate inbox, and adjust the paths below to yours.

Run the steps one at a time. If one prints an error, fix it before the next: a later step would use the previous settings.

**Choose where the library goes.** The directory must exist first.
Already have a library? Skip this step to keep its directory, or run only the last line to see where it is.

On Linux or macOS:

```sh
mkdir -p "$HOME/Emulation" &&
oxyromon config --set ROM_DIRECTORY "$HOME/Emulation" &&
oxyromon config --get ROM_DIRECTORY
```

In Windows PowerShell:

```powershell
New-Item -ItemType Directory -Force "$HOME\Emulation" -ErrorAction Stop
oxyromon config --set ROM_DIRECTORY "$HOME\Emulation"
oxyromon config --get ROM_DIRECTORY
```

The last line shows the directory files will go to:

```text
ℹ ROM_DIRECTORY = /home/you/Emulation
```

**Import the DAT.** This creates the system. No file moves yet.

```sh
oxyromon import-dats "Nintendo - Game Boy (20260101-000000).dat"
```

Check the system's name and that games were found:

```text
◆ Processing "Nintendo - Game Boy (20260101-000000).dat"
ℹ System: Nintendo - Game Boy
ℹ Version: 20260101-000000
ℹ Games: 15
```

**Import your copy.** Only matching files move.

On Linux or macOS:

```sh
oxyromon import-roms "$HOME/inbox"
```

In Windows PowerShell:

```powershell
oxyromon import-roms "$HOME\inbox"
```

```text
▸ Processing "dump_01.gb"
✔ Matches "Signal Lake (USA).gb"
→ Moving to "/home/you/Emulation/Nintendo - Game Boy/Signal Lake (USA).gb"
▸ Processing "unknown.gb"
⚠ No match
```

`Matches` is your first verified game: its size and checksum are those of a known-good dump.
With the default layout, a match and an unknown file leave you with this tree.

```text
Emulation/
└── Nintendo - Game Boy/
    └── Signal Lake (USA).gb
inbox/
└── unknown.gb
```

The unknown file stays in the inbox. In a browser, the file you upload is a copy: the server discards it when nothing matches, and your own file is still where it was.
Check that you imported the DAT for the right system and dump type, then retry the import.
See [Troubleshooting](troubleshooting.md) if it still fails.

That is all a first import takes. The next steps are optional.

## 3. Choose releases and sort

Skip the preferences to keep every complete game in its system directory.
To keep all releases from some regions and pick one release per title for a separate **one game, one ROM** (1G1R) set, configure both lists before sorting.

```sh
oxyromon config --add REGIONS_ALL US                    # regions to keep, one at a time
oxyromon config --add REGIONS_ALL EU
oxyromon config --add REGIONS_ALL JP
oxyromon config --add REGIONS_ONE US                    # 1G1R regions, by preference
oxyromon config --add REGIONS_ONE EU
```

Regions use TOSEC's [two-letter codes](https://www.tosecdev.org/tosec-naming-convention).
`REGIONS_ALL` keeps every game from those regions, and `REGIONS_ONE` keeps one game per title, the first region in the list winning: see [Sorting and 1G1R](sorting.md).

If *Signal Lake* is available in both the USA and Europe, this order prefers the US release for 1G1R, all else being equal.

```sh
oxyromon sort-roms --system "%Game Boy"
```

Review the proposed moves before confirming. Add `--wanted` to see which games you are missing.
[Follow the sorting diagram](sorting.md) to see how a game ends up in the system folder, 1G1R or Trash.

## 4. Make a copy for play

To put the game on a device, export to an existing directory. The library copy stays in place.

```sh
oxyromon export-roms --system "%Game Boy" --game-exact "Signal Lake (USA)" --format ORIGINAL --directory /path/to/sdcard
```

## Where to go from there

- [How it works](how-it-works.md) explains the words used here and what happens to each file.
- [`convert-roms`](commands/convert-roms.md) switches formats, to save space or to suit your emulators, and `PREFER_FORMAT` does it as ROMs are imported: see [Formats](formats.md).
- [`check-roms`](commands/check-roms.md) verifies integrity.
- [`purge-roms`](commands/purge-roms.md) empties the `Trash` directories and forgets files you deleted by hand.
- [`export-roms`](commands/export-roms.md) writes copies for real hardware, leaving your library untouched.
- [`oxyromon server`](web-ui.md) does much of this from a browser.
- [Keeping a library up to date](maintenance.md) covers new DATs, checks and backups, and [Troubleshooting](troubleshooting.md) what can go wrong.
