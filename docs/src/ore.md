# ORE

ORE is oxyROMon's own format, one container for every system, specified as ORE 1.0 in [crates/ore-rs/SPEC.md](https://github.com/alucryd/oxyromon/blob/develop/crates/ore-rs/SPEC.md) with conformance vectors: an ORE this version writes opens in every later one.

An ORE holds a GameCube, Wii, Wii U, PlayStation 2, PlayStation 3, PSP, Xbox or Xbox 360 disc, a Wii U eShop title, a PlayStation Network package with its license when it has one, a 3DS card, a cartridge's ROM, a floppy's image, or a CD or a Dreamcast GD-ROM as its cue sheet and tracks, an ORE a disc.

## Why ORE

- **Smaller than the format each system uses today**, CHD, RVZ or 7z, without dropping a byte: an ORE gives back the original, byte for byte, matching the DAT.
  It knows the media it holds, and rebuilds what a disc can be computed from rather than storing it: a CD's sync, headers, EDC and ECC, a GameCube or Xbox disc's filler, a GD-ROM's generated area, a ROM's padding.
- **Even smaller in a [store](#stores)**, where what regional versions, revisions, a game's discs or its updates share is kept once.
- **It checks itself**: each ORE carries the hashes of what it holds, so it is known without decoding it, and a store carries parity that [`check-roms`](commands/check-roms.md) repairs from.
- **One file a game**, a CD's cue sheet and tracks included, which every ROM of the game points to.
- **No key needed to read one**: a Wii U disc or title is stored decrypted, with what encrypts it back, so it compresses and still exports as the original.
  Compressing a Wii ISO needs the Wii common key, as RVZ does.

## How small

Measured in November 2026 on test sets of verified dumps, every ORE checked back byte for byte, with the default `stream` profile unless said otherwise.
A store's figure is for a whole set in one store, against the same set in the other format.

| System                                       | An ORE a game                                                | In a store                                   |
| -------------------------------------------- | ------------------------------------------------------------ | -------------------------------------------- |
| PlayStation, 68 discs                        | 10-15% under CHD                                             | 26-29% under CHD, before parity              |
| Saturn, Mega CD, PC Engine CD, Neo Geo CD    | 3.6-13.3% under CHD; audio-heavy discs tie                   |                                              |
| PlayStation 2, 52 DVDs                       | 4-9% under CHD; CDs 5-9%                                     | 16-20% under CHD                             |
| PSP, 26 UMDs                                 | 10.8-12.8% under CHD                                         |                                              |
| Dreamcast, 29 GD-ROMs                        | 14-19% under CHD                                             | 38% under CHD                                |
| GameCube, Wii                                | 0.3-22% under RVZ, 4.5-24% with `archive` and LZMA2          | 29-31% under standalone OREs, two-disc sets  |
| Xbox                                         | 6% under CHD, 2% under 7z                                    |                                              |
| Wii U                                        | a disc 16.8% under its WUA; updates and DLC 29-39% under 7z  | 78.4 GB of discs and titles in 10.5 GB       |
| 3DS, 13 cards                                |                                                              | 22% under 7z, a game's second version 1-8%   |
| Game Boy, Color, Advance                     | ties 7z                                                      | 11-34% under 7z                              |
| Nintendo 64, Mega Drive, DS                  | ties 7z, DS 2.8% over                                        | 0.5% (DS) to 42.7% (N64) under 7z            |
| NES, SNES and 19 more cartridge systems      | ties 7z                                                      | 22% under 7z, SNES 25%, NES 18%              |

### A whole library

A test library of verified dumps, nearly all of it OREs, a store a system, in December 2026: 1.93 TB of original images in 898 GB on disk, parity included, a few stores not yet compacted.
The last column is what each store saves against the same OREs standalone, which is what regional versions, revisions and a game's discs sharing their data are worth.
How much there is to share is in the two columns before: the releases a title, regions and revisions counted, the title being a release's name without its tags, and the share of OREs that are a disc of a game of several.

| System | OREs | Releases a title | Discs of multi-disc games | Original | On disk | Of the original | Store against standalone |
| --- | --: | --: | --: | --: | --: | --: | --: |
| Wii U, discs, updates and DLC | 45 | 1.67 |  | 646.2 GB | 148.7 GB | 23% | −7% |
| PlayStation 3 | 933 | 1.12 |  | 440.8 GB | 331.2 GB | 75% | −12% |
| PlayStation 2 | 50 | 1.02 | 16% | 189.3 GB | 116.5 GB | 62% | −10% |
| Wii | 36 | 1.03 |  | 188.3 GB | 81.5 GB | 43% | −11% |
| GameCube | 63 | 1.04 | 35% | 92.0 GB | 44.5 GB | 48% | −18% |
| 3DS | 44 | 1.05 |  | 76.2 GB | 31.7 GB | 42% | −30% |
| Xbox 360 | 7 | 1.00 | 71% | 55.8 GB | 35.4 GB | 64% | −22% |
| PlayStation | 76 | 1.06 | 46% | 47.7 GB | 16.9 GB | 35% | −20% |
| Xbox | 5 | 1.00 |  | 39.1 GB | 27.2 GB | 69% |  |
| Dreamcast | 29 | 1.06 | 55% | 34.8 GB | 10.1 GB | 29% | −32% |
| PSP | 26 | 1.04 | 8% | 28.5 GB | 18.3 GB | 64% | −6% |
| Game Boy Advance | 2,638 | 1.38 |  | 22.7 GB | 6.1 GB | 27% | −38% |
| Nintendo 64 | 831 | 1.75 |  | 13.8 GB | 5.4 GB | 39% | −47% |
| DS | 89 | 1.00 |  | 10.7 GB | 4.8 GB | 45% | −12% |
| Saturn | 18 | 1.00 | 39% | 9.2 GB | 5.4 GB | 59% | −8% |
| SNES | 3,003 | 1.39 |  | 4.6 GB | 1.9 GB | 41% | −28% |
| Amiga | 2,664 | 1.17 |  | 4.6 GB | 2.6 GB | 57% |  |
| Game Boy Color | 1,315 | 1.26 |  | 2.0 GB | 0.5 GB | 23% | −19% |
| Mega Drive | 1,470 | 1.31 |  | 1.9 GB | 0.6 GB | 34% | −29% |
| NES | 2,201 | 1.31 |  | 0.5 GB | 0.2 GB | 35% | −13% |

A store saves the most where a title comes in several releases, as the cartridge systems do, or a game on several discs, as the Dreamcast's and the PlayStation's: a library of one release a title, all on one disc, sees less of it.
Sister versions released under different names count as two titles here, though they share nearly everything, which is much of the 3DS's figure.
A Wii U disc's original is its 25 GB WUD, mostly unused, which flatters its figure; much of a PS3 disc is already compressed, which sinks its.
The Xbox and Amiga stores hold about one release a title on one disc, so they save nothing past their parity, and so do the smallest cartridge systems, where 64 KiB of parity a segment weighs more than what their ROMs share.

Reading is cheap: a GameCube disc decodes faster from a `stream` ORE than from its RVZ.
`archive` and LZMA2 are smaller and slower to read, for what you keep rather than play.

## Playing OREs

Emulators read OREs through smelt, ORE's reader library under MIT OR Apache-2.0, in [`crates/smelt-rs`](https://github.com/alucryd/oxyromon/tree/develop/crates/smelt-rs).
These libretro cores read them, from their `feat/ore` branches:

| System                                   | Cores                                  |
| ---------------------------------------- | -------------------------------------- |
| PlayStation                              | Beetle PSX, Beetle PSX HW              |
| PlayStation 2                            | ParaLLEl PS2, PCEE2                    |
| PlayStation 3                            | RPCS3                                  |
| PSP                                      | PPSSPP                                 |
| GameCube, Wii                            | Dolphin                                |
| Wii U                                    | Cemu                                   |
| 3DS                                      | Azahar                                 |
| DS                                       | melonDS DS                             |
| Nintendo 64                              | ParaLLEl N64                           |
| NES                                      | Mesen                                  |
| SNES                                     | Mesen-S                                |
| Game Boy, Game Boy Color, Game Boy Advance | SameBoy, mGBA                        |
| Virtual Boy                              | Beetle VB                              |
| Pokémon Mini                             | PokeMini                               |
| Master System, Game Gear, Mega Drive, Mega CD | Genesis Plus GX, PicoDrive        |
| Saturn                                   | Beetle Saturn                          |
| Dreamcast                                | Flycast                                |

The [ORE cores](https://github.com/alucryd/oxyromon/actions/workflows/ore_cores.yml) workflow builds them for Linux x86_64 against the latest smelt; each run's artifacts hold the cores, and `ore-core-info` their `.info` files with `ore` added, which RetroArch needs to offer a core an ORE.
Put the `.so` files in RetroArch's cores directory and the `.info` files in its info directory; updating the core info files from RetroArch's online updater overwrites them.

For any other emulator, [`export-roms`](commands/export-roms.md) what you play: an ORE, thin or not, exports as the files it holds to `ORIGINAL`, `7Z` and `ZIP`, and as its ISO or cue sheet and tracks to `ISO` and `CHD`.

## Using ORE

Set `PREFER_FORMAT` to `ORE` to convert games as they are imported, or [`convert-roms --format ORE`](commands/convert-roms.md) a library already there; `convert-roms` lists what converts to and from ORE.
`ORE_COMPRESSION_ALGORITHM` and `ORE_PROFILE` trade size for reading speed: see [Formats](formats.md#settings).

Importing a CD ORE needs every track it holds to match the DAT; when its cue sheet is not the DAT's, import the DAT's, and it goes into the ORE in its place, its metadata alone written again.

## Stores

With `ORE_STORE` on for a system, `convert-roms --format ORE` puts its OREs' chunks in one store, `.ore-store` in the system's directory, and each game becomes a thin ORE naming its chunks there.
A chunk that regional versions, revisions or a game's discs share is stored once, with Reed-Solomon parity that [`check-roms`](commands/check-roms.md) repairs from.
On the Game Boy libraries this was 11-34% under their 7z files, against about the same as 7z an ORE a game.

ISOs and cartridge ROMs, loose or in an archive, are written straight into the store, compressed once.
A game is checked and its original replaced once its batch is committed: the whole run's with `ORE_STORE_BATCH` at `run`, each game's with `game`, which writes far more as the store's last segment is copied each time.
A run that fails before leaves the originals and the database as they were.
CD games and CHDs are converted to standalone OREs first, then attached, which takes about twice as long.

Turning `ORE_STORE` off makes the run's OREs standalone again.
A store no game uses any more, once `convert-roms` has taken a system's last thin ORE out of it, to another format or standalone, is deleted; one with an ORE beneath its directory that cannot be read is kept, as that ORE may still need its chunks.

With `GROUP_SUBSYSTEMS` on, systems sharing a directory share its store, and its settings, `ORE_STORE`, `ORE_STORE_PARITY`, `ORE_STORE_BATCH` and `ORE_PROFILE`, are those of the base system, the one named as the directory is (`Nintendo - Wii U` for `Nintendo - Wii U (Digital) (CDN)`); a subsystem without its base system imported keeps its own.

A thin ORE reads only beneath its store's directory, which `sort-roms`' folders are; `export-roms --format ORE` detaches it.

### Maintaining a store

- [`check-roms`](commands/check-roms.md) checks a store whole, repairs what its parity covers, and reports its chunk count, what its dedup saved and what its parity costs.
- [`purge-roms`](commands/purge-roms.md) leaves the chunks of purged games in the store.
- [`compact-roms`](commands/compact-roms.md) drops the chunks no game uses any more, packs small groups together, and reseals segments with the current `ORE_STORE_PARITY`.
