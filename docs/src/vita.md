# PlayStation Vita

## Game cards

No-Intro lists game cards in two DATs, and oxyROMon imports a dump against either:

- **BlackFinPSV:** the whole card as a BlackFin dumper writes it, a `.psv`, imported and checked as it is.
- **PSVgameSD:** the card's image alone, an `.img`. A PSVgameSD dump puts a 512-byte `PSV\0` header before that image, and a VCI dump a `VCI\0` one; either is matched by the image it holds and kept whole, header included, as the header holds what the card needs to play. It keeps its own extension, `.psv` or `.vci`, under its game's name. An image alone imports as it is.

A dump with a header is never archived to `7Z` or `ZIP`, as it is no image alone.

The cards' files, and taking a header off or putting it back, are in [psv-rs](https://github.com/alucryd/oxyromon/tree/develop/crates/psv-rs) and its `psvrs` command-line tool.

## ORE

A game card's dump converts to and from [ORE](ore.md) for the BlackFinPSV and PSVgameSD DATs, whatever its shape, header included, and comes back as it was imported.
Its files are cut apart, so that a [store](ore.md#stores) keeps once what two dumps of a card share, and what its other copies hold alike.
They stay encrypted, as the card holds them, so they do not compress: a test library's card took 66.9% of its image, what zstd takes it to, its zeros and the rest of its image gone.
A dump with a header is never archived to `7Z` or `ZIP` from its ORE either.

## PlayStation Network

No-Intro's PSN (Content) DAT lists each title's PKG under the name the CDN serves it by, with its `work.bin` license. Both import as they are.
