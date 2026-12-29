# Keeping a library up to date

Once a library is in place, looking after it takes a few commands.

## When new DATs come out

```sh
oxyromon download-dats --redump --update --all  # Redump systems you already have
oxyromon import-dats --update no-intro-daily-pack.zip  # only the systems you already have
oxyromon sort-roms --all
```

[`import-dats`](commands/import-dats.md) follows renames by content: a file whose game has a new name is renamed, and one the new DAT no longer lists goes to its system's `Trash`.
`sort-roms` then files new and renamed games by your settings.

A dump that left a DAT may have moved to another one.
Before emptying `Trash`, import it again once every DAT is up to date.
`--force` is needed, as oxyROMon still remembers these files:

```sh
oxyromon import-roms --force "/path/to/Emulation/Nintendo - Game Boy/Trash"
```

## When you have new files

```sh
oxyromon import-roms ~/Downloads/roms
oxyromon sort-roms --system "%Game Boy" --wanted
```

`--wanted` lists the ROMs still missing from the games you keep, with their checksums.

## Every now and then

```sh
oxyromon check-roms --all           # hash everything again
oxyromon purge-roms --missing       # forget files you deleted by hand
oxyromon purge-roms --trash         # permanently delete what is in the Trash directories
oxyromon compact-roms --all         # reclaim space in ORE stores
```

[`check-roms`](commands/check-roms.md) reads your whole library, so it takes as long as your disk needs to.
Run it before a backup rather than after, so that the copy is of good files.
[`compact-roms`](commands/compact-roms.md) only matters to systems with an [ORE store](ore.md#stores).

## Backing up

Copy two things:

- **The data directory**, which holds the database, your settings and the [keys](keys.md) you imported. Stop the server and any running command first: SQLite keeps recent changes in files beside the database. [Configuration](configuration.md#environment-variables) says where it is.
- **Your library**, under `ROM_DIRECTORY`. Include hidden files: an [ORE store](ore.md#stores), `.ore-store`, holds the data of every game that uses it.

Keys and some OREs are private: keep the backup to yourself.

If you lose the database, your ROMs are still fine: import the DATs again, set your preferences, then import your library's directory.

## Moving a library

Move the files first, then tell oxyROMon where they are:

```sh
oxyromon config --set ROM_DIRECTORY /new/path/to/Emulation
```

Paths are stored relative to that directory, so nothing has to be imported again.
The directory must exist.
A system with its own `ROM_DIRECTORY` needs its setting changed too, with `--system`.
