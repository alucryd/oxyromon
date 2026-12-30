# Configuration

Settings are stored in the database and managed with the [`config`](commands/config.md) command:

```sh
oxyromon config --list                         # every setting
oxyromon config --get REGIONS_ONE              # one setting
oxyromon config --set PREFER_FORMAT 7Z         # set one
oxyromon config --add DISCARD_FLAGS "Virtual Console"  # add an entry to a list
oxyromon config --system "%PlayStation" --set PREFER_FORMAT CHD  # for one system only
```

Settings are global by default.
Pass `-n/--system` to override one for a single system, which then falls back to the global value when unset. Lists set empty for a system stay empty: `--inherit <KEY>` drops its own value instead, so that it follows the global one again.
The [web UI](web-ui.md) edits global and per-system settings too.

## Lists

Settings that hold several values, such as `REGIONS_ONE`, take them one at a time:

```sh
oxyromon config --add REGIONS_ONE EU
oxyromon config --add REGIONS_ONE US
oxyromon config --get REGIONS_ONE     # EU|US
oxyromon config --remove REGIONS_ONE US
```

`REGIONS_ONE`, `LANGUAGES_ONE`, `ELECTION_ORDER` and the CHD codecs are ordered, best first: a new value goes last, so to change the order, remove the values and add them again.
The other lists have no order.

## Where each setting is described


- The directories, below.
- The sorting settings in [Sorting and 1G1R](sorting.md#settings).
- The format settings in [Formats](formats.md#settings).
- The settings that shape directories in [Directory layout](directory-layout.md).
- The arcade settings in [Arcade](arcade.md#sorting).
- `CUSTOM_SYSTEM`, which only a system can have, in [import-roms](commands/import-roms.md#custom-systems).

## Directories

| Setting         | Description                                                       | Default                     |
| --------------- | ----------------------------------------------------------------- | --------------------------- |
| `ROM_DIRECTORY` | Your ROM library                                                  | `~/Emulation`               |
| `TMP_DIRECTORY` | Scratch space for conversions and uploads, at least 8 GB for DVDs | The system's temp directory |

The directory must exist before you set it. When it doesn't, `config --set` fails and keeps the previous one.
If it goes missing later, as when its disk is not mounted, the setting stays, for when it is back.
ROM file paths are stored relative to their system's `ROM_DIRECTORY`.
Changing it moves no files: oxyROMon looks for them under the new directory, and still finds those left in the global one until `sort-roms` moves them.

## Environment variables

The database, `oxyromon.db`, lives in the platform's data directory, under `oxyromon`:

- **Linux:** `~/.local/share/oxyromon`
- **macOS:** `~/Library/Application Support/oxyromon`
- **Windows:** `%APPDATA%\oxyromon`

These environment variables change where things go:

| Variable                  | Purpose                                                           |
| ------------------------- | ----------------------------------------------------------------- |
| `OXYROMON_DATA_DIRECTORY` | The directory holding the database                                |
| `OXYROMON_ROM_DIRECTORY`  | The initial `ROM_DIRECTORY`, used only until it is set            |
| `OXYROMON_TMP_DIRECTORY`  | The initial `TMP_DIRECTORY`, used only until it is set            |
| `OXYROMON_LOG_LEVEL`      | Log verbosity, in [env_logger](https://docs.rs/env_logger) syntax |

The data directory also holds the keys [`import-keys`](keys.md) stores.
