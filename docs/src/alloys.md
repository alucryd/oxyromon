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
Importing the recipe again after its game's file is gone builds it again. Another recipe under a name already imported is skipped, its game left as it is, unless `--force` replaces the recipe.

## What oxyROMon imports

- **A pinned output.** The recipe's `[output]` gives the SHA-1 and size of what it builds, as the `alloyrs` CLI prints them. Builders are versioned and a recipe names its version, so the same inputs always give the same bytes.
- **A builder it has.** Only 3DS cards have one for now, `ctr` 1, which needs decrypted cards, as No-Intro's decrypted DAT lists them.
- **No files of its own.** A recipe that carries files, in a folder of its name beside it, is refused for now.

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
The standalone [alloyrs CLI](https://github.com/alucryd/oxyromon/tree/develop/crates/alloy-rs) can also `replace` or `add` files from a recipe's payload.

## Removing an input

A recipe needs its inputs only to build its game.
[`purge-games`](commands/purge-games.md) and [`purge-roms`](commands/purge-roms.md) warn when a file they remove is an input of an imported recipe, which can then no longer be built, and [`export-roms --patch`](commands/export-roms.md) never applies a recipe to its input.
