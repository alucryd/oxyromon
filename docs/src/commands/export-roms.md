# export-roms

Like `convert-roms`, but writes copies to another directory and leaves your library untouched, so lossy formats are allowed.
It is meant for real hardware, through an EverDrive or an optical drive emulator.

An ORE, thin or not, exports as the files it holds to `ORIGINAL`, `7Z` and `ZIP`, as its ISO or cue sheet and tracks to `ISO` and `CHD`, and as a standalone ORE to `ORE`, a thin one detached from its store; `ORE` exports OREs only.
`PSV` writes a PS Vita VCI dump as a PSVgameSD one, as described in [PlayStation Vita](../vita.md#exporting-a-vci-dump-to-psv), and `NONPDRM` a PSVgameSD or VCI dump as a NoNpDrm folder, as described [there too](../vita.md#exporting-to-nonpdrm).
`ISO`, `WBFS`, `WUA` and `NUS` are described in [Formats](../formats.md#notes-per-format) and [Wii U](../wii-u.md), and `CIA` in [Nintendo 3DS](../3ds.md#exporting-to-cia).
`GDI` writes a game kept as a GDI set, loose, archived or in a CHD, to a folder named after the game, since GDI sets name their files alike across games: its sheet and tracks, without companion files such as `IP.BIN`; a CUE/BIN game is converted to GDI as [Formats](../formats.md#notes-per-format) describes.
`ISO`, `CSO`, `ZSO`, `RVZ` and `WBFS` skip GDI sets, even with `.iso` tracks.
A GDI game that cannot be exported to `GDI`, or to or from CHD, because a file is missing or corrupt, is skipped with a warning and the others are still exported.
A game held in several CHDs is skipped, whatever its system.
A CHD game with other loose ROMs beside its CHD, a GDI set's companion files aside, is not exported to `ORIGINAL`, `7Z` or `ZIP`: the export would lack them.

Games and systems are selected by case-insensitive name with SQL `LIKE` wildcards (`%` and `_`) using `-g`/`--game` and `-s`/`--system`, and both flags can be repeated.
To target titles containing `%` or `_` unambiguously, pass `--game-exact <NAME>` instead; it matches the exact case-sensitive catalog title, cannot be combined with `--game`, and executes every matched game without prompting when repeated.

Pass `--strip-header` with `ORIGINAL`, `ZIP` or `7Z` to strip the system's DAT-declared header from exported ROMs while leaving your library untouched.
When a ROM's prefix matches every header rule, its header is removed; already-headerless ROMs are kept intact, and each exported ROM is verified against the DAT's unheadered size and hashes before being finalized.
Systems without a DAT-declared header are skipped with a warning.

Pass `--patch` with `ORIGINAL`, `ZIP` or `7Z` to apply the patches imported with [`import-patches`](import-patches.md), for a flash cart or an emulator without softpatching.
An imported [alloy](../alloys.md) recipe is not a patch: `--patch` leaves it out.
A ROM's patches apply in the order they were imported, each to the previous one's output, as RetroArch applies `.ips`, `.ips1`, `.ips2`, and the result keeps the ROM's own name, a drop-in for the original; ROMs without patches export unchanged, and your library is untouched.
A disc held as a CHD, CSO, ZSO, RVZ, NSZ, WUX or ORE is patched once it is back to its plain image and tracks.
A BPS checks its source, and one made for the headerless ROM is applied to the ROM without its DAT-declared header, with a warning: the export does not put a header back, as a hack may change it.
IPS records nothing to check its source against, so it applies to the ROM as stored.
With `--strip-header` too, the header comes off after patching, which suits NES IPS hacks made for headered ROMs.
A patch may write at most four times its ROM's size plus 256 MiB, room for expansion hacks and disc translations, so that a malicious one cannot fill the disk.
When a patch fails, its ROM is not exported, nor is the rest of its game's archive, rather than exported unpatched under the same name, and the export carries on.

```text
{{#include help/export-roms.txt}}
```
