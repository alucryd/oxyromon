# rebuild-roms

Rebuilds arcade sets with another merging strategy: split, non-merged, full non-merged or merged.

| | Your files |
| --- | --- |
| **Reads** | The sets of the arcade systems you pick |
| **Moves** | Nothing |
| **Replaces** | Each set's ZIP, by one of the new layout |
| **Deletes** | Sets the new layout has no use for, once their ROMs are in another |

```sh
oxyromon rebuild-roms --merging SPLIT
```

See [Arcade](../arcade.md#merging-strategies).

```text
{{#include help/rebuild-roms.txt}}
```
