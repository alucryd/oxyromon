# export-roms

Like `convert-roms`, but writes copies to another directory and leaves your library untouched, so lossy formats are allowed.
It is meant for real hardware, through an EverDrive or an optical drive emulator.

An ORE, thin or not, exports as the files it holds to `ORIGINAL`, `7Z` and `ZIP`, as its ISO or cue sheet and tracks to `ISO` and `CHD`, and as a standalone ORE to `ORE`, a thin one detached from its store; `ORE` exports OREs only.
`ISO`, `WBFS`, `WUA` and `NUS` are described in [Formats](../formats.md#notes-per-format) and [Wii U](../wii-u.md).

```text
{{#include help/export-roms.txt}}
```
