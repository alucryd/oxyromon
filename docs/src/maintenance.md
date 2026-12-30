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

## Checking your files

```sh
oxyromon check-roms --all --report-only   # read everything, change nothing
```

[`check-roms`](commands/check-roms.md) reads your whole library, so it takes as long as your disk needs to.
Check before a backup rather than after, so that the copy is of good files.

If it finds damage, make sure you have a good copy of those files, then run it without `--report-only`: it moves them to `Trash`, and repairs [ORE stores](ore.md#stores) from their parity.
[Restoring files](#restoring-files) says how to replace them.

## Backing up

Stop the server and any running command first: SQLite keeps recent changes in files beside the database.
Then copy all of these, hidden files included:

| What | Where |
| --- | --- |
| Database, settings and [keys](keys.md) | The [data directory](configuration.md#environment-variables), whole |
| Your library | The global `ROM_DIRECTORY` |
| Systems kept elsewhere | Each system's own [`ROM_DIRECTORY`](configuration.md#directories), when it has one |
| ORE stores | `.ore-store`, hidden in the directory of each system using one. Its OREs can't be read without it |
| Update partitions of older WUAs | `.update-partitions`, hidden in the directory of a Wii U system |

These print the global directory, and one system's:

```sh
oxyromon config --get ROM_DIRECTORY
oxyromon config --system "%PlayStation 2" --get ROM_DIRECTORY
```

Copy the database and the library together: each describes the other as it was then.
Keys and some OREs are private, so keep the backup to yourself.

## Cleaning up

Nothing here can be undone.

### Before emptying Trash

- **Every disk is mounted**, those of systems with their own `ROM_DIRECTORY` included. `oxyromon config --get ROM_DIRECTORY` prints the directory you expect.
- **You know why each file is there.** Besides releases you discarded, `Trash` holds files that failed a check, files a new DAT dropped and the files of systems you removed.
- **You have a good copy of each file that failed a check**, if you want the game back.
- **Your backup is recent**, and was made before the files went to `Trash`.

`purge-roms` then lists the files and asks before deleting them:

```sh
oxyromon purge-roms --trash
```

### Files deleted by hand

This makes the database forget them. It deletes no ROM, and keeps the records of a `ROM_DIRECTORY` that is missing or empty, as when its disk isn't mounted:

```sh
oxyromon purge-roms --missing
```

### ORE stores

Purging or converting games leaves chunks behind in a system's [store](ore.md#stores). This deletes them:

```sh
oxyromon compact-roms --all
```

## Restoring files

What to do depends on why the file is gone:

| What happened | What to do |
| --- | --- |
| **Sorting** sent a release to `Trash` | Change the setting that sent it there and [sort again](sorting.md#bringing-a-file-back-from-trash). Nothing to import |
| **A check** moved a damaged file to `Trash` | [Replace it](#replacing-a-damaged-file) with a good copy |
| **A new DAT** dropped it | [Import `Trash` again](#when-new-dats-come-out) once every DAT is up to date |
| **You removed its system** | [Add the system back](#bringing-back-a-removed-system) |
| **`Trash` was emptied** | Import it from your backup, as any new file |

### Replacing a damaged file

A file that failed its check no longer counts as its game's, so the game reads as missing it. Import a good copy:

```sh
oxyromon import-roms --system "%Game Boy" /path/to/good-copy.zip
```

The damaged file stays in `Trash` until you [empty it](#before-emptying-trash).

An archive goes to `Trash` whole, good ROMs included. If you have no better copy of those, `--force` takes them back:

```sh
oxyromon import-roms --force "/path/to/Emulation/Nintendo - Game Boy/Trash/archive.zip"
```

### Bringing back a removed system

[`purge-systems`](commands/purge-systems.md) leaves the files in the system's `Trash`. The system's settings went with it. Until you empty `Trash`, import the DAT, set the settings again, its own `ROM_DIRECTORY` first, then import the files and sort:

```sh
oxyromon import-dats "Nintendo - Game Boy.dat"
oxyromon import-roms --force "/path/to/Emulation/Nintendo - Game Boy/Trash"
oxyromon sort-roms --system "%Game Boy"
```

## After an interruption

Run the same command again: files already done are kept, and the rest is picked up.
If something still looks wrong after a crash or a power cut:

| Interrupted | What can be left | What to do |
| --- | --- | --- |
| `import-roms` | A file in your library the database doesn't list | Import the system's directory: files already listed are skipped |
| `sort-roms`, `check-roms` | A file moved but still listed at its old place | Run `purge-roms --missing`, then import the system's directory and its `Trash` |
| `convert-roms` | The original beside the converted file, or an unfinished file, a `.part` or in a `.tmp` folder | Check the system, then look for them with `purge-roms --foreign`, or by hand in a system's own `ROM_DIRECTORY` outside the global one |
| `purge-roms` | Files not deleted yet | Run it again |

```sh
oxyromon import-roms "/path/to/Emulation/Nintendo - Game Boy"
oxyromon check-roms --system "%Game Boy" --report-only
```

`purge-roms --foreign` lists **every** file oxyROMon doesn't know under the global `ROM_DIRECTORY`, saves and notes included. It also looks in a system's own directory when that is inside the global one, and nowhere else. Read the list before you answer yes.

### If you lose the database

Your ROMs are still fine. Without a backup of the data directory, import your DATs and keys, set your preferences, then import your library's directory:

```sh
oxyromon import-dats /path/to/dats/*.dat
oxyromon import-keys /path/to/prod.keys    # for the systems that need them
oxyromon import-roms /path/to/Emulation
oxyromon sort-roms --all
```

## Moving a library

Move the files first, then tell oxyROMon where they are:

```sh
oxyromon config --set ROM_DIRECTORY /new/path/to/Emulation
```

Paths are stored relative to that directory, so nothing has to be imported again.
The directory must exist.
A system with its own `ROM_DIRECTORY` needs its setting changed too, with `--system`.
