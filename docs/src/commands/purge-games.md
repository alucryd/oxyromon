# purge-games

Moves the files of games to their system's `Trash`, for you to delete afterwards with `purge-roms --trash`.

| | Your files |
| --- | --- |
| **Reads** | Nothing but the database |
| **Moves** | The games' files, to `Trash` |
| **Replaces** | Nothing |
| **Deletes** | Nothing |

```sh
oxyromon purge-games --system "%Game Boy" --game "%(Beta)%"
```

The games stay in the database, now missing, and `sort-roms` leaves their files where they are.
A file that also holds ROMs of a game not being purged, such as a merged arcade set, stays in place, and so does a multi-disc playlist until all its discs are purged.
`--game` takes SQL LIKE patterns, `%` matching any run of characters and `_` any one, as the other commands' do.
Without `--game`, it prompts for games among those with files.
`--incomplete` selects the games missing some of their files instead, without prompting: all of them in the systems selected, or those of them `--game` names.

```text
{{#include help/purge-games.txt}}
```
