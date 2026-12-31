# purge-roms

Forgets missing files, and **permanently deletes** the files you no longer want. There is no undo.

| Option | What it finds | What happens |
| --- | --- | --- |
| `--missing` | Files the database lists that are gone from disk | Forgotten |
| `--orphan` | Tracked files no game uses, outside `Trash` | Deleted from disk and forgotten |
| `--trash` | Tracked files in every `Trash` directory, the ROM directory's own included | Deleted from disk and forgotten |
| `--foreign` | Every file under the global `ROM_DIRECTORY` that oxyROMon doesn't track, **including files that aren't ROMs**, such as saves, manuals and notes | Deleted from disk |

```sh
oxyromon purge-roms --missing    # forgets the files that are gone, deletes no ROM
oxyromon purge-roms --trash      # lists the files, then asks
```

Go through [Before emptying Trash](../maintenance.md#before-emptying-trash) first.

Each prompt lists what is about to be deleted. Its default answer is No, so pressing Enter keeps the files. `--yes` skips the prompts.

A file in a `Trash` directory is never an orphan: only `--trash` deletes it, or `--foreign` if the database doesn't list it.
When a folder in a `ROM_DIRECTORY` is a symlink that leads nowhere, as when its disk is not mounted, `--missing` keeps the files behind it and warns about it. If they are gone for good, put an empty folder in the symlink's place and run it again.
`--missing` keeps the files of a `ROM_DIRECTORY` that is missing or empty, as when its disk is not mounted, and warns about it.
When the global one is, it also keeps those of systems with their own: some of their files may still be in the global directory. If you no longer use it, set the global `ROM_DIRECTORY` to a directory you do.
Directories left empty are deleted, except the ROM, system and `Trash` directories and symlinks.
An ORE store's files are never foreign; the chunks of games purged stay in it until `compact-roms`, and the store is deleted once its last game is purged.
Every option also deletes legacy `.update-partitions` entries once no WUA in the database references them, keeping them all if any WUA cannot be read.
A file that another run moved, imported or gave to a game while `--orphan`, `--trash` or `--foreign` waited for your answer is kept.
Every delete is committed the moment it lands: when some files can't be deleted, the others still go, the command then fails and names those that remain, and running `purge-roms` again resumes with the files that have yet to go.

```text
{{#include help/purge-roms.txt}}
```
