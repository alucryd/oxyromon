# check-roms

Hashes every ROM file of the selected systems again and moves corrupt ones to `Trash`.
A ROM in a ZIP archive must match every hash its DAT lists (CRC32, MD5 and SHA1), and a mismatch moves the whole archive to `Trash`.
Other ROMs, and every ROM of a system whose DAT declares a header, such as the NES, are checked by their CRC32, or by MD5 or SHA1 when the DAT lists no CRC32.
`--size` also recomputes stored file sizes.

With `-g`, checking a single game from a merged [arcade](../arcade.md) archive checks only that game's members and ignores sibling games' linked members in the same archive.
Unregistered members inside an archive fail the check and move it to `Trash`, except on arcade systems where they are reported as a warning instead.

A system's [ORE store](../ore.md#stores) is checked whole too, what its parity covers repaired, and the check fails naming the games past repair.
The store check reports its chunk count, what its dedup saved and what its parity costs.
After the check, the store's chunk references are counted again: a store whose sizes drifted while games were rewritten or purged heals without a compaction, and a store no game uses any more is deleted.

```text
{{#include help/check-roms.txt}}
```
