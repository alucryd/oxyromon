# Nintendo 3DS

## Cards

3DS cards are `.3ds` images in No-Intro's DATs; the decrypted DAT is the one emulators play from.
oxyROMon keeps a card as its image, in 7Z or ZIP, or as an [ORE](ore.md), Zstandard by default, which reads quicker than LZMA2 for images up to 4 GiB.


## ORE

An ORE keeps a card's image whole, its unused space a run rather than data, and in a [store](ore.md#stores) a game's other versions cost next to nothing, as they differ by a few files: a sister version or a revision took 1-8% of the first's size. In numbers, see [How small](ore.md#how-small):

- **3DS:** an ORE a game is 16.7% larger than 7z (13 test cards), and 22% smaller in one store; a test library's 44 take 31.3 GB of 76.2 GB in one store, 30.4% less than standalone.

A plaintext card is cut along its file systems, each ExeFS and RomFS file starting chunks of its own, and the hashes its RomFS keeps of its files, about 0.8% of a card, are recomputed when the card is read rather than stored: an ORE of a test card is 0.8-1.2% smaller for it. Those hashes are checked as the card is written, in the same pass that stores it, so a card is read once, and a card whose hashes are wrong keeps them stored. With your [keys](#keys) imported, an encrypted card's partitions are stored decrypted, each NCCH's ExeFS and RomFS under its own key, every hash checked first, and cut at their files as a plaintext card's are, so an encrypted card shares its files with the decrypted one in a store; the hashes its RomFS keeps are stored rather than recomputed. A partition that does not check out, or that uses a seed or a fixed key, and any partition without keys, is kept as it is. The ORE gives back the encrypted card byte for byte.

## eShop titles

No-Intro's eShop DATs list a title as its CDN folder: its contents, named after their IDs, and its `tmd`.
A CIA is matched against them by the files it holds.
When a DAT lists several versions, oxyromon reads the newest TMD directly from the CIA to determine which contents the title needs. If a CIA omits a required file, you can import that file separately even when the DAT gives it a different name.
Older versions are ignored unless several renamed files of the same size could satisfy a required record. In that case the title stays partial until all candidates are present.

A title converts to an [ORE](ore.md), from its CDN folder or a CIA.
A CIA is unpacked into its CDN folder first, its ticket kept beside the contents as `cetk`, as the CDN serves it, its certificates appended, and [`ORIGINAL`](commands/convert-roms.md) gives back the CDN folder, not the CIA.
If the DAT names a content differently, oxyromon uses its original ID for decryption and restores the file under its DAT name.
With your [keys](#keys) imported, each content is stored decrypted: its title key unwrapped from the ticket, then each NCCH's ExHeader, ExeFS and RomFS decrypted under its own key, every hash checked first.
A test library's contents took 48% of their size decrypted, against 100% encrypted, and an ORE 58-81% of its title. In a [store](ore.md#stores), an update cost 0-4% of the one before.
A content that does not check out, or that uses a seed or a fixed key, keeps that layer encrypted, and without keys a title is kept as it is.
The ORE gives back the CDN folder byte for byte, its ticket included, so keep it private.

## Exporting to CIA

[`export-roms`](commands/export-roms.md) `CIA` packs a title's CDN folder, loose, archived or in an ORE, into a CIA, which installs on a console or in Azahar, and copies a title imported as a CIA as it is.
Packing takes the newest TMD and the contents it lists, and the title's ticket, `cetk` or its newest `cetk.<version>`, with the certificates the CDN appends to it.
Without one, a generic ticket is built from the title key your console's `encTitleKeys.bin` gives, with the XS certificate from its `certs.db`, both [imported](keys.md#3ds): it is unsigned, as GodMode9's "pirate legit" CIAs are, and grants every content, so it installs on a console that skips signature checks, with custom firmware, and in Azahar.
A title with neither is skipped with a warning.
A content the DAT names otherwise than by its ID is found by its size, and one that shares its size with another file cannot be told apart, which stops the export.
The CIA has no meta section, whose icon the title's ExeFS holds anyway: packing a retail CIA's own files gives it back byte for byte but for that.

## Alloys

Undubs and translations of cards build from their recipes: see [Alloys](alloys.md).

## Keys

Storing an eShop title decrypted needs Azahar's `aes_keys.txt`, imported with [`import-keys`](keys.md#3ds): its generator constant, `slot0x3DKeyX` and the `common` keys unwrap the title key, and the `slot0x2C`, `slot0x25`, `slot0x18` and `slot0x1B` KeyXs decrypt the NCCHs.
Cards need no key.

## Playing

Azahar plays `.3ds` images, and its libretro core built with ORE plays OREs: see [Playing OREs](ore.md#playing-ores).
