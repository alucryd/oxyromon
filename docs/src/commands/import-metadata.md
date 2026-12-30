# import-metadata

Imports the annotation files of the [oxyromon-metadata](https://github.com/alucryd/oxyromon-metadata) repository, which hold the per-release facts the DAT names don't carry: the languages a release ships, verified in the game, and its refresh rate where a system has a video standard; see [Sorting and 1G1R](../sorting.md#metadata).

It changes no file: the next [`sort-roms`](sort-roms.md) uses the annotations.

```sh
oxyromon import-metadata /path/to/oxyromon-metadata
```

Annotations are keyed by ROM SHA1, not by name: DATs rename games, the dumps' hashes don't change, and the annotation still matches after a rename.
A release matches a game holding all of its SHA1s, so a track two regions share doesn't lend one the other's languages, and a file without a `releases` list fails rather than clearing the system's annotations.

A file goes to the system its name gives, `Panasonic - 3DO Interactive Multiplayer (Redump).json` to `Panasonic - 3DO Interactive Multiplayer`, and is skipped when that system's DAT comes from another release group than the one the name ends with, as its URL tells.
A directory imports the JSON files it holds.
A system has one set of annotations: importing another file replaces it, and importing the same version again is skipped, unless forced.
Releases without a SHA1, with one that doesn't parse, or with a refresh rate that is none of `50`, `60` and `50/60` are skipped, and the import says how many.

```text
{{#include help/import-metadata.txt}}
```
