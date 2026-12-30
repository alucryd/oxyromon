# config

Lists, reads, sets and unsets settings, and adds or removes entries of list settings.

It changes no file: a new preference applies to the next command.

```sh
oxyromon config --list
oxyromon config --add REGIONS_ONE EU
```

Every operation is global unless `-n/--system` scopes it to one system.
See [Configuration](../configuration.md) for how settings work, and the pages it links to for each setting.

```text
{{#include help/config.txt}}
```
