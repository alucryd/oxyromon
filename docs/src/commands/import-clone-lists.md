# import-clone-lists

Imports Retool's clone lists, such as those in [retool-clonelists-metadata](https://github.com/unexpectedpanda/retool-clonelists-metadata)'s `clonelists` folder, which `INFER_CLONES` reads to group titles a DAT names differently, as `Wipeout XL` and `Wipeout 2097`, and to elect one of a region's releases over another: see [Sorting and 1G1R](../sorting.md#clone-lists).

It changes no file: the next [`sort-roms`](sort-roms.md) uses the list.

```sh
oxyromon import-clone-lists "/path/to/clonelists/Sony - PlayStation (Redump).json"
```

A list goes to the system its name gives, `Sony - PlayStation (Redump)` to `Sony - PlayStation`, and is skipped when that system's DAT comes from another release group than the one the name ends with, as its URL tells.
A system has one list: importing another replaces it, and importing the same version again is skipped, unless forced.
Of each group, the titles are read, supersets among them, with their priorities and their filters on regions, languages and names.
Compilations, filters on the region order, and region-free search terms are skipped, and the import says how many.

```text
{{#include help/import-clone-lists.txt}}
```
