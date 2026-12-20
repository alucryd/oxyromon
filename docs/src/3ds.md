# Nintendo 3DS

## Cards

3DS cards are `.3ds` images in No-Intro's DATs; the decrypted DAT is the one emulators play from.
oxyROMon keeps a card as its image, in 7Z or ZIP, or as an [ORE](ore.md), Zstandard by default, which reads quicker than LZMA2 for images up to 4 GiB.


## ORE

An ORE keeps a card's image whole, its unused space a run rather than data, and in a [store](ore.md#stores) a game's other versions cost next to nothing, as they differ by a few files: a sister version or a revision took 1-8% of the first's size. In numbers, see [How small](ore.md#how-small):

- **3DS:** an ORE a game is 16.7% larger than 7z (13 test cards), and 22% smaller in one store; a test library's 44 take 31.3 GB of 76.2 GB in one store, 30.4% less than standalone.

With your [keys](#keys) imported, oxyROMon checks each encrypted partition's hashes before storing it decrypted. A partition stays encrypted if keys are missing, verification fails or it uses a system title's fixed key. Restoring the card gives you the original image byte for byte, including its NCCH flags.

Each ExeFS and RomFS file starts its own chunks, so encrypted and decrypted copies can share files in a store. An emulator can read the game partition's indexed files by path in plaintext. Both features work on plaintext partitions and those oxyROMon could decrypt.

As it writes the ORE, oxyROMon checks the RomFS level 2 hashes against the file data. It stores a table that fails this check and regenerates a verified table on read, saving about 0.8% of a card. **Encrypted cards with regenerated tables need an ORE reader that supports `sha256-ctr` on 3DS.** Older OREs still read as before.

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
A content that does not check out, needs a seed that has not been [imported](keys.md#3ds), or uses a system title's fixed key keeps that layer encrypted, and without keys a title is kept as it is.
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
Plaintext cards need no keys. To store encrypted card partitions decrypted, import the same NCCH keys and generator constant. A card has no ticket.

## Playing

Emulators using ORE can request a decrypted view of a card or an eShop title with `SMELT_OPEN_DECRYPTED`. The reader sets the `NoCrypto` flag on each NCCH it can serve decrypted. For cards, the view also includes the plaintext RomFS hash tables. The original image, its hashes and exports stay unchanged.

The view can only use layers that oxyROMon decrypted when writing the ORE. If only the outer CDN encryption was removed, the inner NCCH stays encrypted. If you imported keys after converting a game, rebuild its ORE from the original dump to use them.

Azahar plays `.3ds` images, and its libretro core built with ORE plays OREs: see [Playing OREs](ore.md#playing-ores).
