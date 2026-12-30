# generate-playlists

Writes M3U playlists for multi-disc Redump games, so RetroArch can swap discs.

| | Your files |
| --- | --- |
| **Reads** | Nothing but the database |
| **Moves** | Nothing |
| **Replaces** | A playlist of the same name |
| **Deletes** | Nothing |

```sh
oxyromon generate-playlists --all
```

The playlists also tell `CHD_PARENTS` which discs belong together.
`sort-roms` moves playlists along with their games, but run this again after `convert-roms`.

```text
{{#include help/generate-playlists.txt}}
```
