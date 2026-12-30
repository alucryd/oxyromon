# compact-roms

Compacts the [ORE store](../ore.md#stores) of each system selected, once a directory shared by systems: the chunks no game uses any more go, as `purge-roms` and conversions leave them, small groups are packed together, and segments sealed with other parity than `ORE_STORE_PARITY` are sealed again with it, their groups copied as they are.

| | Your files |
| --- | --- |
| **Reads** | The [ORE store](../ore.md#stores) of each system you pick |
| **Moves** | Nothing |
| **Replaces** | The store's segments, repacked |
| **Deletes** | Stored chunks no game uses |

```sh
oxyromon compact-roms --all
```

`--recompress` decodes and packs every group again, the smallest the store gets, for a read and a write of all of it: worth it after many runs a game at a time.
It deletes no game, and a game reads on through it.

```text
{{#include help/compact-roms.txt}}
```
