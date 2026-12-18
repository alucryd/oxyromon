# PlayStation Vita

## Game cards

No-Intro lists game cards in two DATs, and oxyROMon imports a dump against either:

- **BlackFinPSV:** the whole card as a BlackFin dumper writes it, a `.psv`, imported and checked as it is.
- **PSVgameSD:** the card's image alone, an `.img`. A PSVgameSD dump puts a 512-byte `PSV\0` header before that image, and a VCI dump a `VCI\0` one; either is matched by the image it holds and kept whole, header included, as the header holds what the card needs to play. It keeps its own extension, `.psv` or `.vci`, under its game's name. An image alone imports as it is.

A dump with a header is never archived to `7Z` or `ZIP`, as it is no image alone.

### Exporting a VCI dump to PSV

A VCI dump, loose or in its [ORE](#ore), exports to a PSVgameSD dump with [`export-roms -f PSV`](commands/export-roms.md), for a console running PSVgameSD.
It is the dump PSVgameSD itself writes of the same card, byte for byte: the PSV header is made from the VCI header's 64 card keys, and the image and what follows it are copied as they are.
The export only goes one way, as the PSV header keeps hashes of those keys, never the keys: keep the VCI dump, and export it to PSV when you need it.

### Exporting to NoNpDrm

A PSVgameSD or VCI dump, loose or in its [ORE](#ore), exports to a NoNpDrm folder with [`export-roms -f NONPDRM`](commands/export-roms.md), for a console running NoNpDrm or for Vita3K.
The folder is named after the game's title ID and holds the game's folder from the card, `app/<title ID>/`, still encrypted, with a license, `sce_sys/package/work.bin`, made as Vita3K makes it when it installs a card: from the card's own license, the card keys in the dump's header and the `vita_bind_key` of the [PS Vita keys](keys.md#ps-vita), which must be imported first.
Copy it to `ux0:app/` on a console and refresh the LiveArea with VitaShell, or install it in Vita3K.
A BlackFin dump or an image alone holds no card keys, and is skipped with a warning.

### Creating a DAT

A card's image holds bytes unique to that card, so a dump of your own card never matches No-Intro's DATs, and No-Intro has no DAT of VCI dumps at all.
[`create-dats`](commands/create-dats.md) makes one from your dumps, `.psv` and `.vci` files, which `import-roms` then matches:

- A dump with a PSV or VCI header is listed as the image it holds, an `.img`, as the PSVgameSD DAT lists it, header and anything past the image left out, as `import-roms` hashes it.
- A BlackFin dump is listed whole, as the BlackFinPSV DAT lists it.
- Each game is named after its title, from its `param.sfo`, which the card leaves unencrypted, so no key is needed: on one line, trademark signs left out, such as `LittleBigPlanet PlayStation Vita`. A card whose title cannot be read is named after its file. Each dump's ROM keeps its file's name.
- Each game's serial is its card's title ID, such as `PCSF00214`, read from the card's file system. The game takes its file name's region tag, else the one the title ID's prefix stands for: `PCSA` and `PCSE` for `USA`, `PCSB` and `PCSF` for `Europe`, `PCSC` and `PCSG` for `Japan`, `PCSD` and `PCSH` for `Asia`. Other tags of the file name are left out.

Two dumps of one card are one game twice: the second is named after its file, with a warning. Name the directory of VCI dumps `Sony - PlayStation Vita (VCI)`, which becomes the DAT's name: [ORE](#ore) tells a game card's DAT by it.

The cards' files, and taking a header off or putting it back, are in [psv-rs](https://github.com/alucryd/oxyromon/tree/develop/crates/psv-rs) and its `psvrs` command-line tool.

## ORE

A game card's dump converts to and from [ORE](ore.md) for the BlackFinPSV and PSVgameSD DATs, and a DAT of VCI dumps named `Sony - PlayStation Vita (VCI)`, whatever its shape, header included, and comes back as it was imported.
Its files are cut apart, so that a [store](ore.md#stores) keeps once what two dumps of a card share, and what its other copies hold alike.

With the [PS Vita keys](keys.md#ps-vita) imported, a PSVgameSD or VCI dump's game files go in decrypted: the header holds the card's secret, which with the card's license gives the game's key.
Each file is then a plain file inside the ORE, the game's key and the file's own carried with it, so the ORE still reads and exports as the original dump with no key at all.
A game goes in decrypted whole or not at all: when one of its files cannot be, which a file scattered across the card would be, the whole game is kept as the card holds it.
The game's data is mostly audio, archives and images compressed already, so decrypting gains little: a test library's VCI dump took 71.0% of its size, where it took 77.0% encrypted.
`param.sfo` and `clearsign`, which the card leaves plain, and what lies outside the game's PFS, its databases, its package files, the system update and the license, stay as they are, as does every file of a BlackFin dump, which has no header to give the card's secret.

Without the keys, the files stay encrypted, as the card holds them, so they do not compress: a test library's card took 66.9% of its image, what zstd takes it to, its zeros and the rest of its image gone.
A dump with a header is never archived to `7Z` or `ZIP` from its ORE either.

### Playing

The Vita3K libretro core built with ORE plays a game card's ORE, installed or run without installing it: see [Playing OREs](ore.md#playing-ores).
A game the ORE keeps decrypted runs as it is, with no key; one kept as the card holds it is decrypted by Vita3K, which needs a PSV or VCI dump's header for it, so a BlackFin dump's ORE does not play.

Older OREs could store only some files decrypted. Unless the ORE explicitly marks the whole game as decrypted, Vita3K gets the original card files, including `sce_pfs`, and handles decryption itself.
You can keep those OREs or convert the original dump again with the PS Vita keys to enable the decrypted view.

## PlayStation Network

No-Intro's PSN (Content) DAT lists each title's PKG under the name the CDN serves it by, with its `work.bin` license. Both import as they are.
