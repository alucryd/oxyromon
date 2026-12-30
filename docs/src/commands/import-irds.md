# import-irds

Imports PlayStation 3 IRD files, which validate JB folders, the extracted form PS3 games are usually dumped in.

It records what each IRD lists, and changes no file.

```sh
oxyromon import-irds /path/to/Game.ird
```

Import a PS3 DAT first.
Each IRD goes to the game whose serial in the DAT is the IRD's; games sharing a serial are told apart by the disc's version, then by the firmware update it carries, which Redump names as `(FW3.50)`. An IRD whose serial no game has, as with a DAT without serials, goes to the game whose title is the IRD's.
With `--system`, an IRD matching several games, or none, is not imported: import it without `--system` to pick its game.
A game whose IRD was imported by an earlier version keeps it once its IRD is imported again.
See [PlayStation 3](../ps3.md) for what the IRD is then used for.

```text
{{#include help/import-irds.txt}}
```
