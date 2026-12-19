# Nintendo 3DS

## Cards

3DS cards are `.3ds` images in No-Intro's DATs; the decrypted DAT is the one emulators play from.
oxyROMon keeps a card as its image, in 7Z or ZIP, or as an [ORE](ore.md), Zstandard by default, which reads quicker than LZMA2 for images up to 4 GiB.


## ORE

An ORE keeps a card's image whole, its unused space a run rather than data, and in a [store](ore.md#stores) a game's other versions cost next to nothing, as they differ by a few files: a sister version or a revision took 1-8% of the first's size. In numbers, see [How small](ore.md#how-small):

- **3DS:** an ORE a game is 16.7% larger than 7z (13 test cards), and 22% smaller in one store; a test library's 44 take 31.3 GB of 76.2 GB in one store, 30.4% less than standalone.

A plaintext card is cut along its file systems, each ExeFS and RomFS file starting chunks of its own, and the hashes its RomFS keeps of its files, about 0.8% of a card, are recomputed when the card is read rather than stored: an ORE of a test card is 0.8-1.2% smaller for it. Those hashes are checked as the card is written, in the same pass that stores it, so a card is read once, and a card whose hashes are wrong keeps them stored. An encrypted partition is kept as it is.

## eShop titles

CIAs are matched against No-Intro's eShop DATs by the files they hold, and kept as CIAs: they do not convert to ORE.

## Alloys

Undubs and translations of cards build from their recipes: see [Alloys](alloys.md).

## Keys

No 3DS operation needs a key yet.
[`import-keys`](keys.md#3ds) stores Azahar's `aes_keys.txt` for the decrypting to come.

## Playing

Azahar plays `.3ds` images, and its libretro core built with ORE plays OREs: see [Playing OREs](ore.md#playing-ores).
