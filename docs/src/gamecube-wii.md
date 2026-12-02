# GameCube and Wii

GameCube and Wii discs are ISOs in Redump's DATs.
oxyROMon keeps them as ISO, RVZ or [ORE](ore.md), all lossless, and exports them to WBFS for a Wii.

| Format | For                                                               | Key needed to write it from a Wii ISO |
| ------ | ----------------------------------------------------------------- | ------------------------------------- |
| ISO    | the original, as the DAT lists it                                 |                                       |
| RVZ    | playing in Dolphin, which reads and writes the same RVZs          | the Wii common key                    |
| ORE    | the smallest, and Dolphin's ORE core plays it                     | the Wii common key                    |
| WBFS   | a Wii's USB loader, export only: it drops what the disc never reads | the Wii common key                  |

A GameCube disc needs no key at all, and reading an RVZ or an ORE never does: see [Keys](keys.md#wii-and-wii-u).

## RVZ

RVZ is Dolphin's format, and oxyROMon's RVZs are interchangeable with Dolphin's both ways, byte for byte with Zstandard, bzip2 or no compression.
`RVZ_COMPRESSION_ALGORITHM`, `RVZ_COMPRESSION_LEVEL` and `RVZ_BLOCK_SIZE` set it: see [Formats](formats.md#settings).

## ORE

An ORE regenerates the filler a disc is padded with rather than storing it, and in a [store](ore.md#stores) keeps what a game's discs and its regional versions share once.
On three test discs against RVZ at Zstandard 19 in 2 MiB blocks, an ORE was 0.3% to 22% under it, and 4.5% to 24% with `ORE_PROFILE` at `archive` and LZMA2.
It also decodes faster than that RVZ.
In a test library, 63 GameCube discs take 44.5 GB of 92 GB, and 36 Wii discs 81.5 GB of 188 GB, each system in one store: see [A whole library](ore.md#a-whole-library).

## WBFS

`export-roms --format WBFS` writes what `wit copy --wbfs` writes, for a Wii's USB loader: only what the disc points to, so it is no longer the original disc.
An RVZ exports to WBFS without a key and without decoding an ISO on the way; a Wii ISO needs the Wii common key.

## Playing

Dolphin plays ISO and RVZ, and its libretro core built with ORE plays ORE: see [Playing OREs](ore.md#playing-ores).
