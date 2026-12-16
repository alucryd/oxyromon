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
file or a folder. `delta` and `image`, patches of a file or of the whole
image in a delta format of oxyROMon's own, converted from xdelta3, BPS and IPS
(#504), parse but are not built yet.

## Builders

A builder lays the tree out as the platform's image, and is versioned: the
same recipe and inputs give the same bytes, on any machine, for as long as its
version exists. A change to what a builder writes is a new version, never an
edit to an old one, so a recipe's `[output]` holds.

| Platform | Builder | Builds |
| --- | --- | --- |
| `3ds` | `ctr` 1 | decrypted cards: the game partition's RomFS, its IVFC levels and the NCCH's sizes and hash; its ExeFS, the other partitions and the signatures stay as they are |

`ctr` 1 lays a RomFS out as Nintendo's tools do: a recipe without ops gives
back the retail cards it was tried on byte for byte.

A builder gives a [`Layout`](src/layout.rs): the image as ranges of its inputs
and of the recipe's files, and the bytes no input has. Written out, it is the
image; a store can instead take the inputs' chunks again for the ranges that
line up with them, and write only what is new.
