# check-roms

Hashes every ROM file of the selected systems again and moves corrupt ones to `Trash`.
`--size` also recomputes stored file sizes.

With `-g`, checking a single game from a merged [arcade](../arcade.md) archive checks only that game's members and ignores sibling games' linked members in the same archive.
Unregistered members inside an archive fail the check and move it to `Trash`, except on arcade systems where they are reported as a warning instead.

A [NUP](../switch.md#nup) is also checked inside, each of its files against its SHA-256, so a NUP already corrupt when its DAT was made fails too.

A system's [ORE store](../ore.md#stores) is checked whole too, what its parity covers repaired, and the check fails naming the games past repair.
The store check reports its chunk count, what its dedup saved and what its parity costs.
After the check, the store's chunk references are counted again: a store whose sizes drifted while games were rewritten or purged heals without a compaction, and a store no game uses any more is deleted.

```text
{{#include help/check-roms.txt}}
```
