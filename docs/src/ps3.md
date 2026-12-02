# PlayStation 3

## JB folders and IRDs

PS3 games are usually dumped as JB folders, their extracted files.
An IRD file validates a JB folder: import a PS3 DAT first, then the IRDs with [`import-irds`](commands/import-irds.md), then the folders with `import-roms`.
If the DAT doesn't come from Redump, make sure its name contains `PlayStation 3`.
Only IRD version 9, the latest, is supported.

A game counts as complete without its `PS3_CONTENT`, `PS3_EXTRA` and `PS3_UPDATE` directories.
When an IRD no longer matches a file already in its JB folder, that file is imported again or moved to `Trash`.
[`purge-irds`](commands/purge-irds.md) removes what an IRD import created, so a different IRD can be imported.

## Rebuilding the Redump ISO

The IRD is kept with its game: with it, [`convert-roms`](commands/convert-roms.md) rebuilds the Redump ISO from the JB folder, checked against the DAT, with `--format ORIGINAL`, and extracts the ISO back to its JB folder with `--format JB`.
Its disc key is derived from the IRD, so no `.dkey` is needed.
A JB folder converts to `ORE` the same way, as the ISO it rebuilds.

A JB folder needs its system update, `PS3_UPDATE/PS3UPDAT.PUP`.
`import-roms` imports a `PS3UPDAT.PUP`, loose or in a JB folder, to `PS3_UPDATE/<version>/` in the system's directory, once for every JB folder whose IRD lists it, as every disc built on that firmware carries the same file.

## Disc keys

An IRD's disc key is also added to `ps3_keys.txt` in oxyROMon's data directory, for an ISO of the disc wherever it comes from.
For an ISO with no IRD, import Redump's `.dkey` file with [`import-keys`](keys.md#playstation-3).
Converting a PS3 ISO to ORE decrypts it with its key, which the ORE keeps, so that its data compresses: without one, it is stored encrypted, still bit-exact, a few percent smaller.

## ORE

An ORE keeps a disc decrypted with its key, which it carries, so its data compresses, and in a [store](ore.md#stores) what regional versions share is kept once. In numbers, see [How small](ore.md#how-small):

- **PlayStation 3:** a test library's 933 OREs, discs and PlayStation Network packages, take 330.0 GB of 440.8 GB in one store, 12.7% less than standalone.

## PlayStation Network

PlayStation Network entries, a PKG and its RAP when the DAT lists one, convert to and from ORE.
The package's data region is stored decrypted under the retail PKG key, a constant of the format the reader ships, so it compresses, 84.1% of what the CDN serves across a measured library.
The RAP, when there is one, rides as the package's second member.
No key file is needed to open or export one.

## Playing

RPCS3 plays ISOs and JB folders, and its libretro core built with ORE plays OREs: see [Playing OREs](ore.md#playing-ores).
