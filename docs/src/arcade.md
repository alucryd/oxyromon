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
A MAME `<disk>` CHD, CD, DVD, hard disk or LaserDisc, is matched by the CHD SHA-1 its DAT lists and placed in its game's folder, as `<game>/<disk>.chd`.
In a system that is not arcade, such as a software list's imported without `--arcade`, it is named after its game instead, as any other file is, unless its game has several disks: each then keeps its disk's name in its game's folder, as in an arcade system.
A CHD whose CHD SHA-1 is that of a `<disk>` not imported yet goes to that disk before its image is matched against any game: a Redump CHD that is not imported yet and that a software list also lists as a disk goes to the software list, unless `-s` narrows the search to the Redump system.
When several such disks match and the choice between them is skipped, at the prompt or by `-u skip`, the CHD is left where it is and its image is not matched either: narrow the search with `-s` instead.
The CHD of an imported game, a `<disk>`'s or any other, is that game's file and no duplicate of it: importing it again, with `-f`, through a symlink, in a symlinked folder or in a system's own `ROM_DIRECTORY`, leaves it where it is, even when a `<disk>` not imported yet lists it, which then needs a copy of its own, or a symlink to it in the disk's place.
Such a symlink is registered for the disk whose place it is in, whichever disk listing the CHD was chosen at the prompt or by `-u first`, and the output names it.
A missing `<disk>` gets no empty file in its place, as an empty ROM its game lists does: the game stays incomplete until its CHD is imported.
`PREFER_FORMAT` takes only `ORIGINAL` and `ZIP` for them.
Arcade games stored as archives stay as they are in the [directory layout](directory-layout.md).

### Adopting merged sets in place

If you already have a merged arcade ZIP collection (for example, from RomVault or ClrMamePro, including Zstandard-compressed ZIPs) stored beneath the system's or global `ROM_DIRECTORY`, you can adopt it directly with [`import-roms`](commands/import-roms.md) `--in-place` instead of extracting and re-merging every archive:

```sh
oxyromon import-roms --system "FBNeo" --in-place /path/to/rom/directory/FBNeo
```

`--in-place` requires `-s` matching a single Split or Merged arcade system. It stream-verifies every ZIP member's decompressed bytes against all DAT hashes (CRC32, MD5, and SHA1) in memory without writing temporary files, and registers each game's ROMs against the ZIP that holds them, where it is; copies of a parent's or BIOS's ROMs bundled in another game's ZIP are left out. When clone ROMs are adopted inside a parent's ZIP, the system's merging strategy updates from `Split` to `Merged` automatically.

It adopts only files with a lowercase `.zip` extension, and passes over one outside `ROM_DIRECTORY`, under a `Trash` directory, tracked by another system, or holding a member whose path is unsafe (absolute, or climbing out with `..`), which `check-roms` would move to the trash. A ZIP it cannot read fails the import when named on its own, and is reported and passed over in a directory walk. Point it at the directory that holds the set rather than at all of `ROM_DIRECTORY`: an untracked ZIP named after one of the system's games is hashed, and adopted if its contents match, whichever system it was meant for.

Incomplete sets, extra unmatched members, and conflicts are reported as warnings without falling back to loose extraction. Re-running `--in-place` skips already-registered archives cleanly; pass `--force` to re-verify a replaced archive and update or clear stale ROM links.

Once adopted, each ZIP is an ordinary managed oxyROMon file: [`sort-roms`](commands/sort-roms.md) will move or rename it into the expected layout (and generate clone stubs when `ARCADE_CLONE_STUBS` is enabled), and [`rebuild-roms`](commands/rebuild-roms.md) can rebuild or split it normally. `PREFER_FORMAT` auto-conversion is skipped during `--in-place` adoption so existing archives remain untouched.

## Sorting

Arcade systems sort by set type instead of region.
`REGIONS_ALL_ARCADE` and `REGIONS_ONE_ARCADE` say which of `bios`, `parent` and `clone` go to the system directory and to `1G1R`.
With both empty, everything stays in the system directory, and otherwise the types left out are discarded, but a merged set doesn't go to `Trash` while you keep one of its clones.

## Merging strategies

[`rebuild-roms`](commands/rebuild-roms.md) rebuilds arcade sets with another merging strategy:

- **Split:** each set holds only its own files.
- **Non-merged:** each set also holds its parent's files.
- **Full non-merged:** each set also holds its parent's files and the BIOS files it needs.
- **Merged:** a parent's ZIP also holds its clones' files, each stored once. A clone's file whose name the parent already uses with other contents goes under `<clone>/`, as ClrMamePro does. Games in ZIPs or loose files are merged, a loose parent into a ZIP of its own; convert 7z sets to ZIP with `convert-roms` first.

## Clone stubs

RetroArch lists a game per file, so a merged set's clones, whose files are in their parent's ZIP, never appear in its playlists.
MAME, HBMAME and FBNeo cores only need a clone's name: given an empty ZIP named after the clone beside its parent's, they load the clone from the parent's ZIP.

With `ARCADE_CLONE_STUBS` on for a merged arcade system, [`sort-roms`](commands/sort-roms.md) writes such a stub, 22 bytes, for each complete clone it keeps whose own files, CHDs aside, are all in its parent's ZIP, beside that ZIP wherever it goes, `1G1R` included.
It moves them along with their parents, deletes those of clones or parents it discards, and deletes them all once the setting is off or the set is no longer merged.
[`purge-roms`](commands/purge-roms.md) leaves them, and [`rebuild-roms`](commands/rebuild-roms.md) puts each clone's own ZIP in its stub's place when it unmerges a set.
