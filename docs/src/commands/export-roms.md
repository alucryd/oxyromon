# export-roms

Like `convert-roms`, but writes copies to another directory and leaves your library untouched, so lossy formats are allowed.
It is meant for real hardware, through an EverDrive or an optical drive emulator.

An ORE, thin or not, exports as the files it holds to `ORIGINAL`, `7Z` and `ZIP`, as its ISO or cue sheet and tracks to `ISO` and `CHD`, and as a standalone ORE to `ORE`, a thin one detached from its store; `ORE` exports OREs only.
`PSV` writes a PS Vita VCI dump as a PSVgameSD one, as described in [PlayStation Vita](../vita.md#exporting-a-vci-dump-to-psv), and `NONPDRM` a PSVgameSD or VCI dump as a NoNpDrm folder, as described [there too](../vita.md#exporting-to-nonpdrm).
`ISO`, `WBFS`, `WUA` and `NUS` are described in [Formats](../formats.md#notes-per-format) and [Wii U](../wii-u.md).

Games and systems are selected by case-insensitive name with SQL `LIKE` wildcards (`%` and `_`) using `-g`/`--game` and `-s`/`--system`, and both flags can be repeated.
To target titles containing `%` or `_` unambiguously, pass `--game-exact <NAME>` instead; it matches the exact case-sensitive catalog title, cannot be combined with `--game`, and executes every matched game without prompting when repeated.

Pass `--strip-header` with `ORIGINAL`, `ZIP` or `7Z` to strip the system's DAT-declared header from exported ROMs while leaving your library untouched.
When a ROM's prefix matches every header rule, its header is removed; already-headerless ROMs are kept intact, and each exported ROM is verified against the DAT's unheadered size and hashes before being finalized.
Systems without a DAT-declared header are skipped with a warning.

```text
{{#include help/export-roms.txt}}
```
