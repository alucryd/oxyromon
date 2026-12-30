# purge-systems

Removes systems and their ROMs from the database and moves their files to `Trash`, for you to delete afterwards.

| | Your files |
| --- | --- |
| **Reads** | Nothing but the database |
| **Moves** | All the system's files, to its `Trash` |
| **Replaces** | Nothing |
| **Deletes** | The system, its games and its settings, from the database only |

```sh
oxyromon purge-systems --system "%Game Boy"
```

```text
{{#include help/purge-systems.txt}}
```
