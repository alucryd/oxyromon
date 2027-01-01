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

## Recipes from a mod

`alloyrs diff` works a recipe out from a mod, a patched image or a LayeredFS
folder, and the games it is made from.

```sh
alloyrs diff "Game (Europe).3ds" "Game (Undub).3ds" -i "Game (Japan).3ds" -o recipes
```

This writes `recipes/Game (Undub).toml`, and what the recipe carries in
`recipes/Game (Undub)/`. Files are matched by hash. One that an input has is
a `take`, and a folder whose files all come from one folder is a single
`take`. The others are carried, as a `delta` of the base's file of the same
path when that is smaller, or whole, as a `replace` or an `add`. What an image
lacks is a `delete`. A LayeredFS folder only adds and replaces.

The recipe is built once, without writing the image, before it is saved. One
its builder refuses is an error, and the hashes of what it builds are pinned in
its `[output]`. They are seldom the mod's own, as a builder lays files out its
own way.

- Only files the [builder](#builders) names are compared. A change elsewhere
  in an image, such as a 3DS ExHeader or a GameCube `main.dol`, is not
  reported and not in the recipe.
- A folder's paths are the builder's, such as `romfs/` and `exefs/.code` on
  3DS. On Switch, `romfs/` and `exefs/` go to the program's NCA. IPS patches in
  a folder are not applied.
- `--platform` is needed for an ISO, and `--keys` for an encrypted game.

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
| `gamecube` | `gcm` 1 | raw GameCube discs with a rebuilt file system table (FST). The CLI writes an `.iso` |
| `wii` | `wii` 1 | hashed Wii ISOs, editing the DATA partition and rebuilding H0 through H3 |
| `wiiu` | `wup` 1 | Wii U disc images, editing the game partition in place and rebuilding its file table and H0 through H3 |
| `switch` | `hac` 1 | NSPs and XCIs, editing the RomFS and ExeFS of their NCAs and rebuilding the hashes, the NCAs' names and the CNMT |
| `vita` | `psv` 1 | raw, BlackFin, PSV and VCI dumps with plain-file edits in the original exFAT clusters |
| `ps2`, `psp` | `iso9660` 1 | PS2 DVDs and PSP UMDs with file edits in the primary ISO 9660 tree |
| `nds` | `ntr` 1 | cards with their FNT, FAT and header rebuilt, their binaries, overlays, banner and files where the base has them. DSi-enhanced cards only unchanged |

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

### GameCube discs

`gcm` 1 supports `take`, `replace`, `add`, `delete` and `delta` under `files/`,
using Shift JIS for FST names. The system files stay intact. The builder
writes the FST in place, keeping siblings in their original order with new
ones last by UTF-8 path. It preserves the name pool when paths are unchanged.
Replacements keep their original offset where available. Other files go
into 32 KiB aligned gaps, largest file first, smallest fitting gap first.
The disc keeps its size and every byte outside the rewritten ranges.

### Wii discs

`wii` 1 uses the [GameCube file operations](#gamecube-discs) under `files/`
in a single DATA partition. Use `alloyrs --keys keys.bin -s Game.iso GameMod.toml`
for an encrypted disc. The CLI accepts BootMii, OTP and text key files.
In the library, pass local common keys to `layout_with_options` and keep
the same `Sources` for reading the result. The builder stages changed
groups in an anonymous file and copies the rest from the input. It keeps
the ticket and TMD as supplied, so a changed H3 table will no longer
match the signed metadata.

### Wii U discs

`wup` 1 names the files of the game partition as a Wii U does, under `code/`,
`content/` and `meta/`. It supports `take`, `replace` and `delta` on existing
paths. Give the CLI the disc key and your Wii U common key with `--keys`, from
Cemu's `keys.txt` for example, or `wiiu_keys` to `layout_with_options`.

Each file stays in its content (cluster). One that outgrows its place goes in
the smallest gap that holds it, or at the content's end. A content that then
meets the next moves whole to the partition's smallest gap. Blocks that did not
change keep their encrypted data. The builder rewrites the hash areas of the
4096 blocks around each change, the partition header's H3 hashes and the
FST, and keeps the ticket and TMD, whose signed hashes no longer match.

### Switch games

`hac` 1 names files `<NCA>.nca/romfs/…`, `/exefs/…` and `/pfs0/…`, as the
tree of an ORE does, for the NCAs of an NSP or of an XCI's secure partition.
It supports `take`, `replace`, `add`, `delete` and `delta`. Give the CLI your
`prod.keys` with `--keys`, or `switch_keys` to `layout_with_options`.

A RomFS file keeps its place when it fits, or goes in the smallest gap, the
last being the RomFS's end. When paths change, the entry tables are written
again, existing entries first. An ExeFS is written again whole. The largest
section of an NCA stays in place, and one it grows over moves to the NCA's end.
The builder rebuilds the IVFC and PFS0 hashes, the NCA header, the names of
the changed NCAs, the CNMT and, on a card, the HFS0 hashes and the header's
valid data size. RSA signatures stay as they were, and no longer match.

Sections that are patches, sparse or compressed are kept as they are.

### Vita cards

`psv` 1 uses the paths from `psvrs --extract`. The CLI keeps the base
extension for `.img`, `.psv` and `.vci`. The builder follows fragmented
files, rebuilds exFAT entry checksums and lengths, and updates the
PSVgameSD SHA-256 after edits. It preserves unused bytes and the dump’s
header and trailing data apart from that digest.

`take`, `replace` and `delta` can change plain files while keeping the same
cluster count. PFS titles can be rebuilt unchanged. Adding files, deleting
files and taking or editing PFS title files are unsupported.

### PS2 DVDs and PSP UMDs

`iso9660` 1 takes a 2048-byte-sector ISO. Use case-sensitive paths relative
to the disc root, omitting the final `;1` on files. New names use printable
ASCII. The builder adds `;1` to new PS2 files and leaves PSP files unversioned.

`take`, `replace`, `add`, `delete` and `delta` update the primary directory
records and, when needed, both byte orders of the path table. Changed files
keep their original LBA if they fit in their sectors and share none with
other files. New and relocated files are appended because gaps may contain
unlisted game data. Growth is unsupported on images with data beyond the
primary volume. UDF, Joliet and game-specific LBA tables remain untouched.

### DS cards

`ntr` 1 names the files as ndstool extracts them: `arm9.bin`, footer
included, `arm7.bin`, `y9.bin`, `y7.bin`, `banner.bin`,
`overlay/overlay_NNNN.bin` by file ID, and NitroFS under `data/`. Names that
are not ASCII read as Latin-1, one character per byte. The system files and
overlays can be replaced, never added or deleted.

Retail cards differ in their padding and alignment, so `ntr` 1 lays a card
out as its base is: every region in the base's order, a file in its data's
old place or its path's, new files last. A region as long as the one it
replaces keeps the bytes after it; any other goes on the next 512 bytes. The
FNT is always rebuilt, each folder's files then its folders, by name, ASCII
letters lower-cased: every retail card's FNT is that one. A recipe without
ops gives back the retail cards it was tried on byte for byte.

A builder gives a [`Layout`](src/layout.rs): the image as ranges of its inputs
and of the recipe's files, and the bytes no input has. Written out, it is the
image; a store can instead take the inputs' chunks again for the ranges that
line up with them, and write only what is new.
