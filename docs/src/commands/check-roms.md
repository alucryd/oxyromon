# check-roms

Hashes every ROM file of the selected systems again and compares it with its DAT.

| | Your files |
| --- | --- |
| **Reads** | Every file of the systems you pick |
| **Moves** | A corrupt file, to `Trash` |
| **Replaces** | Damaged blocks of an [ORE store](#ore-stores), rebuilt from its parity |
| **Deletes** | An ORE store no game uses any more |

The games of a corrupt file then miss its ROMs: import a good copy to replace them. The corrupt file stays in `Trash`, where [`sort-roms`](sort-roms.md) leaves it, until you [empty it](../maintenance.md#before-emptying-trash).
An archive goes there whole, with the good ROMs in it: `import-roms --force` on it takes them back.

`--report-only` leaves files, stores and the database as they are, and only lists what is wrong.
`--size` also recomputes stored file sizes.

```sh
oxyromon check-roms --all --report-only                    # look, change nothing
oxyromon check-roms --all                                  # move corrupt files to Trash
oxyromon check-roms --system "%PlayStation 2" --strict     # and fail unless everything is good
```

## Reading the summary

| Result           | What happened                                          | What to do                                             |
| ---------------- | ------------------------------------------------------ | ------------------------------------------------------ |
| Passed           | It was read whole and matches its DAT                  | Nothing                                                |
| Failed           | It doesn't match                                       | Check again without `--report-only`, which moves it to `Trash`, then import a good copy |
| Moved to Trash   | It failed and is now in `Trash`, still on disk         | Import a good copy, then empty `Trash`                 |
| Repaired         | A store's damaged blocks were rebuilt from its parity  | Check the health of the disk                           |
| Skipped          | It is missing or couldn't be read: **not verified**    | Restore it, or forget it with [`purge-roms -m`](purge-roms.md) |
| Needs attention  | A store or an alloy recipe is past repair, or the check itself failed | Restore a backup, or import the games again |

A file that failed but couldn't be moved, as when `Trash` can't be written to, stays in place and is listed as failed.
With `--report-only`, a damaged store is also listed as failed, whether or not its parity can repair it: only a check that repairs can tell.
Each move is recorded before the next file is read, so you can stop a check at any time and run it again.

## Exit status

`check-roms` exits with 0 even when it moved corrupt files or skipped some.
It exits with 1 when something needs attention, or when a corrupt file couldn't be moved to `Trash`.
With `--strict`, it also exits with 1 when a file failed or was skipped, or when there was no file to check. A repaired store doesn't count as a failure.

## Archives and containers

With `-g`, checking a single game from a merged [arcade](../arcade.md) archive checks only that game's members and ignores sibling games' linked members in the same archive.
Unregistered members inside an archive fail the check and move it to `Trash`, except on arcade systems where they are reported as a warning instead.
The ROM of another game that has its own file elsewhere does not fail the archive: `convert-roms` leaves such ROMs in an archive it keeps until [all its games are extracted](convert-roms.md#what-happens-to-the-original).
In a system with a header, or when the DAT lists no CRC, it still does.

A [NUP](../switch.md#nup) is also checked inside, each of its files against its SHA-256, so a NUP already corrupt when its DAT was made fails too.

A [CIA](../3ds.md#eshop-titles) is checked by the contents and the TMD its DAT lists, or whole when the DAT lists the CIA itself. Its ticket and meta section, which no DAT lists, aren't checked.

## CHDs

A MAME `<disk>` [CHD](../arcade.md#importing-roms) is checked in place with chd-rs: every hunk is read and its overall SHA-1 computed again, then matched against the CHD SHA-1 its DAT lists.
A clone's delta CHD is read through its parent's CHD, in the same folder or its parent's.
A corrupt CHD, or one whose SHA-1 is not the DAT's, fails like any other ROM file.
So does an uncompressed CHD put in place of an imported disk's: it records no SHA-1, so it cannot be verified, nor imported as a disk in the first place.
A CHD linked to several disks, as an earlier `import-roms` left two disks of one name saved to the same file, is the disk whose SHA-1 it has, even one of a game that is incomplete or that `-g` leaves out: the others let go of it with a warning and read as missing, their games no longer complete in whichever system lists them, and it fails only when it is none of them; linked to a game's image too, a Redump game's that a software list also lists as a disk, it stays as long as it holds that image.

Any CHD whose file is read and does not open as a CHD, cut short or with a damaged header or map, fails too.
The CHD of a CD whose DAT lists its tracks is checked track by track, and fails too when it holds more or fewer than the DAT lists.
That of a Dreamcast GDI set must hold its tracks in the order of its loose `.gdi` sheet, or in any order when the sheet is archived or damaged: a damaged sheet goes to `Trash` alone.
Like any other file, a CHD that is not there, deleted or behind a symlink that leads nowhere, or that the operating system will not open, for want of a permission or through a symlink that loops, is skipped with a warning: nothing was read that shows it corrupt.
A delta CHD whose parent's CHD is not in the collection cannot be verified: it is skipped with a warning, neither failed nor moved.
Nor can one whose parent's CHD is missing, cannot be read or fails its own check: the parent is skipped or fails in its own turn, and the delta is skipped with a warning.
Either still fails when the SHA-1 its own header records is not the DAT's, as after a DAT update that lists a new dump.
The summary counts the files skipped.

## ORE stores

A system's [ORE store](../ore.md#stores) is checked whole too, what its parity covers repaired, and the check fails naming the games past repair.
The store check reports its chunk count, what its dedup saved and what its parity costs.
After the check, the store's chunk references are counted again: a store whose sizes drifted while games were rewritten or purged heals without a compaction, and a store no game uses any more is deleted.

## Usage

```text
{{#include help/check-roms.txt}}
```
