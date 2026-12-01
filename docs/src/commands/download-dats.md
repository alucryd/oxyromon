# download-dats

Redump offers direct downloads, so this can download and import new Redump systems and update those you have.
A DAT no newer than the imported one changes nothing, unless `-f` forces it.
A system that fails to download is reported and skipped, and the run then fails, naming it.
No-Intro offers no direct downloads, so for No-Intro it only reports which systems have an update.
As with `import-dats`, an update keeps custom names and extensions, and `-f` reverts them.

```text
{{#include help/download-dats.txt}}
```
