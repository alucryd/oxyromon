# Store writes for small alloys

For [#534](https://github.com/alucryd/oxyromon/issues/534), **batch independent
outputs when they can be published together**. With the existing
`StoreBatch` API, two 3DS undubs needed one rewrite of both indexes and
one segment seal. Store writes fell from 19.97 MB to 10.01 MB. Direct
compilation also avoided writing two 1 GiB temporary images. The two
optimizations save different writes.

Keep the current folding limit for now. Folding trades extra copying for
fewer small segments, each of which otherwise needs at least 64 KiB of
parity at these settings. Batching stops the repeated copying within a run.
If frequent isolated edits matter, measure a lower fold limit against
segment count and space over a longer sequence first.

The index pair accounted for 98% of store writes on the undubs even in
one batch. Incremental updates warrant a separate design if large indexes
still cost too much after batching. That design needs to specify crash
recovery between copies, atomic publication of reference counts and new
segments, and how existing readers and repair tools handle the format.
The current alloy path commits before linking each game in SQLite. A caller
that batches games must also handle dependencies, failures and those links.
This experiment changes neither the application nor the format.

## Results

Direct compilation, default folding. Growth and writes below cover only
`.ore-store`, in bytes. Commit time sums calls to `StoreBatch::commit`.
Syncs and peak resident memory cover the whole writer process.

| Seed and workload | Commits | Growth | Writes | Both indexes | Copied groups | Commit ms | Syncs | Peak KiB |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Small, 8 edits | 8 | 137,163 | 10,917,479 | 811,096 | 8,901,516 | 487 | 32 | 14,888 |
| Small, 8 edits | 1 | 136,724 | 1,425,659 | 101,464 | 1,054,569 | 63 | 11 | 17,152 |
| Dense, 8 edits | 8 | 137,163 | 58,302,407 | 34,552,040 | 21,994,620 | 649 | 32 | 30,148 |
| Dense, 8 edits | 1 | 136,724 | 7,348,779 | 4,319,082 | 2,691,207 | 85 | 11 | 23,584 |
| Wide, 8 edits | 8 | 202,925 | 35,874,191 | 34,746,152 | 464,964 | 732 | 32 | 28,328 |
| Wide, 8 edits | 1 | 202,486 | 4,545,252 | 4,343,346 | 0 | 88 | 11 | 22,024 |
| Cards, 2 undubs | 2 | 201,489 | 19,966,252 | 19,630,570 | 70,159 | 411 | 8 | 48,604 |
| Cards, 2 undubs | 1 | 200,567 | 10,014,483 | 9,815,712 | 0 | 271 | 5 | 47,432 |

- On the dense seed an unchanged build grew the store by zero bytes and
  wrote 4,318,528 bytes of indexes. Moving two files added 4,856 bytes
  and wrote 7,216,911. A one-bit edit added 14,516 and wrote 7,226,571.
- Disabling folding for the eight separate dense edits cut writes to
  35,215,147 bytes, but left nine segments and 663,227 bytes of growth.
  With one batch, disabling folding saved 2,827,765 bytes of writes at
  the cost of one extra segment and 65,762 bytes of growth.
- The wide and real seeds started above the fold limit. A second commit
  can still fold the first output's small segment. Neither batched run
  copied any groups.
- The two thin undubs occupied another 535,424 bytes. Including header
  rewrites, the batched build wrote 2,158,033,939 application bytes via
  rebuild and import, or 10,550,291 directly. Direct elapsed times were
  6.63 s separately and 6.73 s together. The clear gain here is in bytes
  and syncs. Single timings on a shared machine cannot establish a speedup.

## Reproduce

Run from a Git checkout containing `d6e5d45` with Linux procfs, Python 3.11+,
GNU time and coreutils, Git, tar and Rust. Use a private scratch directory
on the filesystem to measure. The default run needs no game data.

```sh
mkdir -p target
bench=crates/ore-rs/bench/write-cost
TMPDIR="$PWD/target" python3 -B "$bench/measure.py" > target/write-cost.csv
```

For the optional last eight rows, supply decrypted input cards named
`<input name>.3ds` and both recipes from
[oxyromon-alloys at 1967bc3](https://github.com/alucryd/oxyromon-alloys/tree/1967bc3)
in this order. The runner verifies input SHA-1s and the builders check the
declared output hashes. Only aggregate measurements go to standard output.

```sh
recipes="../oxyromon-alloys/Nintendo - Nintendo 3DS"
TMPDIR="$PWD/target" python3 -B "$bench/measure.py" --cards "$CARDS" \
  --recipe "$recipes/Professor Layton and the Azran Legacy (Europe) (Undub).toml" \
  --recipe "$recipes/Professor Layton and the Miracle Mask (Europe) (Undub).toml" \
  > target/write-cost.csv
```

Measured on a Ryzen 7 7840HS, 30 GiB usable RAM, Samsung 990 EVO 1 TB,
Btrfs with forced Zstd level 3 compression, Linux 7.3.9-2-cachyos,
Python 3.14.10 and rustc 1.100.1. Release build from the locked sources
at `d6e5d45`, LTO off, 16 codegen units. ORE used Stream (1 MiB groups),
Zstd level 19, 32-bit IDs, the default segment limit and 16 parity shards
per 239 data shards. Warm workload, freshly seeded stores, no cache drops.
One observation per configuration. Other work including synthetic trials
overlapped some real trials.

## What the runner measures

The [reuse fixtures](../reuse) supply a 2 MiB DS card with 1,024 files
(small). Dense seeds a 65,536-file 3DS card before the DS card. Wide adds
a DS build with 6 MiB of deterministic noise. Their final segments are
1.19, 2.89 and 9.66 MB respectively, either side of the 4 MiB limit.
Cards seeds all four 1 GiB inputs in recipe order, ending in a 427 MB
segment. Every trial copies its original seed with reflinks where available.

The DS cases rebuild the original, swap two unequal payloads, flip one
bit, or build eight separate variants from the original with bit flips
64 KiB apart. Reference checks confirm both moved payloads changed offsets
and kept their hashes, and compare the other DS images with the exact bytes
expected. Rebuild uses `alloy::compile` then `StoreBatch::compress`. Direct
feeds `alloy::Image` to `compress_source`. Both use loose input files.
There is no database, input extraction or application orchestration in
the measurement.

[results.csv](results.csv) records a row only after a separate process has
reopened every output and compared it byte for byte with the first rebuild,
compared the two index copies, checked the store without repair and
recounted all thin objects. An unreadable object, damage or any correction
of the stored reference counts fails the trial.

- `seed_bytes`, `index_pair` and `last_segment` describe the initial store.
  `segments` is the final count. `store_growth` uses logical file lengths.
- `store_writes` sums `index`, `copy`, compressed new chunk data
  (`new_groups`), its `envelopes`, copied groups including envelopes
  (`folded`), segment `headers`, `parity` and the CRC tables and trailers
  (`footers`). Counters and the fold switch exist only in the temporary
  build. The seed writer is unmodified.
- `thin` is final thin object size. `thin_writes` adds the initial 192-byte
  header placeholder per output. Every trial checks that Linux
  `/proc/self/io` reports `wchar = store_writes + thin_writes + temp`.
  `write_bytes` and `cancelled` are kernel per-process I/O accounting.
  Filesystem compression, caching and shared device activity prevent
  inferring physical SSD writes from these counters.
- `us` includes opening the store, building, compressing and committing.
  Some groups may be written before `commit_us` starts. `syncs` counts
  successful ORE file syncs plus one per rebuilt image. GNU time reports
  `rss_kib`. Setup, copies and verification are outside the timed process.
