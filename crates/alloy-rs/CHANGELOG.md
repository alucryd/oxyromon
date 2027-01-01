# 0.1.0

## Features

- Added `alloyrs diff`, which writes the recipe of a mod, a patched image or a LayeredFS folder, by matching its files with its inputs' by hash. It takes what an input has, by whole folders when it can, and carries the rest as FLUX deltas or files (#505)
- Added `hac` 1 for Switch NSPs and XCIs. It edits RomFS and ExeFS files, keeps unchanged ones in place, and rebuilds the hashes, NCA names, CNMT and card header above them. `alloyrs --keys` takes a `prod.keys` (#506)
- Added `wup` 1 for Wii U disc images. It edits existing files under `code/`, `content/` and `meta/`, moves the contents that outgrow their place, and rebuilds the file table and H0 through H3. `alloyrs --keys` takes the disc and common keys (#506)
- Added `iso9660` 1 for PS2 DVDs and PSP UMDs. Replacements keep their sector addresses when they fit in unshared sectors (#506)
- Added the Vita card builder `psv` 1 for raw images and BlackFin, PSV and VCI dumps. It edits plain files in place in the output layout and updates exFAT checksums and the PSV digest (#506)
- Added `wii` 1 for hashed Wii ISOs and `alloyrs --keys` for encrypted inputs. It rebuilds H0 through H3 for changed groups and preserves the original ticket and TMD (#506)
- Added the GameCube builder `gcm` 1. It rebuilds the FST from `files/`, preserves unchanged file positions and writes a fixed-size ISO (#506)
- `Image` reads a layout in place, as `Read` and `Seek`, from its sources, so that a writer taking a seekable reader, such as ore-rs's `StoreBatch::compress_source`, stores an alloy without its image being written out (#507)
- `image` and `delta` apply FLUX deltas to an image and to individual files as layout extents. Generate deltas from two files, or convert BPS, IPS and xdelta3 patches with `alloyrs` (#504)
- Added the DS card builder `ntr` 1, which names files as ndstool does, rebuilds the FNT, FAT and header, and keeps each region in the base's order and place, moving only what follows a file that grew; compiling a recipe without ops gives back each of the 86 retail cards it was tried on, byte for byte. DSi-enhanced cards are only rebuilt unchanged (#506)
- `ctr` 1 supports `take`, `replace`, `add` and `delete` under `exefs/`, using the native `.code` name. It rebuilds a changed ExeFS and its hashes, moves the RomFS and following partitions as needed, and preserves the code compression flag (#503)
- Added alloy recipes: TOML naming their inputs by SHA-1, and `take`, `replace`, `add` and `delete` ops on the base's file tree, a `take` of a folder laid over the base's as LayeredFS lays it
- Added the 3DS card builder `ctr` 1, which builds the game partition's RomFS again from the tree, its IVFC levels and the NCCH's hash with it, moves the partitions after it, and keeps all else as the base has it; laying a RomFS out as Nintendo's tools do, so that compiling a recipe without ops gives back each of the 38 retail cards it was tried on, byte for byte
- Added layouts: a builder gives the image as ranges of its inputs and of the recipe's files and the bytes no input has, the same on any machine, so that a store can take the inputs' chunks again rather than write the image
- Added writing to `<output>.part`, never through a file already there, with the output's size, CRC-32 and SHA-1, checked against the recipe's `[output]` when it has one before the `.part` is renamed into place, and removed when anything fails
- Added the `alloyrs` CLI, which compiles each recipe from the sources given, found by their SHA-1, and prints what to write in its `[output]`, refusing an output that would land on a source; it sits behind the default `cli` feature
