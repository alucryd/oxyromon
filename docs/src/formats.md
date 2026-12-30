# Formats

oxyROMon keeps original and lossless formats in your library, and [`convert-roms`](commands/convert-roms.md) switches between them.
Lossy and console-specific formats are for [`export-roms`](commands/export-roms.md), which writes copies elsewhere.
Set `PREFER_FORMAT` and imported ROMs are converted to it as they come in.

| Format                                | Import and check | Convert | Export | Backend                                                      |
| ------------------------------------- | :--------------: | :-----: | :----: | ------------------------------------------------------------ |
| Original files                        | ✔                | ✔       | ✔      |                                                              |
| 7Z, ZIP                               | ✔                | ✔       | ✔      | [sevenz-rust2](https://crates.io/crates/sevenz-rust2), [zip](https://crates.io/crates/zip) |
| CHD                                   | ✔                | ✔       | ✔      | chd-rs                                                       |
| CSO, ZSO                              | ✔                | ✔       | ✔      | xso-rs                                                       |
| NSZ                                   | ✔                | ✔       | ✔      | nsz-rs                                                       |
| [ORE](ore.md)                         | ✔                | ✔       | ✔      | ore-rs                                                       |
| RVZ                                   | ✔                | ✔       | ✔      | rvz-rs                                                       |
| WBFS                                  |                  |         | ✔      | wbfs-rs                                                      |
| [WUX](wii-u.md) (Wii U)               | ✔                | ✔       | ✔      | wux-rs                                                       |
| [WUA](wii-u.md#wua) (Wii U)           |                  |         | ✔      | wux-rs                                                       |
| [NUS folder](wii-u.md#nus) (Wii U)    |                  |         | ✔      | wux-rs                                                       |
| GDI                                   | ✔                | ✔       | ✔      | chd-rs, gdi-rs                                               |
| ISO (from CUE/BIN)                    |                  |         | ✔      |                                                              |
| [CIA](3ds.md#exporting-to-cia)        | ✔                |         | ✔      | cia-rs                                                       |
| [JB folders](ps3.md) (PS3)            | ✔                | ✔       |        | ird-rs, from IRD files                                       |
| [PSV, VCI](vita.md) (PS Vita)         | ✔                |         |        | psv-rs                                                       |
| [NUP](switch.md#nup) (Switch, Switch 2) | ✔              |         |        | nup-rs                                                       |
| BPS, IPS, XDELTA patches              | ✔                |         |        | xps-rs, xdelta-rs                                            |

The crates without a link are oxyROMon's own, in [`crates/`](https://github.com/alucryd/oxyromon/tree/develop/crates).
Each began as a port of the tool oxyROMon used to run: chdman, ctrtool, maxcso, nsz, gdidrop, Flips, xdelta3, Dolphin's and wit.
wux-rs instead follows wudd and Cemu, as oxyROMon never ran a tool for the Wii U, ird-rs ps3-disc-dumper's IRDs, and nup-rs the NUP specification.
Each also installs as a standalone command-line tool, as `cargo install chd-rs`.

## Notes per format

Which format suits which system is on the [GameCube and Wii](gamecube-wii.md), [Wii U](wii-u.md), [Nintendo 3DS](3ds.md), [PlayStation, PS2 and PSP](playstation.md) and [PlayStation 3](ps3.md) pages.

**NSZ.**
Your Switch keys are only needed to compress NSPs that contain NCAs: see [Keys](keys.md).
Importing, checking and decompressing NSZs never need them.

**RVZ.**
RVZ files are interchangeable with Dolphin's in both directions, and with Zstandard, bzip2 or no compression, the same byte for byte.
Compressing a Wii ISO to RVZ needs the Wii common key, which oxyROMon does not ship: [`import-keys`](keys.md) stores it.
Reading an RVZ, or rewriting one, needs no key, and neither does a GameCube disc.

**WBFS.**
WBFS files are those `wit copy --wbfs` writes: only what the disc points to is kept, so a WBFS is no longer the original disc, which is why it is an export format only.
Exporting an RVZ to WBFS needs no key and decodes no ISO on the way; exporting a Wii ISO needs the Wii common key, as compressing it to RVZ does.

**ISO.**
Exporting to `ISO` targets OPL on the PlayStation 2.
It turns CUE/BIN CD games into an ISO of the first track's 2048-byte data sectors, as bchunk does, keeping only that track for multi-track games.

**GDI.**
Converting a Dreamcast GDI set to CHD puts its tracks in one CHD, named after the game, beside its `.gdi` sheet, which stays loose with any other file of the set, such as `IP.BIN`.
A set is skipped with a warning when its sheet is damaged, when a track that the sheet lists is not beside it under that name or starts before the end of the previous one, or when its DAT lists a CUE sheet too.
A track that another game lists too is kept until that game is converted as well.
A set in a 7Z or ZIP is converted too when that archive holds all of it: the sheet and the other files are extracted beside the CHD, where `ORIGINAL` would put them, and the set is skipped when one of these files is already there.
For archives of games whose files have the same names, such as `IP.BIN`, set [`GAME_SUBFOLDERS`](directory-layout.md) to `always` and run [`sort-roms`](commands/sort-roms.md) first: `multiple` gives an archive a folder only when it is a disc of a game of several.
Converting to `7Z` or `ZIP` packs the tracks of the CHD, the sheet and the other files in one archive, once they match the DAT: `--no-check` skips that only for the other files.
It skips the set when an archive of the game's name is already there, when one of its ROMs is missing, and when only some of its files are in `Trash`.
`ORIGINAL` writes the tracks back beside the sheet, also from a CHD made from CUE/BIN, once they match the DAT: `--no-check` does not skip that.
It skips the set when a file there already has a track's name: for games whose tracks have the same names, set [`GAME_SUBFOLDERS`](directory-layout.md) to `multiple` or `always` and run [`sort-roms`](commands/sort-roms.md) first.
The discs of one game share a folder whatever that setting, so when their files have the same names only one of the discs can be loose, or in a CHD made from an archive, at a time.

**Zstandard archives** are opt-in.
They compress much faster than LZMA2 at a comparable size, but almost nothing else reads them.
7-Zip, emulators and Windows Explorer cannot open a Zstandard `.7z` or `.zip`, so keep them for archival rather than for a library you play from.

## Settings

| Setting                           | Description                                                                                              | Default   |
| --------------------------------- | -------------------------------------------------------------------------------------------------------- | --------- |
| `PREFER_FORMAT`                   | Format imported ROMs are converted to: `ORIGINAL`, `7Z`, `CHD`, `CSO`, `JB`, `NSZ`, `ORE`, `RVZ`, `WUX`, `ZIP`, `ZSO`; arcade systems take only `ORIGINAL` and `ZIP` |           |
| `CHD_PARENTS`                     | Use the other discs of a game as CHD parents, which needs playlists to have been generated              | `false`   |
| `CHD_CD_HUNK_SIZE`                | CHD hunk size in bytes for CDs, `16` to `1048576`                                                        | auto      |
| `CHD_CD_COMPRESSION_ALGORITHMS`   | Up to 4 CHD codecs for CDs: `none`, `cdfl`, `cdlz`, `cdzl`, `cdzs`                                       | auto      |
| `CHD_DVD_HUNK_SIZE`               | CHD hunk size in bytes for DVDs, `16` to `1048576`                                                       | auto      |
| `CHD_DVD_COMPRESSION_ALGORITHMS`  | Up to 4 CHD codecs for DVDs: `none`, `flac`, `huff`, `lzma`, `zlib`, `zstd`                              | auto      |
| `CHD_HD_HUNK_SIZE`                | CHD hunk size in bytes for hard disks, `16` to `1048576`                                                 | auto      |
| `CHD_HD_COMPRESSION_ALGORITHMS`   | Up to 4 CHD codecs for hard disks: `none`, `flac`, `huff`, `lzma`, `zlib`, `zstd`                        | auto      |
| `CHD_LD_HUNK_SIZE`                | CHD hunk size in bytes for LaserDiscs, `16` to `1048576`                                                 | auto      |
| `CHD_LD_COMPRESSION_ALGORITHMS`   | CHD codecs for LaserDiscs: `none`, `avhu`                                                                | auto      |
| `ORE_COMPRESSION_ALGORITHM`       | ORE codec: `auto`, `lzma2` for cartridges and `zstd` for discs and 3DS cards; `zstd`, quicker to read; or `lzma2`, smaller | `auto`    |
| `ORE_PROFILE`                     | ORE group size: `stream`, 1 MiB, quicker to read, or `archive`, 4 MiB, smaller, to keep rather than play | `stream`  |
| `ORE_STORE`                       | Keep a system's OREs' chunks in one store, `.ore-store` in its directory, each game a thin ORE           | `false`   |
| `ORE_STORE_BATCH`                 | How OREs go into the store: `run`, all of a conversion at once, or `game`, each committed alone          | `run`     |
| `ORE_STORE_PARITY`                | Parity shards a store's segment gets against its 239 data shards, 0 to 16: 16 adds 6.7%, 8 3.2%, 0 nothing; a change applies to existing segments at the next `compact-roms` | `16`      |
| `RVZ_BLOCK_SIZE`                  | RVZ block size in KiB, `32` to `2048`, rounded up to a power of two                                      | `128`     |
| `RVZ_COMPRESSION_ALGORITHM`       | RVZ codec: `none`, `zstd`, `bzip2`, `lzma`, `lzma2`                                                      | `zstd`    |
| `RVZ_COMPRESSION_LEVEL`           | RVZ level, `1` to `22` for zstd and `1` to `9` otherwise                                                 | `5`       |
| `SEVENZIP_COMPRESSION_ALGORITHM`  | 7Z codec: `lzma2` or `zstd`                                                                              | `lzma2`   |
| `SEVENZIP_COMPRESSION_LEVEL`      | 7Z LZMA2 level, `1` to `9`                                                                               | `9`       |
| `SEVENZIP_ZSTD_COMPRESSION_LEVEL` | 7Z Zstandard level, `1` to `22`                                                                          | `19`      |
| `SEVENZIP_SOLID_COMPRESSION`      | Solid 7Z archives                                                                                        | `false`   |
| `ZIP_COMPRESSION_ALGORITHM`       | ZIP codec: `deflate` or `zstd`                                                                           | `deflate` |
| `ZIP_COMPRESSION_LEVEL`           | ZIP Deflate level, `1` to `9`                                                                            | `9`       |
| `ZIP_ZSTD_COMPRESSION_LEVEL`      | ZIP Zstandard level, `1` to `22`                                                                         | `19`      |
