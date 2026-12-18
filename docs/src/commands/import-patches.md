# import-patches

Imports BPS, IPS and XDELTA patches, named after their ROM files following RetroArch's softpatching convention.
RetroArch applies them when it loads the ROM, and [`export-roms --patch`](export-roms.md) writes patched copies for everything else.

It also imports [alloy](../alloys.md) recipes, `.toml` files, on the ROM of their first input, which they name, and builds the game each makes.

```text
{{#include help/import-patches.txt}}
```
