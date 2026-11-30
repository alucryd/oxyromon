# check-roms

Hashes every ROM file of the selected systems again and moves corrupt ones to `Trash`.
`--size` also recomputes stored file sizes.

A system's [ORE store](../ore.md#stores) is checked whole too, what its parity covers repaired, and the check fails naming the games past repair.
The store check reports its chunk count, what its dedup saved and what its parity costs.
After the check, the store's chunk references are counted again: a store whose sizes drifted while games were rewritten or purged heals without a compaction, and a store no game uses any more is deleted.

```text
{{#include help/check-roms.txt}}
```
