# oxyromon-alloy

Alloys in Rust: games built from other games' files by a recipe, as undubs,
translations and mod packs are. Part of [oxyROMon](https://github.com/alucryd/oxyromon),
as a library, `alloy`, and the `alloyrs` CLI. Not published yet: `alloy` is
taken on crates.io, hence the package's name.

```sh
alloyrs -s "Game (Europe).3ds" -s "Game (Japan).3ds" "Game (Europe) (Undub).toml"
```

## Recipes

A recipe names its inputs by their SHA-1, input 0 the base, and changes the
base's file tree with ops, in order. The files it carries are in the folder
named as it, beside it.

```toml
version = 1
name = "Game (Europe) (Undub)"
platform = "3ds"
builder = { name = "ctr", version = 1 }

[[inputs]]
name = "Game (Europe)"
sha1 = "..."

[[inputs]]
name = "Game (Japan)"
sha1 = "..."

[[ops]]
take = "romfs/sound/jp/"   # a file, or a folder laid over the base's
from = 1
to = "romfs/sound/en/"     # the same path when left out

[output]
sha1 = "..."               # what alloyrs printed, for others to check
```

The other ops are `replace` and `add`, of a payload `file`, and `delete`, of a
file or a folder.

## FLUX deltas

Convert a BPS, IPS or xdelta3 patch with the exact source it was made for.
For a recipe named `Translation.toml`, put the output in `Translation/`.

```sh
alloyrs -s Game.3ds -o Translation fix.bps
alloyrs -s script.bin -o Translation text.xdelta
```

```toml
[[ops]]
image = "fix.flux"

[[ops]]
delta = "romfs/script.bin"
file = "text.flux"
```

All `image` ops run in order on input 0 before the builder reads its file
tree. With only `image` ops, the result is the patched image itself. The
generic `image` builder, version 1, accepts an alphanumeric platform name
as the output extension. File ops run in recipe order, so `script.bin`
above must match the file as it appears after applying `fix.flux`.

The [FLUX format](FLUX.md) stores copies, literals and fills. The library
can read and generate deltas without default features. The `convert` feature
enables tracing the original patch decoders and checking the converted
output byte for byte. The CLI enables it by default.

## Builders

A builder lays the tree out as the platform's image, and is versioned: the
same recipe and inputs give the same bytes, on any machine, for as long as its
version exists. A change to what a builder writes is a new version, never an
edit to an old one, so a recipe's `[output]` holds.

| Platform | Builder | Builds |
| --- | --- | --- |
| `3ds` | `ctr` 1 | decrypted cards with the game partition's RomFS and ExeFS, their hashes and the NCCH offsets and sizes. The other partitions and signatures keep their original bytes |

Use the names on the card under `exefs/`, including the dot in `exefs/.code`.
For example, to replace the executable with a payload named `code.bin`, use this op.

```toml
[[ops]]
replace = "exefs/.code"
file = "code.bin"
```

The builder copies the supplied bytes directly. If the base card marks its
code as compressed, supply compressed code. The flag stays as it was.
ExeFS holds at most ten files, each with a name of one to eight printable
ASCII bytes, with no subfolders. When its files change, the builder writes
them in name order on 512-byte boundaries and moves the RomFS as needed.
Otherwise it copies the original ExeFS intact.

`ctr` 1 lays a RomFS out as Nintendo's tools do: a recipe without ops gives
back the retail cards it was tried on byte for byte.

A builder gives a [`Layout`](src/layout.rs): the image as ranges of its inputs
and of the recipe's files, and the bytes no input has. Written out, it is the
image; a store can instead take the inputs' chunks again for the ranges that
line up with them, and write only what is new.
