# ORE

ORE is oxyROMon's own format, one container for every system, specified as ORE 1.0 in [crates/ore-rs/SPEC.md](https://github.com/alucryd/oxyromon/blob/develop/crates/ore-rs/SPEC.md) with conformance vectors: an ORE this version writes opens in every later one.

An ORE holds one of these:

- **A disc:** a GameCube, Wii, Wii U, PlayStation 2, PlayStation 3, PSP, Xbox or Xbox 360 image, or a CD or Dreamcast GD-ROM with its cue sheet and tracks. A game on several discs has one ORE per disc.
- **A cartridge or card:** its ROM, for every cartridge system [`convert-roms`](commands/convert-roms.md) lists, 3DS cards included, a [PS Vita](vita.md) game card's dump, and a [Switch](switch.md) game card's XCI or an NSP.
- **A floppy:** an Amiga or Atari ST IPF, or a Famicom Disk System or 64DD disk.
- **A download:** a Wii U or [3DS](3ds.md#eshop-titles) eShop title, or a PlayStation Network package with its license when it has one.

A game of several ROMs or floppies is a single ORE, as an archive would hold them.

## Why ORE

- **Smaller than the format each system uses today**, CHD, RVZ or 7z, without dropping a byte: an ORE gives back the original, byte for byte, matching the DAT.
  It knows the media it holds, and rebuilds what a disc can be computed from rather than storing it: a CD's sync, headers, EDC and ECC, a GameCube or Xbox disc's filler, a GD-ROM's generated area, a ROM's padding.
- **Even smaller in a [store](#stores)**, where what regional versions, revisions, a game's discs or its updates share is kept once.
- **It checks itself**: each ORE carries the hashes of what it holds, so it is known without decoding it, and a store carries parity that [`check-roms`](commands/check-roms.md) repairs from.
- **One file a game**, a CD's cue sheet and tracks included, which every ROM of the game points to.
- **No key needed to read one**: a Wii U disc or title is stored decrypted, with what encrypts it back, so it compresses and still exports as the original.
  Compressing a Wii ISO needs the Wii common key, as RVZ does.

## How small

### Against today's formats

Each game as one ORE, against the same games in the format each system is usually kept in, measured in November 2026 on test sets of verified dumps, every ORE checked back byte for byte.
ORE's defaults throughout: the `stream` profile, Zstandard for discs and LZMA2 for cartridges.

| System           | Compared with | Test set           | An ORE a game  |
| ---------------- | ------------- | ------------------ | -------------: |
| Wii U            | WUA           | 10 discs           | 16.8% smaller  |
| Wii U            | 7z            | 6 updates, 1 DLC   | 33.9% smaller  |
| PlayStation 2    | CHD           | 52 DVDs            | 4.2% smaller   |
| GameCube         | RVZ           | 2 discs            | 13.6% smaller  |
| Wii              | RVZ           | 1 disc             | 0.3% smaller   |
| 3DS              | 7z            | 13 cards           | 16.7% larger   |
| PlayStation      | CHD           | 68 discs           | 11.1% smaller  |
| Xbox             | CHD           | 1 disc             | 6.0% smaller   |
| Dreamcast        | CHD           | 29 GD-ROMs         | 14.2% smaller  |
| PSP              | CHD           | 26 UMDs            | 10.8% smaller  |
| Game Boy Advance | 7z            | 2,635 ROMs         | 0.5% larger    |
| Nintendo 64      | 7z            | 828 ROMs           | 0.8% larger    |
| DS               | 7z            | 86 ROMs            | 2.8% larger    |
| Saturn           | CHD           | 18 discs           | 8.6% smaller   |
| PC Engine CD     | CHD           | 12 discs           | 9.3% smaller   |
| Mega CD          | CHD           | 9 discs            | 3.6% smaller   |
| SNES             | 7z            | 3,001 ROMs         | as large       |
| Game Boy Color   | 7z            | 1,310 ROMs         | 0.2% larger    |
| Mega Drive       | 7z            | 1,464 ROMs         | 0.1% larger    |
| Neo Geo CD       | CHD           | 5 discs            | 3.9% smaller   |
| NES              | 7z            | 2,201 ROMs         | 0.6% larger    |

An ORE a game is smaller than CHD, RVZ and WUA, as it rebuilds what a disc can be computed from rather than storing it, and about as large as 7z for a ROM, where there is nothing to rebuild.
A 3DS card compresses less with Zstandard than with 7z's LZMA2, and a store more than makes up for it: 13 cards in one were 22% smaller than their 7z files, and a cartridge system's ROMs in one 11% (Game Boy Color) to 43% (Nintendo 64) smaller than theirs.
`ORE_PROFILE` at `archive` and LZMA2 take a few percent more off, for what you keep rather than play: on the PlayStation, 16.5% smaller than CHD rather than 11.1%.

### A whole library

A test library of verified dumps in December 2026, nearly all of it OREs, a store a system: 2.52 TB of original images in 1.27 TB, parity included, counted as each store weighs once compacted.
The last column is what each store saves against the same OREs standalone: what regional versions, revisions and a game's discs sharing their data are worth.
How much there is to share is in the two columns before it: the releases a title, regions and revisions counted, a title being a release's name without its tags, and the share of OREs that are a disc of a game of several.

| System           |  OREs | Releases a title | Discs of multi-disc games | Original | Stored   | Of the original | Store against standalone |
| ---------------- | ----: | ---------------: | ------------------------: | -------: | -------: | --------------: | -----------------------: |
| Wii U            |    45 |             1.67 |                        0% | 646.2 GB | 148.1 GB |             23% |                    −7.8% |
| Switch           |   100 |             1.89 |                        0% | 589.0 GB | 373.5 GB |             63% |                    −9.2% |
| PlayStation 3    |   933 |             1.12 |                        0% | 440.8 GB | 330.0 GB |             75% |                   −12.7% |
| PlayStation 2    |    50 |             1.02 |                       16% | 189.3 GB | 115.9 GB |             61% |                   −10.6% |
| Wii              |    36 |             1.03 |                        0% | 188.3 GB |  81.1 GB |             43% |                   −10.8% |
| GameCube         |    63 |             1.04 |                       35% |  92.0 GB |  44.3 GB |             48% |                   −18.3% |
| 3DS              |    44 |             1.05 |                        0% |  76.2 GB |  31.3 GB |             41% |                   −30.4% |
| Xbox 360         |     7 |             1.00 |                       71% |  55.8 GB |  35.3 GB |             63% |                   −22.5% |
| PlayStation      |    76 |             1.06 |                       46% |  47.7 GB |  16.7 GB |             35% |                   −20.8% |
| Xbox             |     5 |             1.00 |                        0% |  39.1 GB |  26.0 GB |             66% |                    −0.7% |
| Dreamcast        |    29 |             1.06 |                       55% |  34.8 GB |  10.0 GB |             29% |                   −31.9% |
| PSP              |    26 |             1.04 |                        8% |  28.5 GB |  18.2 GB |             64% |                    −6.1% |
| Game Boy Advance | 2,638 |             1.38 |                        0% |  22.7 GB |   6.1 GB |             27% |                   −38.8% |
| Nintendo 64      |   831 |             1.75 |                        0% |  13.8 GB |   5.4 GB |             39% |                   −47.3% |
| DS               |    89 |             1.00 |                        0% |  10.7 GB |   4.8 GB |             45% |                   −12.3% |
| Saturn           |    18 |             1.00 |                       39% |   9.2 GB |   5.4 GB |             58% |                    −8.5% |
| PC Engine CD     |    12 |             1.09 |                        0% |   7.5 GB |   4.2 GB |             56% |                    −1.6% |
| Mega CD          |     9 |             1.00 |                        0% |   5.2 GB |   2.7 GB |             52% |                    −0.1% |
| Amiga            | 2,664 |             1.17 |                        0% |   4.6 GB |   2.6 GB |             57% |                    −1.0% |
| SNES             | 3,003 |             1.39 |                        0% |   4.6 GB |   1.9 GB |             41% |                   −28.7% |
| Game Boy Color   | 1,315 |             1.26 |                        0% |   2.0 GB |   0.5 GB |             23% |                   −19.8% |
| Mega Drive       | 1,470 |             1.31 |                        0% |   1.9 GB |   0.6 GB |             34% |                   −29.3% |
| Neo Geo CD       |     4 |             1.00 |                        0% |   1.8 GB |   1.0 GB |             55% |                    −0.0% |
| NES              | 2,201 |             1.31 |                        0% |   0.5 GB |   0.2 GB |             35% |                   −13.5% |

A store saves the most where a title comes in several releases, as the cartridge systems do, or a game on several discs, as the Dreamcast's and the PlayStation's: a library of one release a title, all on one disc, sees less of it, as the Xbox's, the Mega CD's and the Neo Geo CD's here.
Sister versions released under different names count as two titles here, though they share nearly everything, which is much of the 3DS's figure.
A Switch game's updates share the most with it, 27% less in a store than standalone, where its regional versions take 7% less.
A Wii U disc's original is its 25 GB WUD, mostly unused, which flatters its figure; much of a PS3 disc is already compressed, which sinks its.

Reading is cheap: a GameCube disc decodes faster from a `stream` ORE than from its RVZ.

## Playing OREs

Emulators read OREs through smelt, ORE's reader library under MIT OR Apache-2.0, in [`crates/smelt-rs`](https://github.com/alucryd/oxyromon/tree/develop/crates/smelt-rs).
For indexed OREs, smelt loads the file listing on the first tree request. Clones share a single copy of each path, and reading only the image skips the listing.
These libretro cores read them, from their `feat/ore` branches:

| System                                   | Cores                                  |
| ---------------------------------------- | -------------------------------------- |
| PlayStation                              | Beetle PSX, Beetle PSX HW              |
| PlayStation 2                            | ParaLLEl PS2, PCEE2                    |
| PlayStation 3                            | RPCS3                                  |
| PSP                                      | PPSSPP                                 |
| PS Vita                                  | Vita3K                                 |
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

The [ORE cores](https://github.com/alucryd/oxyromon/actions/workflows/ore_cores.yml) workflow builds them for Linux and Windows x86_64 against the latest smelt; each run's artifacts hold the cores, and `ore-core-info` their `.info` files with `ore` added, which RetroArch needs to offer a core an ORE.
Put the `.so` files, or on Windows the `.dll` files, in RetroArch's cores directory and the `.info` files in its info directory; updating the core info files from RetroArch's online updater overwrites them.

An emulator that reaches its files only through its own file layer (libretro's VFS on Android, PPSSPP's `FileLoader`, content URIs, HTTP) can read through it too, with smelt's `smelt_open_io`. A thin ORE opens that way too when the emulator also opens its store's files, by name, from the nearest `.ore-store` above it. smelt may call that file layer from its own read-ahead and precache threads, one call at a time; an emulator that must answer on its own thread turns both off. The [smelt README](https://github.com/alucryd/oxyromon/tree/develop/crates/smelt-rs#readme) has the details.

For any other emulator, [`export-roms`](commands/export-roms.md) what you play: an ORE, thin or not, exports as the files it holds to `ORIGINAL`, `7Z` and `ZIP`, and as its ISO or cue sheet and tracks to `ISO` and `CHD`.

## Using ORE

Set `PREFER_FORMAT` to `ORE` to convert games as they are imported, or [`convert-roms --format ORE`](commands/convert-roms.md) a library already there; `convert-roms` lists what converts to and from ORE.
`ORE_COMPRESSION_ALGORITHM` and `ORE_PROFILE` trade size for reading speed: see [Formats](formats.md#settings).

Importing a CD ORE needs every track it holds to match the DAT; when its cue sheet is not the DAT's, import the DAT's, and it goes into the ORE in its place, its metadata alone written again. When the DAT lists several cue sheets for the CD, the ORE keeps the one it holds, and the others stay beside it.

## Inspecting an ORE

The web UI's ROM info modal has an **ORE** section for a ROM stored in an ORE. It shows what the ORE records about itself: the writer, what it holds, its profile, codec and group size, whether it is thin (and in which store) or standalone, whether it has a file index, how its areas are stored (`wiiu`, `ncch`, `ps3` and `vita-pfs` areas hold decrypted data), the writer's steps and the hashes it recorded. MCP clients get the same details from `get_ore_details`, and `orers --info` prints them for any ORE.

The section also says when rebuilding the ORE today would change it:

- it is thin while the system keeps no store, or standalone while it does: `convert-roms --format ORE` moves it into or out of the store;
- its profile, or its codec when `ORE_COMPRESSION_ALGORITHM` is not `auto`, differs from the system's settings;
- a Switch dump or a 3DS eShop title is stored encrypted, and the keys that decrypt it are now imported;
- a 3DS card, DS or DSi card, PS Vita card or Switch dump has no file index, which a newer writer may add.

A rebuild picks up the rest: `convert-roms --format ORE --recompress`. Wii U and PS3 discs need keys of their own, so the section does not check whether they could be stored decrypted.

## Reading files inside an image

New OREs can include a compressed file index. An emulator can list paths and
read parts of a file without unpacking the game or parsing its filesystem.
Exporting or checking the image still uses the original bytes.

| Image | Files in the index |
| --- | --- |
| DS and DSi-enhanced | `data/`, `overlay/` and system files such as `arm9.bin` |
| 3DS with a plaintext or decrypted game partition | The game partition's `exefs/` and `romfs/` |
| PS Vita | The game partition, including `app/` and `license/`. A fully decrypted game omits its PFS metadata. |
| Switch | Decrypted sections under each NCA's name. Patched RomFS sections that require a base game are omitted. |

The writer skips the index if names are unsafe or the listing exceeds its
limits. Indexed entries sort by UTF-8 path, with each directory before its
children. When listing many files in one directory, the reader checks
their shared parent once and reuses that check for consecutive siblings.
Readers can ignore the index, but they must support the image's
area kinds, including `xts` for decrypted Switch headers and `sha256-ctr`
for regenerated hash tables. Without an index,
the reader can walk Wii U and Vita filesystems and [Switch](switch.md#formats)
NCAs whose headers and sections were stored decrypted. Each NCA has its own
directory containing `exefs/`, `logo/`, `pfs0/` or `romfs/`. Older Switch
OREs with encrypted headers need an index to list files. If an index is
damaged, tree access fails independently of image reads. Re-encoding from
the original dump rebuilds the listing.

When files move, the store can reuse their chunks. For example, reversing
1,024 files in a synthetic Switch ExeFS added 6,519 bytes to a store that
already held the original game. Small files can share a compression group,
so the first read may decode more than one file. During sequential reads
the reader limits how far it looks for the next group. See the
[file reuse benchmarks](https://github.com/alucryd/oxyromon/tree/develop/crates/ore-rs/bench/reuse)
for the costs of listing, reading and storing files.

## Stores

With `ORE_STORE` on for a system, `convert-roms --format ORE` puts its OREs' chunks in one store, `.ore-store` in the system's directory, and each game becomes a thin ORE naming its chunks there.

![Three releases of a game are thin OREs that all point into one store, which holds every chunk once, with parity. check-roms verifies and repairs the store, compact-roms drops the chunks no game uses, and export-roms detaches a game from it.](diagrams/store.svg)

A chunk that regional versions, revisions or a game's discs share is stored once, with Reed-Solomon parity that [`check-roms`](commands/check-roms.md) repairs from.
On the Game Boy libraries this was 11-34% under their 7z files, against about the same as 7z an ORE a game.

On DS, plaintext or decrypted 3DS, PS Vita and decrypted Switch file systems, the writer starts fresh chunks at both ends of each file extent.
A file can move when a translation grows or an alloy replaces a neighbouring file and still share its chunks with the original.
Even two Switch files sharing a 16-byte encryption block get separate chunks.
They can still compress together in one group.

A thin ORE takes space even when all of its chunks are already in the store.
Each stored chunk needs a length and a reference to its store ID. Games with
many tiny files can therefore have larger thin OREs than games with much
more data in fewer files. The [store ID experiment](https://github.com/alucryd/oxyromon/tree/develop/crates/ore-rs/bench/store-runs)
compares the space these references take on different games.

The writer only needs separate areas where the image is rebuilt differently, such as a 3DS hash table or a decrypted Vita PFS file.
Each decrypted Vita file needs its own mask. A Switch section keeps its counter continuous across hash tables and file boundaries.
All areas share the ORE's 16 MiB [metadata budget](https://github.com/alucryd/oxyromon/tree/develop/crates/ore-rs/bench/params).
If a Vita game needs more areas than the writer allows, it keeps the game encrypted so the original card can still be restored.
The writer limits the list of boundaries to 32 MiB per dump. If the list would grow larger, it skips those cuts and still preserves the original bytes.

ISOs and cartridge ROMs, loose or in an archive, are written straight into the store, compressed once.
With `ORE_STORE_BATCH` set to `run`, `convert-roms` commits the whole batch together.
With `game` it commits each game separately. Only after a commit does it check
the game and replace the original. A failure before that leaves the batch's
originals and database entries as they were.
CD games and CHDs are converted to standalone OREs first, then attached, which takes about twice as long.

Each commit rewrites both copies of the store index, even when all chunks
are shared. When adding chunks, the writer can also copy a small last segment
into the new one to save space on parity. That makes the bytes written much
larger than the space the games add. In the [store write benchmark](https://github.com/alucryd/oxyromon/tree/develop/crates/ore-rs/bench/write-cost),
two 3DS undubs added about 201 kB to the store. Committing them separately
wrote 20 MB to the store, compared with 10 MB in one batch.

Turning `ORE_STORE` off makes the run's OREs standalone again.
A store no game uses any more, once `convert-roms` has taken a system's last thin ORE out of it, to another format or standalone, is deleted; one with an ORE beneath its directory that cannot be read is kept, as that ORE may still need its chunks.

With `GROUP_SUBSYSTEMS` on, systems sharing a directory share its store, and its settings, `ORE_STORE`, `ORE_STORE_PARITY`, `ORE_STORE_BATCH` and `ORE_PROFILE`, are those of the base system, the one named as the directory is (`Nintendo - Wii U` for `Nintendo - Wii U (Digital) (CDN)`); a subsystem without its base system imported keeps its own.

A thin ORE reads only beneath its store's directory, which `sort-roms`' folders are; `export-roms --format ORE` detaches it.

### Maintaining a store

- [`check-roms`](commands/check-roms.md) checks a store whole, repairs what its parity covers, and reports its chunk count, what its dedup saved and what its parity costs.
- [`purge-roms`](commands/purge-roms.md) leaves the chunks of purged games in the store.
- [`compact-roms`](commands/compact-roms.md) drops the chunks no game uses any more, packs small groups together, and reseals segments with the current `ORE_STORE_PARITY`.
