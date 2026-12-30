# download-dats

What it does depends on where the DATs come from.

Importing an update moves files as [`import-dats`](import-dats.md) does.

| Command | Effect |
| --- | --- |
| `download-dats --redump` | Downloads and imports the Redump systems you pick |
| `download-dats --redump --update` | Downloads and imports newer DATs for the Redump systems you have |
| `download-dats --nointro --update` | Reports which of your No-Intro systems have an update, and downloads nothing |

No-Intro offers no direct downloads. Download its DATs from [DAT-o-MATIC](https://datomatic.no-intro.org) in your browser and import them with [`import-dats`](import-dats.md).
Without `--update`, or with `--force` or `--save`, `--nointro` fails and says so.

A DAT no newer than the imported one changes nothing, unless `--force` forces it.
A system that fails to download is reported and skipped, and the run then fails, naming it.
As with `import-dats`, an update keeps custom names and extensions, and `--force` reverts them.

```text
{{#include help/download-dats.txt}}
```
