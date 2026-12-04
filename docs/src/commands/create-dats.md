# create-dats

Builds a DAT file from a directory, which oxyROMon or any other tool can then import.
Name and description default to the directory's name, and the version to the current date and time, No-Intro style.
Each file becomes a game named after the file without its extension, with all three checksums, computed in one read.
A file whose name is not valid UTF-8 is skipped with a warning, the DAT having no way to describe it.
A directory whose name is not valid UTF-8 is skipped the same way, its name being the one the DAT would give the system.

Files are hashed as they are and subdirectories are ignored, with two exceptions.
A WUX is listed as the WUD it holds, decompressed as it is hashed, so the DAT matches the disc in either format.
A Wii U title's folder, found by its TMD, becomes one game whose ROMs are its files, as No-Intro lists updates and DLC.
Otherwise, use original, uncompressed files if you plan to import the DAT and then convert or export its ROMs.

```text
{{#include help/create-dats.txt}}
```
