# psv-rs

PlayStation Vita game cards in Rust. Part of [oxyROMon](https://github.com/alucryd/oxyromon),
as a library and the `psvrs` CLI: a card's dump in each of the shapes its
dumpers write, its image alone as No-Intro's PSVgameSD DAT lists it, and its
files.

```rust
use std::path::Path;

let image = psv_rs::Image::open(Path::new("Game.psv")).unwrap();
println!("{:?}", image.kind);
psv_rs::extract(Path::new("Game.psv"), Path::new("Game"), &mut |_| {}).unwrap();
```

## Scope

- **Dumps**, told apart by their first bytes, each holding the card's image,
  which its first sector bounds:
  - the image alone, `.img`, as No-Intro's PSVgameSD DAT lists it;
  - the whole card as a BlackFin dumper writes it, the image with its chip's
    record inside and what lies past the image after it, as No-Intro's
    BlackFin DAT lists it;
  - the image behind PSVgameSD's 512-byte `PSV\0` header, or behind a `VCI\0`
    one.
- **Headers**: a PSV or VCI header taken off, with what followed the image,
  and put back byte for byte.
- **Files**: each file of the card's exFAT partitions, listed with where its
  bytes lie, or extracted to a folder. A card's game files are those of the
  same game's PSN and NoNpDrm copies but for its package and license files.

Not done: a NoNpDrm folder, whose `work.bin` license needs the title's key,
and rebuilding an image from its files.

No image is loaded whole, only what follows one, which a PSV or VCI dump
seldom has. Output is written to `<output>.part` and renamed into
place once complete, so a failed run leaves nothing behind.

## CLI

`psvrs` writes each PSV or VCI dump given as its image, and each image back to
its dump, or with `--extract` any dump's files to a folder named after it:

```
cargo build --release -p psv-rs
psvrs Game.psv                 # Game.img, Game.hdr, and Game.ftr if anything followed the image
psvrs Game.img                 # Game.psv or Game.vci, from the Game.hdr beside it
psvrs --extract -o out/ Game.psv   # out/Game/
```

| Flag        | Meaning                                         |
| ----------- | ----------------------------------------------- |
| `--extract` | extract the card's files to a folder instead    |
| `-o DIR`    | output directory (default: next to each input)  |

Like every oxyROMon tool, `psvrs` draws oxyROMon's progress bar, reports each
input on a line of its own, and exits non-zero when any of them failed. It
refuses to write one input's output over another's, or over an input.

## Verification

- `tests/card.rs` runs on a synthetic card test-support builds: a contiguous
  file and a directory, a file in three clusters apart, an empty one and one
  holding less than its size. Each dump shape is told apart and extracts to
  the same files, a header comes off and goes back byte for byte, and a broken
  or looping chain fails without leaving anything behind.
- `tests/interop.rs` extracts the same card with
  [petra](https://github.com/Deterous/petra), when `$PETRA` or `$PATH` has it,
  and compares the files.
- A BlackFin dump of a retail card, its whole matching No-Intro's BlackFin
  DAT, extracted to the same 414 files as petra's.

## Credits

[petra](https://github.com/Deterous/petra) is the reference: where a card
keeps what is unique to it, and how a dump's header and footer are laid out.
None of its code is used. The exFAT layout follows Microsoft's published
specification.

## License

GPL-3.0-or-later, but for the card model in `src/vita`, MIT OR Apache-2.0. See [LICENSE](LICENSE), [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE).
