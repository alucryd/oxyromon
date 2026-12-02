# Nintendo 3DS

## Cards

3DS cards are `.3ds` images in No-Intro's DATs; the decrypted DAT is the one emulators play from.
oxyROMon keeps a card as its image, in 7Z or ZIP, or as an [ORE](ore.md), Zstandard by default, which reads quicker than LZMA2 for images up to 4 GiB.

In a [store](ore.md#stores), a game's other versions cost next to nothing, as they differ by a few files: a sister version or a revision took 1-8% of the first's size on test cards.
A store of 13 cards was 22% under their 7z files, and in a test library 44 cards take 31.7 GB of 76.2 GB: see [A whole library](ore.md#a-whole-library).

## eShop titles

CIAs are matched against No-Intro's eShop DATs by the files they hold, and kept as CIAs: they do not convert to ORE.

## Keys

No 3DS operation needs a key yet.
[`import-keys`](keys.md#3ds) stores Azahar's `aes_keys.txt` for the decrypting to come.

## Playing

Azahar plays `.3ds` images, and its libretro core built with ORE plays OREs: see [Playing OREs](ore.md#playing-ores).
