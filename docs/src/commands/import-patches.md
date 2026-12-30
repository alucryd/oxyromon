# import-patches

Imports BPS, IPS and XDELTA patches, named after their ROM files following RetroArch's softpatching convention.

| | Your files |
| --- | --- |
| **Reads** | The patch and the ROM it applies to |
| **Moves** | The patch, into your library beside its ROM |
| **Replaces** | With `--force`, the patch imported before and its deltas |
| **Deletes** | Nothing |

```sh
oxyromon import-patches /path/to/Game.bps
```

RetroArch applies them when it loads the ROM, and [`export-roms --patch`](export-roms.md) writes patched copies for everything else.

When oxyROMon can read the source ROM and apply the patch, it also saves a
verified [FLUX delta](../alloys.md#patching-an-image-or-file-with-alloyrs)
beside the original patch. For example, `Game.bps` gets `Game.flux`, and a
following `Game.ips1` gets `Game.flux1` against the result of the BPS.
The deltas move with the patches when sorting. Export still applies each
original patch once.

If the ROM is missing or conversion fails, the original patch stays imported.
Import the same patch again after adding the ROM to retry. Replacing a patch
with `--force` invalidates its delta and those of later patches in the chain.

It also imports [alloy](../alloys.md) recipes, either as `.toml` files or [ZIPs with their payload folders](../alloys.md#recipes-with-files), on the ROM of their first input, which they name, and builds the game each makes.

```text
{{#include help/import-patches.txt}}
```
