# Alloys

An alloy is a game made from other games' files by a recipe: an undub takes a card's Japanese voices over its European ones, a translation replaces a game's text.
A recipe carries none of the games it is made from, only their SHA-1 and what to take from each, so it can be shared where the games cannot.
Recipes are collected in the [oxyromon-alloys](https://github.com/alucryd/oxyromon-alloys) repository, one TOML file each, by system.

## Importing a recipe

```sh
oxyromon import-patches "Game (Europe) (Undub).toml"
```

[`import-patches`](commands/import-patches.md) finds every input of the recipe in the collection by its SHA-1, and refuses the recipe when one is missing.
The recipe is kept as a patch of its first input's ROM, beside it, and moves with it.
The game it makes is added to that ROM's system as a custom game, named after the recipe, as [`import-dats --into`](commands/import-dats.md) adds them, so DAT updates keep it.

When the game has no file yet, oxyROMon builds it there and then, reading OREs in place and extracting archives to the temporary directory, checks it against the hashes the recipe pins, and imports it as any ROM: [`convert-roms`](commands/convert-roms.md) and [`check-roms`](commands/check-roms.md) then handle it as any other.

When the system keeps its ORE store (`ORE_STORE`), the recipe's base is an ORE and the game is a GameCube disc, a PS2 DVD, a PSP UMD, a 3DS or DS card, or a cartridge ROM, the game goes straight into the store as a thin ORE named after it, its image never written out: oxyROMon reads the recipe's output from its inputs as the store takes it, and only the chunks the inputs lack are added, about 65 to 140 KB for a 3DS undub. A build whose hashes are not the pinned ones adds nothing to the store, and one whose file would land on another game's, in a directory systems share, is refused. Other images, such as a Switch dump an image recipe patches, are built and imported as images.
Importing the recipe again after its game's file is gone builds it again. Another recipe under a name already imported is skipped, its game left as it is, unless `--force` replaces the recipe.

## What oxyROMon imports

- **A pinned output.** The recipe's `[output]` gives the SHA-1 and size of what it builds, as the `alloyrs` CLI prints them. Builders are versioned and a recipe names its version, so the same inputs always give the same bytes.
- **A builder it has.** 3DS cards have `ctr` 1, which needs decrypted cards, as No-Intro's decrypted DAT lists them. DS cards have `ntr` 1, [GameCube discs](#gamecube-files) have `gcm` 1, [Wii discs](#wii-files) have `wii` 1, [Wii U discs](#wii-u-files) have `wup` 1, [Switch games](#switch-files) have `hac` 1 and [Vita cards](#vita-files) have `psv` 1. [PS2 DVDs and PSP UMDs](#ps2-and-psp-files) share `iso9660` 1.

## Recipes with files

Put the files used by `add`, `replace`, `delta` and `image` in a folder beside the recipe.
For example, `file = "sound/voice.bin"` in `Translation.toml` reads `Translation/sound/voice.bin`.
Use relative paths with forward slashes. Keep links and unrelated files out of the folder.

```sh
oxyromon import-patches Translation.toml
```

This moves the recipe and the files in its folder into the collection.
For a web upload, put `Translation.toml` and `Translation/` at the root of one ZIP, select the base ROM in **Import patch** and upload the ZIP.
The command also accepts this ZIP and leaves it in place. The uncompressed total is limited to 4 GiB, and its entries to 65,536.

The files follow the recipe when the base ROM is sorted or renamed, and are purged with the recipe.
Numbered recipes have separate folders, for example `Game.toml1.files/` beside `Game.toml1`.
Reimporting identical TOML uses the stored files. Use `--force` to replace them.
When checking the base ROM, `check-roms` rebuilds the recipe in the temporary directory and compares the result with its pinned output. This needs the recipe’s inputs and space for the rebuilt game.

## 3DS files

The `ctr` builder exposes the game partition under `romfs/` and `exefs/`.
Use the names on the card, including the leading dot in `exefs/.code`.
For example, this op takes the executable from the second input and keeps the base card's banner and icon.

```toml
[[ops]]
take = "exefs/.code"
from = 1
```

The builder preserves the base card's code compression flag and copies the executable byte for byte.
Choose a replacement with the same compression as the base.
ExeFS has no subfolders and holds up to ten files with names of one to eight printable ASCII bytes.
Use `replace` or `add` to supply files from the recipe's payload.

## Patching an image or file with alloyrs

Use the standalone [alloyrs CLI](https://github.com/alucryd/oxyromon/tree/develop/crates/alloy-rs) to make FLUX deltas (`.flux`).
For a recipe named `Translation.toml`, convert a BPS, IPS or xdelta3 patch
into the adjacent `Translation/` folder. Give `-s` the exact file the patch
was made for.

```sh
alloyrs -s Game.3ds -o Translation fix.bps
alloyrs -s script.bin -o Translation text.ips
```

Reference the generated files in the recipe.

```toml
[[ops]]
image = "fix.flux"

[[ops]]
delta = "romfs/script.bin"
file = "text.flux"
```

`image` patches the entire first input. All image patches run in order before
any file operations, wherever they appear in the recipe. A recipe with only
image patches writes the patched bytes directly.
`delta` patches the file left by the preceding operations. Here, `script.bin`
must match the script in the image after applying `fix.flux`.
Each delta checks the size and SHA-1 of both its source and its result.

Build the recipe with `alloyrs -s Game.3ds Translation.toml`.

## Making a recipe from a mod

`alloyrs diff` compares a mod, either a patched image or a LayeredFS folder, with the game it changes and writes the recipe.
Name any other game it takes files from with `-i`.

```sh
alloyrs diff "Game (Europe).3ds" "Game (Undub).3ds" -i "Game (Japan).3ds" -o recipes
alloyrs -s "Game (Europe).3ds" -s "Game (Japan).3ds" "recipes/Game (Undub).toml"
```

Files found in an input are taken from it. The others go in the folder beside the recipe, as deltas when those are smaller.
The recipe's `[output]` has the hashes of what it builds, so it is ready for `import-patches`. The second command builds it with the standalone CLI.

Only the files a recipe can name are compared, so check that the result plays as the mod does.
A change to an image's headers, or to a GameCube disc's `main.dol`, is left out without a warning.
Give `--platform` for an ISO and `--keys` for an encrypted game.

## GameCube files

Set `platform = "gamecube"` and `builder = { name = "gcm", version = 1 }` before the first `[[inputs]]` block.
Use raw disc images with `alloyrs`. For example, `alloyrs -s Game.iso Translation.toml` writes `Translation.iso`.
Paths start with `files/` as in a disc extracted by Dolphin. This op replaces the opening banner with a file from the recipe's folder.

```toml
[[ops]]
replace = "files/opening.bnr"
file = "translated.bnr"
```

You can also use `take`, `add`, `delete` and `delta` under `files/`. Names use Shift JIS.
The builder keeps the disc size, system files and positions of unchanged files.
It rebuilds the file system table in place and looks for aligned gaps for new files and replacements that outgrow their old locations.
A recipe fails if the table would cover a retained file or if a file has no suitable gap.

## Wii files

Set `platform = "wii"` and `builder = { name = "wii", version = 1 }`.
Use the same [file operations and paths](#gamecube-files) for the Wii disc’s DATA partition.
The input must be a disc image with partition hashes and a single DATA partition.

For an encrypted disc, [import your Wii common key](commands/import-keys.md) into oxyROMon.
With the standalone CLI, supply your own keys separately from the recipe.

```sh
alloyrs --keys keys.bin -s Game.iso Translation.toml
```

The builder uses temporary space for the groups it rewrites, up to 2 MiB per group.
It updates hashes through H3 and keeps the disc’s original encryption mode.
The ticket, TMD and other partitions stay unchanged. The original signed TMD cannot authenticate a changed H3 table.

## Wii U files

Set `platform = "wiiu"` and `builder = { name = "wup", version = 1 }`.
The input is a raw disc image, as Redump lists it, and paths start at the game's own folders, `code/`, `content/` and `meta/`.

```toml
[[ops]]
replace = "content/Message/text.bin"
file = "text.bin"
```

[Import your Wii U common key and the disc's key](commands/import-keys.md) into oxyROMon.
With the standalone CLI, supply them with `--keys`, as for a [Wii disc](#wii-files). The recipe carries no key.

You can use `take`, `replace` and `delta` on files the disc has. The builder cannot add or delete files.
A file that outgrows its place moves within its content, and a content with no room to grow moves to free space on the disc, so the image keeps its size.
A recipe fails if the disc has no such space.

The builder updates the file table and hashes H0 through H3, and uses temporary space for the parts it rewrites.
The ticket, TMD and other partitions stay unchanged, so the signed TMD no longer matches an edited game. Converting the result to a NUS folder can fail its hash check.

## Switch files

Set `platform = "switch"` and `builder = { name = "hac", version = 1 }`.
The input is an NSP or an XCI. An NSZ or XCZ must be decompressed first.

Paths start with the name of an NCA, then `romfs/`, `exefs/` or `pfs0/`. An NCA is named after its hash, so each input has its own names.

```toml
[[ops]]
take = "0123456789abcdef0123456789abcdef.nca/romfs/sound/jp/"
from = 1
to = "fedcba9876543210fedcba9876543210.nca/romfs/sound/en/"
```

[Import your `prod.keys`](commands/import-keys.md) into oxyROMon, or give it to the standalone CLI with `--keys`.
A game under a ticket needs the ticket in its NSP, or its title key in the keys file.

You can use `take`, `replace`, `add`, `delete` and `delta`, but not add or delete an NCA or a whole section.
Unchanged files keep their positions. The builder updates every hash up to the NCAs' names and the CNMT that lists them.
It leaves the NCAs' signatures as they are, since only Nintendo can sign them, so a console needs signature patches to run the result. A `.cnmt.xml` in an NSP is not updated.
An XCI keeps its size while its padding lasts, and a recipe fails when the game no longer fits its card.

The sections of an update that patch a base game are kept as they are, and cannot be edited.

## Vita files

Use `platform = "vita"` and `builder = { name = "psv", version = 1 }` for a raw Vita card image, a BlackFin dump or a card with a PSV or VCI header.
A recipe without operations rebuilds the exFAT file entries and preserves the dump, including any PFS-protected titles.

For plain files, use `take`, `replace` or `delta` with the paths shown by `psvrs --extract`.
On a card with one exFAT partition these start at the partition root. On cards with multiple exFAT partitions include the mount folder, such as `gro0/` or `grw0/`.

Each replacement must use the same number of clusters as the original file. On a card with 32 KiB clusters, for example, a 40 KiB file can grow to 64 KiB.
The builder cannot add or delete files, or edit or take files from a title containing `sce_pfs/`.

## PS2 and PSP files

Use `platform = "ps2"` for a PlayStation 2 DVD or `platform = "psp"` for a PSP UMD.
Both use `builder = { name = "iso9660", version = 1 }` and take ISO images with 2048-byte sectors.

Use paths from the primary ISO 9660 directory, starting at the disc root. Match the case and omit the final `;1` on file names.
For example, to replace a PSP file with a file from the recipe’s folder, use this operation.

```toml
[[ops]]
replace = "PSP_GAME/USRDIR/TEXT.BIN"
file = "translation.bin"
```

You can also use `take`, `add`, `delete` and `delta`.
Replacements keep their original sector address (LBA) when they fit and the sectors belong to that file alone.
New and relocated files go at the end of the image. Games that read fixed sector addresses may still read the old data.
If the image contains data beyond the primary volume, as on some dual-layer discs, the builder refuses operations that grow the image.

Only the primary ISO 9660 directory is updated. A UDF or Joliet view of the same disc can still show the old paths, lengths or locations.
Raw CD tracks, interleaved files and files split across multiple extents are unsupported.

## DS files

The `ntr` builder names a card's files as ndstool extracts them: `arm9.bin`, `arm7.bin`, the overlay tables `y9.bin` and `y7.bin`, `banner.bin`, each overlay as `overlay/overlay_NNNN.bin` by its file ID, and the game's files under `data/`.
`arm9.bin` includes the 12-byte footer that follows the ARM9 binary on most cards.
For example, these ops take the executable and a folder of voices from the second input, and drop the European text the Japanese executable never reads.

```toml
[[ops]]
take = "arm9.bin"
from = 1

[[ops]]
take = "data/sound/jp/"
from = 1
to = "data/sound/en/"

[[ops]]
delete = "data/text/fr/"
```

The system files and overlays can be replaced but never added or deleted. Files under `data/` can be added, deleted and renamed freely.
The builder rebuilds the file name table and the file allocation table, and keeps every file where the base card has it, so only what follows a file that grew moves.
A recipe without ops gives back each of the 86 retail cards it was tried on byte for byte.
A DSi-enhanced card is only rebuilt unchanged, since the builder does not sign its DSi area again.
File names that are not ASCII, Shift-JIS on Japanese cards, are written as Latin-1 escapes, one character per byte, such as `"data/\u0082\u0091140_bg.arc"`.

## Removing an input

A recipe needs its inputs only to build its game.
[`purge-games`](commands/purge-games.md) and [`purge-roms`](commands/purge-roms.md) warn when a file they remove is an input of an imported recipe, which can then no longer be built, and [`export-roms --patch`](commands/export-roms.md) never applies a recipe to its input.
