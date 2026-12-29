# Troubleshooting

## "No matching system found"

`--system` takes a system's whole name: `--system "Game Boy"` doesn't select `Nintendo - Game Boy`, while `--system "%Game Boy"` does.
The error lists the names close to yours, and `oxyromon info` all of them. See [Naming a system](commands/index.md#naming-a-system).

## "No match" when importing

The file's contents are in none of the DATs you imported. The usual reasons:

- **The system's DAT is missing or old.** `oxyromon info` counts the systems you have; a newer DAT may list the dump.
- **The dump has a header the DAT leaves out.** Name the system with `--system`: headered ROMs are only recognised then. This concerns the NES, the Famicom Disk System, the Atari 7800 and the Atari Lynx.
- **It comes from another source than the DAT.** A Redump disc doesn't match a No-Intro DAT, nor a PSN package a disc DAT.
- **It was modified,** trimmed, patched or converted by a tool that changes its contents.
- **It is incomplete.** A CUE/BIN game needs every track.

The last line of the import counts the files with and without a match, and the web UI's notification bell lists them.

## "Already in database"

The file is part of your library.
`import-roms -f` imports it again, which you only need after replacing it by hand.

## "Lists can't be set directly"

Settings such as `REGIONS_ONE` hold several values: add them one at a time, as [Configuration](configuration.md#lists) shows.

## Sorting sent too much to Trash

With `REGIONS_ONE` set and `REGIONS_ALL` empty, only the 1G1R winners are kept: every other complete game goes to `Trash`.
Add the regions you want to `REGIONS_ALL`, or the catch-all `ZZ`, and run `sort-roms` again: it takes games back out of `Trash`, as long as you haven't purged it.

`sort-roms` lists every move and asks before making any, unless you pass `-y`.

## "is not a two-letter region code"

Regions are [two-letter codes](https://www.tosecdev.org/tosec-naming-convention) in capitals, added one at a time.
When `sort-roms` says so, an earlier version let a bad entry into your settings, often several codes joined by commas.
Remove it exactly as it is printed:

```sh
oxyromon config --remove REGIONS_ALL US,EU,JP
```

## Files were moved or deleted by hand

- **Deleted:** `oxyromon purge-roms --missing` forgets them, and their games become wanted again.
- **Moved or renamed inside the library:** forget them the same way, then import them again from where they are.

## A conversion needs a key

oxyROMon ships no console key.
[Keys](keys.md) lists which conversions need one and where to get it from your own console.

## "Database is locked"

Another oxyROMon process, the server or a second command, held the database for more than 30 seconds.
Let it finish, then run the command again.

## Not enough space for a conversion

Discs are unpacked in `TMP_DIRECTORY`, often a small or memory-backed directory.
Point it at a disk with room, at least 8 GB for DVDs:

```sh
oxyromon config --set TMP_DIRECTORY /path/with/space
```

## Reporting a bug

Run the command again with `OXYROMON_LOG_LEVEL=debug`, and open an [issue](https://github.com/alucryd/oxyromon/issues) with its output and that of `oxyromon info`.
Remove any path or file name you would rather not share.
