# Keeping Switch hash tables ahead of large sections

For [#763](https://github.com/alucryd/oxyromon/issues/763) the stream
writer keeps a Switch data hash table when its data exceeds the default
32 MiB decoded cache and each block is at least 16 KiB. One 32-byte
digest per 16 KiB costs about 0.195% before compression. The threshold
excludes 4 KiB blocks, where the cost would be four times higher.
It is a writer heuristic. Individual readers can use different budgets.

A table precedes its data in an NCA. Regenerating it forces the reader
ahead. By the time the reader has returned the table, the start of the
data may have fallen out of the cache. Storing the table in the section's
ordinary CTR stream avoids both this extra decode and the writer's pass
over the data to verify a table it would otherwise discard.

Only the writer's choice of representation changes. Existing readers,
area kinds and image hashes are unchanged. The archive profile continues
to regenerate matching tables. Re-encoding in stream mode can change
group boundaries and stored bytes. The small Switch conformance vector
is below the threshold and continues to exercise regeneration.

## Results

Median milliseconds from five release runs on a Ryzen 7 7840HS, Linux,
with both variants on tmpfs. Each pair compares the previous policy
with retaining the large RomFS table. The ExeFS table is regenerated
in both. Thin writes include creating the first object in an empty store
and committing it. Reads exclude opening the reader.

| Payload and storage | Write | Sequential | Sequential CPU | Sequential with delay | Random | Random with delay |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Noise, standalone | 284 → 253 | 59 → 29 | 152 → 45 | 99 → 48 | 127 → 139 | 303 → 320 |
| Noise, thin | 537 → 527 | 57 → 29 | 148 → 46 | 100 → 49 | 129 → 140 | 304 → 313 |
| Mixed, standalone | 354 → 324 | 42 → 20 | 125 → 32 | 85 → 34 | 77 → 84 | 257 → 266 |
| Mixed, thin | 402 → 386 | 44 → 22 | 127 → 35 | 87 → 35 | 80 → 86 | 258 → 269 |

Sequential reads decoded 130 → 65 groups in every case. With read-ahead
disabled the standalone noise case took 60 → 39 ms. At an 80 MiB cache
with read-ahead disabled, the same image took 54 → 49 ms and both
policies decoded 65 groups. Hash computation still uses CPU when all
the data fit.

The trade-off is slower uniform random reads on this trace. The layout
shift increased group decodes from 544 to 547 for noise and 531 to 554
for mixed data. A random read seldom needs the entire table. Group size
is a separate choice tracked by [#764](https://github.com/alucryd/oxyromon/issues/764).

| Payload and storage | Sequential source MiB | Random source MiB | Stored bytes | Additional bytes for an identical thin image |
| --- | ---: | ---: | ---: | ---: |
| Noise, standalone | 128.01 → 64.13 | 535.47 → 539.14 | 67,128,974 → 67,260,341 | — |
| Noise, thin | 128.01 → 64.13 | 535.47 → 539.14 | 72,053,015 → 72,185,296 | 19,755 → 19,554 |
| Mixed, standalone | 32.07 → 16.16 | 130.97 → 137.54 | 16,828,596 → 16,960,200 | — |
| Mixed, thin | 32.07 → 16.16 | 130.97 → 137.54 | 18,312,561 → 18,445,071 | 20,068 → 19,866 |

Thin sizes include the object and all store files. Both policies
reused the payload on a second insertion. The standalone increase
was 0.20% for noise and 0.78% for mixed data. Relative growth depends
on how well the payload compresses.

## Workload

- Use `test_support::switch::hashed_program_nsp` with ExeFS `main`
  containing `exe` and RomFS `blob` containing 64 MiB from the empty
  BLAKE3 XOF. In the mixed case zero the final 12 KiB of every 16 KiB
  block. Use Zstandard, 1 MiB stream groups and a fresh store per trial.
- Alternate baseline and modified writer order. Read the resulting
  images through `Reader::open_source` with counted file and store
  sources. Start fresh for each trace. By default the decoded cache
  is 32 MiB and read-ahead is four groups. In delayed runs sleep
  250 µs per source read after open. This models per-request latency
  only. Source bytes can be served entirely from the OS cache.
- Read sequentially in 64 KiB requests, then in a separate run read
  1,024 aligned 4 KiB slices. Start with seed 12345678, multiply by
  6364136223846793005 and add one modulo 2⁶⁴ per request. Take the high
  32 bits modulo the number of complete 4 KiB blocks. Compare every
  slice with the original. Check the indexed tree against native
  discovery and read back the blob separately.

Run the large cross-profile regression from the workspace root.

```sh
cargo test --release -p oxyromon-rom-enclosure --test switch large_romfs_table -- --ignored
```
