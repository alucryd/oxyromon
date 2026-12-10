# nup-rs

NUP containers in Rust: decrypted Nintendo Switch and Switch 2 dumps, a game,
its updates and its DLC in one file. Part of [oxyROMon](https://github.com/alucryd/oxyromon),
as a library and the `nuprs` CLI. It reads NUP 1.0 as its
[specification](https://github.com/a55uka/nup/blob/HEAD/SPEC.md) describes it
(see [Credits](#credits)).

```rust
use std::path::Path;

let nup = nup_rs::Nup::open(Path::new("game.nup")).unwrap();
for package in nup.packages() {
    println!("{} {:016X} {:?}", package.kind.name(), package.title_id, package.meta.name);
}
nup.verify(&mut |_| {}).unwrap();
nup.extract(0, Path::new("game/base"), &mut |_| {}).unwrap();
```

## Scope

Reading only, of major version 1:

- **Opening** validates the superblock, checks the SHA-256 of the table of
  contents before reading anything in it, and bounds every offset and size
  against the file and against each other: extents, meta blocks, directories
  and their children, and every package's tree, which must be one.
- **Refused** with an error rather than misread: another major version, codecs
  other than raw and Zstandard, package kinds 5 and up, flag bits the
  specification doesn't define, a second base package, one extent shared by
  files of two codecs, and a tree deeper than 64 directories. So are sizes
  past what any dump needs, which a crafted container could make a reader
  allocate, write or hash: a table of contents over 256 MiB, a meta block over
  64 MiB, and files adding up to more than 1 TiB.
- **Reading** goes by position, never through the file's cursor, so one open
  container serves several threads.
- **Packages** give their title ID, version, kind, whether an update is
  standalone, and the metadata their meta block records: title name, localized
  titles, display version, publisher and build ID. Other records are skipped.
- **Verifying** decodes every extent once, shared ones included, and checks
  each file against its SHA-256.
- **Extracting** writes a package's tree to `<output>.part`, renamed into place
  once complete, checking each file as it goes. Names are labels, not paths:
  one that isn't a plain file name on every system fails the extraction, a
  separator, a drive (`C:`), `..` or what Windows trims to it, or a Windows
  device name such as `CON`, or a name over 1024 bytes.

The reference packer wrote every meta type one too low from November 2026
([a55uka/nup#35](https://github.com/a55uka/nup/issues/35)). Such a block tells
itself apart, by a type 0 or a type 7 that isn't a 32-byte build ID, and is
read as it meant.

## CLI

`nuprs` extracts each container to a folder named after it, its packages laid
out as the reference packer reads a dump: `base/`, `updates/<version>/` and
`dlc/<title ID>/<index>/`. The kinds the specification reserves, add-on
updates and system data, go in `addon_update/` and `system/`, as
`<title ID>/<version>/`.

```
cargo build --release -p nup-rs
nuprs game.nup                 # game/, next to the container
nuprs --verify *.nup           # checks them, writing nothing
```

| Flag       | Meaning                                            |
| ---------- | -------------------------------------------------- |
| `-o DIR`   | output directory (default: next to each input)     |
| `--verify` | check every file against its SHA-256 instead       |

Like every oxyROMon tool, `nuprs` draws oxyROMon's progress bar, reports each
input on a line of its own, and exits non-zero when any of them failed. It
extracts every package to `<folder>.part` before replacing the folder, so a
failure leaves an earlier extraction whole, and refuses a folder holding an
input.

## Verification

- `tests/container.rs` reads, verifies and extracts synthetic containers, raw
  and Zstandard, with shared extents, empty files and folders, and every meta
  type, and refuses malformed superblocks, tables of contents and records.
- `tests/interop.rs` has the reference Python `nup` verify those containers,
  and reads and extracts what it packs. It is skipped when `nup` is not in
  `$PATH` or `$NUP`.

## Credits

The NUP format and its Python reference implementation are
[a55uka](https://github.com/a55uka)'s, under the MIT license.

## License

MIT, same as the NUP specification. See [LICENSE](LICENSE).
