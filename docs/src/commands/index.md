# Commands

Every command has its page here, with what `oxyromon <command> --help` prints.

| To                          | Use                                                                                                              |
| --------------------------- | ---------------------------------------------------------------------------------------------------------------- |
| Set oxyROMon up             | [config](config.md), [import-keys](import-keys.md), [benchmark](benchmark.md), [info](info.md)                    |
| Say which games exist       | [import-dats](import-dats.md), [download-dats](download-dats.md), [create-dats](create-dats.md), [import-irds](import-irds.md) |
| Refine the 1G1R election    | [import-clone-lists](import-clone-lists.md), [import-metadata](import-metadata.md)                                |
| Add files                   | [import-roms](import-roms.md), [import-patches](import-patches.md)                                               |
| Organize them               | [sort-roms](sort-roms.md), [generate-playlists](generate-playlists.md), [rebuild-roms](rebuild-roms.md)           |
| Change or copy them         | [convert-roms](convert-roms.md), [export-roms](export-roms.md)                                                   |
| Look after them             | [check-roms](check-roms.md), [compact-roms](compact-roms.md)                                                     |
| Remove things               | [purge-roms](purge-roms.md), [purge-games](purge-games.md), [purge-irds](purge-irds.md), [purge-systems](purge-systems.md) |
| Use it from somewhere else  | [server](server.md), [mcp](mcp.md)                                                                               |

## Naming a system

`-s`/`--system` takes a system's whole name, in any case, and `%` stands for any part of it.
`-s "%Game Boy"` selects `Nintendo - Game Boy`, `-s "%Game Boy%"` its Color and Advance successors too, and `-s "Game Boy"` neither, which is an error.
Leave the flag out to pick systems from a list.

```text
{{#include help/oxyromon.txt}}
```

`mcp` needs the `mcp` feature, and `server` the `server` feature; the release binaries have both.
