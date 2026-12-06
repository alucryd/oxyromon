# Arcade

Arcade support is a work in progress.

## Importing DATs

A DAT that lists machines, like MAME's, is imported as an arcade system by [`import-dats`](commands/import-dats.md).
The output of MAME's or HBMAME's `-listxml` is read directly too: having no header, its system is named after the file, which `-n` overrides, and versioned after the build.
FBNeo's arcade DATs list games, so import them with `-a` to make them arcade.
An update keeps a system arcade, and `-f` without `-a` reverts it.

MAME ships separate DATs for ROMs, CHDs and more.
Turn `GROUP_SUBSYSTEMS` on and name them `MAME (ROMs)`, `MAME (CHDs)` and so on, so they share a `MAME` directory that MAME reads as is.

Where to find the DATs: MAME's on [Progetto-Snaps](https://www.progettosnaps.net/index.php), FBNeo's on [libretro](https://git.libretro.com/libretro/FBNeo/-/tree/master/dats).

## Importing ROMs

Arcade systems accept uncompressed files, ZIP and CHD.
`PREFER_FORMAT` takes only `ORIGINAL` and `ZIP` for them.
Arcade games stored as archives stay as they are in the [directory layout](directory-layout.md).

### Adopting merged sets in place

If you already maintain a verified merged arcade ZIP collection (for example, a RomVault Zstandard or ClrMamePro merged set, including on a read-only mount) beneath the system's or global `ROM_DIRECTORY`, adopt it with [`import-roms`](commands/import-roms.md) `--in-place`:

```sh
oxyromon import-roms -s "FBNeo" --in-place /path/to/rom/directory
```

`--in-place` requires `-s` matching a single Split or Merged arcade system, verifies every ZIP member's decompressed bytes against all DAT hashes (CRC32, MD5, and SHA1) in memory without writing temporary files, and registers parent, clone, and BIOS ROMs directly against their existing ZIP paths. Archives are never moved, renamed, recompressed, extracted, or deleted, and 0-byte or non-ZIP files are skipped untouched. When clone ROMs are adopted inside a parent's ZIP, the system's merging strategy updates from `Split` to `Merged` automatically.

Incomplete sets, extra unmatched members, and conflicts are reported as warnings without falling back to loose extraction or marking incomplete clones `Full`. Re-running `--in-place` skips already-registered archives cleanly; pass `--force` to re-verify a replaced archive and update or clear stale ROM links in place.

On writable libraries whose adopted archives live in the system directory, enabling `ARCADE_CLONE_STUBS` and running [`sort-roms`](commands/sort-roms.md) generates 22-byte launcher stubs beside each adopted parent ZIP for complete clones.

## Sorting

Arcade systems sort by set type instead of region.
`REGIONS_ALL_ARCADE` and `REGIONS_ONE_ARCADE` say which of `bios`, `parent` and `clone` go to the system directory and to `1G1R`.
With both empty, everything stays in the system directory, and otherwise the types left out are discarded.

## Merging strategies

[`rebuild-roms`](commands/rebuild-roms.md) rebuilds arcade sets with another merging strategy:

- **Split:** each set holds only its own files.
- **Non-merged:** each set also holds its parent's files.
- **Full non-merged:** each set also holds its parent's files and the BIOS files it needs.
- **Merged:** a parent's ZIP also holds its clones' files, each stored once. A clone's file whose name the parent already uses with other contents goes under `<clone>/`, as ClrMamePro does. Sets must be ZIPs: convert loose sets with `convert-roms` first.

## Clone stubs

RetroArch lists a game per file, so a merged set's clones, whose files are in their parent's ZIP, never appear in its playlists.
MAME, HBMAME and FBNeo cores only need a clone's name: given an empty ZIP named after the clone beside its parent's, they load the clone from the parent's ZIP.

With `ARCADE_CLONE_STUBS` on for a merged arcade system, [`sort-roms`](commands/sort-roms.md) writes such a stub, 22 bytes, for each complete clone it keeps, beside its parent's ZIP wherever that goes, `1G1R` included.
It moves them along with their parents, deletes those of clones or parents it discards, and deletes them all once the setting is off or the set is no longer merged.
[`purge-roms`](commands/purge-roms.md) leaves them, and [`rebuild-roms`](commands/rebuild-roms.md) puts each clone's own ZIP in its stub's place when it unmerges a set.
