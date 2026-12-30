# purge-irds

Removes the ROMs an IRD import created, moving their files to the system's `Trash` directory.

| | Your files |
| --- | --- |
| **Reads** | Nothing but the database |
| **Moves** | The files of the JB folder, to `Trash` |
| **Replaces** | Nothing |
| **Deletes** | The record of the IRD |

```sh
oxyromon purge-irds --system "%PlayStation 3" "Game (Europe)"
```

The game is no longer a JB folder afterwards, so a different IRD can be imported.

```text
{{#include help/purge-irds.txt}}
```
