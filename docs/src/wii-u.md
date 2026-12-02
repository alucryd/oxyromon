# Wii U

## Discs

Wii U discs are WUDs, which Redump lists as ISOs, so that is what converting back to the original gives; a `.wud` found in the wild is matched and renamed all the same.
WUX compresses a WUD losslessly, as wudd dumps it and Cemu reads it.
[ORE](ore.md) keeps a disc losslessly too, and deduplicates the update partitions discs share through its store; a disc kept as an ORE exports to WUX and NUS through the WUD it rebuilds.

## Updates and DLC

Wii U updates and DLC are games of their own, as No-Intro's CDN DAT lists them: a folder per title, holding its TMD, ticket and content files as Nintendo's servers deliver them.
Each title keeps its files in a folder of its own, since every title names them alike.
A title folder is found by its TMD, and either a downloader's names (`title.tmd`, `00000000.app`) or No-Intro's (`tmd.32`, `00000000`) will do.
Converted to 7Z or ZIP, a title's folder becomes one archive in its place, and its files go back in their folder when converted or exported to ORIGINAL.

No-Intro lists each title once, with every version's TMD and every content any version used, while Nintendo's servers deliver only the newest version: a title counts as complete with its newest TMD and ticket, and the files that TMD lists, older TMDs and tickets being ignored.
No-Intro sometimes leaves a hashed content's H3 file out of its DAT, though a title installs only with every one: importing leaves such a file where it is, and exporting the title rebuilds it from its content and checks it against the TMD, which needs the Wii U common key.

A title needs its ticket to be decrypted: No-Intro lists every update with one, but no DLC, which Nintendo's servers deliver without one.
Importing a title's folder keeps the ticket a downloader made, when no DAT lists it, in a `wiiu_tickets` folder in oxyROMon's data directory, beside the keys, by title ID; importing the folder of a title already imported keeps it too.

## WUA

WUA is Cemu's archive of a title's decrypted game files: converting a disc to it drops the disc's encryption and layout, so it is an export-only format (`export-roms --format WUA`).
Exporting a Wii U disc (from WUD, ISO, WUX, ORE, or a legacy lossless WUA) or a NUS title to WUA writes a standalone plain WUA.
Exporting a disc to WUA adds the newest update and DLC in the library, from any system, matched by title ID, as Cemu bundles them.
Exporting to WUA decrypts a title with its ticket; DLC without a ticket is skipped with a warning.

Legacy lossless WUAs written by earlier versions can still be checked, exported, and converted back to WUX, ORE, or ISO when their `.update-partitions` store is beside them.
Importing one does not bring its store along, and warns of each update partition the library lacks.
`purge-roms` deletes `.update-partitions` entries that no WUA in the database needs any more, keeping them all if any WUA cannot be read.

## NUS

Exporting a disc to NUS writes the folder WUP Installer GX2 installs on a console: the disc's TMD, ticket and certificates, and the game's contents, each checked against the TMD.
Exporting a title for a console adds its ticket as `title.tik`, which WUP Installer GX2 needs.
A folder already in its place is only replaced if it holds nothing the export wouldn't write, as an earlier export of the same disc; otherwise the export fails and leaves it alone.
A disc's game partition holds the title's CDN contents byte for byte, so every `.app` and `.h3` matches No-Intro's CDN DAT; only `title.tmd` differs, as Nintendo signed one for the disc and another for its servers.

## ORE

An ORE keeps a disc, an update or a DLC decrypted, with what encrypts it back, so it compresses and still exports as the original, and in a [store](ore.md#stores) the update partitions discs share, and the versions of a title, are kept once. In numbers, see [How small](ore.md#how-small):

- **Wii U:** an ORE a game is 16.8% smaller than its WUA (10 test discs), and an update's or a DLC's 33.9% smaller than 7z (6 updates, 1 DLC); a test library's 45 take 148.1 GB of 646.2 GB in one store, 7.8% less than standalone.

## Keys

WUA and NUS need the disc's key and the Wii U common key, neither of which ships with oxyROMon: see [Keys](keys.md#wii-and-wii-u).

## Playing

Cemu plays WUD, WUX, WUA and NUS folders, and its libretro core built with ORE plays OREs of discs, updates and DLC, which need no key: see [Playing OREs](ore.md#playing-ores).
