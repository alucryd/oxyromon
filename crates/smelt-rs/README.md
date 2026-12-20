# smelt-rs

smelt, the ORE reader library: [ore-rs](../ore-rs)'s reader behind a C
ABI, so an emulator reads an ORE as the disc or ROM it holds, at any
offset, with no temporary file. Ore is unrefined iron; smelting refines it.
Part of [oxyROMon](https://github.com/alucryd/oxyromon).

Unpublished, and its ABI unstable, until ORE's specification is.

- **`libsmelt.a` and `libsmelt.so`**, built by `cargo build --release
  --manifest-path crates/smelt-rs/Cargo.toml`, smelt being a workspace of
  its own, with [`include/smelt.h`](include/smelt.h), which cbindgen
  writes from the crate, and [`include/smelt.hpp`](include/smelt.hpp), a
  header-only C++11 wrapper closing its ingot when it goes and throwing
  `smelt::error`.
- **The byte view**: `smelt_open`, `smelt_clone`, `smelt_close`,
  `smelt_logical_size`, `smelt_platform`, `smelt_identity` and
  `smelt_read`, what the ORE holds read as one run of bytes, a CD's tracks
  end to end, and `smelt_file_name`, the name of a cartridge's ROM or a
  floppy's image, an Amiga or Atari ST IPF or an FDS disk, as it was
  written from. A thin ORE reads through its store, the nearest `.ore-store`
  up from its folder; one away from it is `SMELT_ERR_MISSING_STORE`.
- **A frontend's own file access**: `smelt_open_io` reads through a
  `smelt_io`, `read`, `size` and `close` callbacks over a `user` pointer,
  for a VFS, an Android content URI or HTTP. The callbacks are never
  called at once, but may be from smelt's read-ahead and precache threads:
  `SMELT_READ_AHEAD_OFF` and no precache keep them on the caller's. A thin
  ORE's store is reached through `open_store`, which opens a store file by
  name (`store.index`, `store.index.copy`, `segment-000001.ores`) in the
  nearest `.ore-store` up from the ORE, as the frontend finds it; without
  it, a thin ORE is `SMELT_ERR_MISSING_STORE`.
- **The file tree** through `smelt_tree_count`, `smelt_tree_at` and
  `smelt_tree_read` includes the optional index of DS, 3DS, Vita and Switch
  images. The first tree call loads the index. Clones share that listing.
  An invalid index fails tree calls independently of image reads. Unindexed
  Wii U and Vita images and Switch NCAs with plaintext headers use their
  native filesystems. Switch files are grouped under the NCA filename.
  `SMELT_OPEN_DECRYPTED` exposes stored plaintext in the byte view for
  Switch NCA headers and CTR sections, 3DS card partitions and 3DS
  eShop contents. Decrypted NCCH headers have `NoCrypto` set. Layers
  the writer could not decrypt stay encrypted. Keep Switch OREs private, as they
  can carry the console-wide header key.
- **The drive view**, for a CD: `smelt_track_count` and `smelt_track_at`,
  each track's number, mode, LBA, the pregap its file holds, its length,
  and where its file lies in the byte view; `smelt_read_sectors`, whole
  2,352-byte sectors by LBA across tracks, all or nothing; and
  `smelt_subq_replacement`, the Q subchannel the CD's SBI replaces, as
  libcrypt protected discs need, the drive generating every other.
- **One thread an ingot**: an ingot caches what it decodes, so each call
  may change it; `smelt_clone` gives another thread its own, sharing a thin
  ORE's store index, rather than a lock inside serialising a drive thread
  against the rest.
- **Not yet**: prefetch advice, to measure in a host first; DVD and
  GameCube discs read through the byte view meanwhile. See the ORE study's
  design 04.

```c
#include "smelt.h"

smelt_ingot *ingot;
uint8_t sector[2048];
if (smelt_open("Game (USA).ore", NULL, &ingot) != SMELT_OK) {
    fprintf(stderr, "%s\n", smelt_last_error());
    return 1;
}
smelt_read(ingot, 16 * 2048, sector, sizeof sector);
smelt_close(ingot);
```

`smelt.h` is C89, for the emulators that build as C89. After changing the
ABI, write it again, cbindgen's output with the commas and comments C89
refuses rewritten; a test fails until it is:

```sh
SMELT_BLESS=1 cargo test --test headers
```

## License

MIT OR Apache-2.0 ([LICENSE-MIT](LICENSE-MIT),
[LICENSE-APACHE](LICENSE-APACHE)), so an emulator of any license can link
it. It builds ore-rs without its `write` feature, whose reader is under the
same licenses but for the CD sector model, BSD-3-Clause, its ECC ported
from MAME ([LICENSE-BSD-3-Clause](LICENSE-BSD-3-Clause)): a host shipping
libsmelt keeps that notice with the others. ore-rs's writer, GPL, is not in
libsmelt; smelt is a workspace of its own so that no build unifies it in. FLAC and LZMA2's
decoders, rusty_flac and lzma-rust2, are Apache-2.0 alone, which a
GPL-2.0-only host should weigh.
