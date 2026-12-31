# 0.1.0

## Features

- The embedded Vita exFAT reader now reports complete allocations to the alloy builder. Extraction still zero-fills bytes beyond the valid data length (#506)
- Added reading PlayStation Vita game card dumps, told apart by their first bytes: the image alone, the whole card as a BlackFin dumper writes it, and the image behind PSVgameSD's `PSV\0` header or a `VCI\0` one, each bounded by the image size its first sector gives
- Added listing and extracting a card's files from its exFAT partitions, contiguous or chained through the FAT, the bytes past a file's valid data written as zeros, a broken or looping chain failing the extraction without leaving anything behind, as does a file named outside the output folder, by a root, a drive, `..` or a backslash
- Added taking a PSV or VCI header off, leaving the image alone as No-Intro's PSVgameSD DAT lists it, with what followed the image, and putting both back byte for byte
- Added writing a VCI dump as the PSVgameSD dump of the same card, byte for byte as PSVgameSD writes it, the PSV header made from hashes of the VCI header's card keys
- Added exporting a PSV or VCI dump's game as a NoNpDrm folder, its `app/<title ID>/` folder as the card holds it with a `work.bin` license made from the card's, the card keys in the header and a bind key the caller gives, as Vita3K makes it installing a card
- The card model, its header, partitions, the regions unique to each card and its exFAT file system, is `vita`, a crate embedded in the source, MIT OR Apache-2.0
- Added a progress callback to the library API, reporting input bytes consumed
- Added writing to `<output>.part`, renamed into place once complete, so a failed run leaves nothing behind
- Added the `psvrs` CLI, which writes each PSV or VCI dump as its image with its header in a `.hdr` beside it and what followed it in a `.ftr`, each image with its `.hdr` back to its dump, and with `--extract` any dump's files to a folder, in oxyROMon's look, refusing to write over another output or an input; it sits behind the default `cli` feature

## Fixes

- Bound the exFAT cluster count, directory buffers and file listing so a malformed card cannot demand oversized allocations (#512)
