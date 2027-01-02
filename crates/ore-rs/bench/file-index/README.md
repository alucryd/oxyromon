# Validating sibling paths

For [#761](https://github.com/alucryd/oxyromon/issues/761), reuse the
last parent directory checked during parsing. The parser sees sorted
unique paths, so the directory cannot change while it checks subsequent
siblings. For each file reserve up to four extent slots initially. A
single-extent file then needs space for only one pair.

## Before and after

Medians from 15 fresh release processes per case in shuffled order,
pinned to one core on a Ryzen 7 7840HS, Linux. The baseline was
`a45e3b7d`. Each pair gives baseline and optimized values.

| OFT1 listing | Parse ms | Unpack through first hit ms | Process peak MiB |
| --- | ---: | ---: | ---: |
| 1,000 siblings | 0.192 → 0.123 | 0.249 → 0.180 | 3.6 → 3.6 |
| 100,000 siblings | 23.00 → 10.95 | 27.48 → 15.13 | 42.3 → 39.3 |
| 5,000 nested paths | 33.64 → 34.18 | 38.64 → 38.23 | 39.1 → 39.0 |

The nested case rarely reuses a parent. Its parse time increased by
about 1.6% in this run. The gain comes mainly from directories with
many children. On the 100,004-entry Switch fixture from #527, a separate
warm file test including open and fetch took 32.96 ms before, 31.10 ms
with reservation alone, 21.90 ms with parent reuse alone and 20.82 ms
with both. See [#535](https://github.com/alucryd/oxyromon/issues/535#issuecomment-8302350076)
for the cold runs and the full-tree comparisons.

## Method

The table uses generated listings with a 42-byte root directory name and
one-byte files named `clipNNNNNN.bin`, each backed by a single extent.
The nested case adds a numbered child directory per file, followed by
18 levels named `sub`, giving 100,001 entries including the root.
The in-memory timer starts with packed OFT1 bytes and includes decoding,
CRC-32C, parsing and binary search for the key three quarters of the way
through the listing. Peak RSS from GNU time includes fixture creation.
The separate Switch test uses actual OREs. To check a full listing
against the native tree on that fixture, run from the workspace root.

```sh
cargo test --release -p oxyromon-rom-enclosure --test file_index list_one_hundred_thousand_files -- --ignored --nocapture
```
