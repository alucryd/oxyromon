# purge-roms

Forgets ROM files that went missing or that no ROM references, and deletes the files in every `Trash` directory, the ROM directory's own included.
A file in a `Trash` directory is never an orphan: only `--trash` deletes it.
`--missing` keeps the files of a `ROM_DIRECTORY` that is missing or empty, as when its disk is not mounted, and warns about it.
`--foreign` deletes files in the ROM directory that the database doesn't know.
Directories left empty are deleted, except the ROM, system and `Trash` directories.
An ORE store's files are never foreign; the chunks of games purged stay in it until `compact-roms`, and the store is deleted once its last game is purged.
`purge-roms` also deletes legacy `.update-partitions` entries once no WUA in the database references them, keeping them all if any WUA cannot be read.
A file that another run moved, imported or gave to a game while `--orphan`, `--trash` or `--foreign` waited for your answer is kept.
Every delete is committed the moment it lands: when one fails, the files already deleted stay forgotten, only the failing file is reported, and running `purge-roms` again resumes with the files that have yet to go.

```text
{{#include help/purge-roms.txt}}
```
