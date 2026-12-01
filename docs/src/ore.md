# ORE

ORE is oxyROMon's own format, specified as ORE 1.0 in [crates/ore-rs/SPEC.md](https://github.com/alucryd/oxyromon/blob/develop/crates/ore-rs/SPEC.md) with conformance vectors: an ORE this version writes opens in every later one.

An ORE holds a GameCube, Wii, PlayStation 2, PlayStation 3, PSP, Xbox or Xbox 360 disc, a PlayStation Network package with its license when it has one, a cartridge's ROM, a floppy's image, or a CD or a Dreamcast GD-ROM as its cue sheet and tracks, an ORE a disc.
For a CD, the cue sheet is inside the ORE, so a CD is one file, which every ROM of the game points to.
Importing a CD ORE needs every track it holds to match the DAT; when its cue sheet is not the DAT's, import the DAT's, and it goes into the ORE in its place, its metadata alone written again.

Like RVZ, compressing a Wii ISO needs the Wii common key, and reading an ORE needs none.

**No emulator reads ORE yet**, so keep OREs for archival, and [`export-roms`](commands/export-roms.md) what you play: an ORE, thin or not, exports as the files it holds to `ORIGINAL`, `7Z` and `ZIP`, and as its ISO or cue sheet and tracks to `ISO` and `CHD`.

`ORE_COMPRESSION_ALGORITHM` and `ORE_PROFILE` trade size for reading speed: see [Formats](formats.md#settings).
[`convert-roms`](commands/convert-roms.md) lists what converts to and from ORE.

## Stores

With `ORE_STORE` on for a system, `convert-roms --format ORE` puts its OREs' chunks in one store, `.ore-store` in the system's directory, and each game becomes a thin ORE naming its chunks there.
A chunk that regional versions, revisions or a game's discs share is stored once, with Reed-Solomon parity that [`check-roms`](commands/check-roms.md) repairs from.
On the Game Boy libraries this was 11-34% under their 7z files, against about the same as 7z an ORE a game.

ISOs and cartridge ROMs, loose or in an archive, are written straight into the store, compressed once.
A game is checked and its original replaced once its batch is committed: the whole run's with `ORE_STORE_BATCH` at `run`, each game's with `game`, which writes far more as the store's last segment is copied each time.
A run that fails before leaves the originals and the database as they were.
CD games and CHDs are converted to standalone OREs first, then attached, which takes about twice as long.

Turning `ORE_STORE` off makes the run's OREs standalone again.
A store no game uses any more, once `convert-roms` has taken a system's last thin ORE out of it, to another format or standalone, is deleted; one with an ORE beneath its directory that cannot be read is kept, as that ORE may still need its chunks.

With `GROUP_SUBSYSTEMS` on, systems sharing a directory share its store, and its settings, `ORE_STORE`, `ORE_STORE_PARITY`, `ORE_STORE_BATCH` and `ORE_PROFILE`, are those of the base system, the one named as the directory is (`Nintendo - Wii U` for `Nintendo - Wii U (Digital) (CDN)`); a subsystem without its base system imported keeps its own.

A thin ORE reads only beneath its store's directory, which `sort-roms`' folders are; `export-roms --format ORE` detaches it.

### Maintaining a store

- [`check-roms`](commands/check-roms.md) checks a store whole, repairs what its parity covers, and reports its chunk count, what its dedup saved and what its parity costs.
- [`purge-roms`](commands/purge-roms.md) leaves the chunks of purged games in the store.
- [`compact-roms`](commands/compact-roms.md) drops the chunks no game uses any more, packs small groups together, and reseals segments with the current `ORE_STORE_PARITY`.
