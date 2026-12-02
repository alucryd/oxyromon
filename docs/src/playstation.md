# PlayStation, PlayStation 2 and PSP

Redump lists PlayStation discs and PlayStation 2 CDs as cue sheets and their tracks, PlayStation 2 DVDs and PSP UMDs as ISOs.
oxyROMon keeps them as their originals, CHD or [ORE](ore.md), and PSP and PlayStation 2 ISOs as CSO or ZSO too; none of them needs a key.
The PlayStation 3 has [a page of its own](ps3.md).

| Format   | For                                                                                      |
| -------- | ---------------------------------------------------------------------------------------- |
| CUE/BIN, ISO | the originals, as the DAT lists them                                                 |
| CHD      | playing in almost every emulator: one file a disc, its tracks included                   |
| ORE      | the smallest: one file a disc, smaller still in a store, played by the ORE cores         |
| CSO, ZSO | PSP and PlayStation 2 ISOs, for PPSSPP, a PSP or OPL; ZSO is the quicker to read         |
| ISO export | OPL on a PlayStation 2, from a CD game too                                             |

## CHD

`CHD_CD_*` settings apply to CDs and `CHD_DVD_*` ones to DVDs and UMDs: see [Formats](formats.md#settings).
With `CHD_PARENTS` on, a game's other discs serve as a CHD's parents, which needs the playlists [`generate-playlists`](commands/generate-playlists.md) writes.

## ORE

An ORE rebuilds what a CD sector can be computed from, its sync, header, EDC and ECC, rather than storing it, and codes XA audio and STR video as what they are; on a PlayStation 2 DVD it codes the audio it finds by its headers as audio.
Against CHD, measured on test sets of verified dumps:

| System                         | An ORE a disc       | One store            |
| ------------------------------ | ------------------- | -------------------- |
| PlayStation, 68 discs          | 10-15% under CHD    | 26-29% under CHD     |
| PlayStation 2, 52 DVDs         | 4-9% under CHD      | 16-20% under CHD     |
| PlayStation 2 CDs              | 5-9% under CHD      |                      |
| PSP, 26 UMDs                   | 10.8-12.8% under CHD |                     |

In a test library, 76 PlayStation discs take 16.9 GB of 47.7 GB, 50 PlayStation 2 discs 116.5 GB of 189.3 GB, and 26 PSP UMDs 18.3 GB of 28.5 GB, each system in one store: see [A whole library](ore.md#a-whole-library).

## Multi-disc games

[`generate-playlists`](commands/generate-playlists.md) writes an M3U for each multi-disc game, so RetroArch can swap discs; run it again after `convert-roms`.

## Exporting for real hardware

`export-roms --format ISO` writes ISOs for OPL on a PlayStation 2, a CD game's ISO holding its first track's 2048-byte data sectors, as bchunk writes it; a multi-track game keeps only that track.
`export-roms --format CSO` or `ZSO` writes what a PSP's or OPL's loader reads.

## Playing

The PlayStation's Beetle PSX, the PlayStation 2's ParaLLEl PS2 and PCEE2, and the PSP's PPSSPP play OREs in their builds with ORE: see [Playing OREs](ore.md#playing-ores).
