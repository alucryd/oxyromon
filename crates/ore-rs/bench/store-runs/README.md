# Consecutive STORE IDs

**Recommendation for [#533](https://github.com/alucryd/oxyromon/issues/533): keep
individual STORE records in ORE 1.0.** The two Layton undubs are a strong case
for compact runs. The prototype saved over 93% of their thin objects. The
absolute savings were 231–257 KiB per game, and the same store pages still
had to be read. On the fragmented Switch and large 3DS examples the savings
were below 1%. A required record kind would also make these objects unreadable
by existing clients and make the store necessary to recover chunk boundaries.

Revisit this for a workload where moving or hosting the thin objects themselves
is expensive. First measure a reader that uses the runs directly. This prototype
expands them on open, which adds work and leaves the in-memory records the
same size as before. No production code, STORE IDs, chunk contents or store
files change in this experiment.

## Space

[All 24 measurements](results.csv) include both a fresh store and one seeded
with the original game or the two inputs to the recipe. These are total thin
file sizes in bytes, with the original optional file index in both versions.

| Output | Fresh ordinary | Fresh runs | Seeded ordinary | Seeded runs | Saved when seeded |
| --- | ---: | ---: | ---: | ---: | ---: |
| Switch unchanged | 16,026 | 11,772 | 16,026 | 11,772 | 26.54% |
| Switch reversed | 15,906 | 11,652 | 15,908 | 15,758 | 0.94% |
| Switch one-bit edit | 16,026 | 11,772 | 16,028 | 11,784 | 26.48% |
| Switch fragmented | 15,802 | 11,549 | 16,828 | 16,679 | 0.89% |
| 3DS reversed | 18,380 | 17,900 | 18,385 | 18,184 | 1.09% |
| 3DS 65,536 files reversed | 846,233 | 844,809 | 846,240 | 844,835 | 0.17% |
| Azran Legacy undub | 281,556 | 18,351 | 281,584 | 18,436 | 93.45% |
| Miracle Mask undub | 253,375 | 16,584 | 253,434 | 16,792 | 93.37% |

A fresh Switch import allocates IDs in file order. Reversing the files
before this first import still gives one run of 1,060 IDs. Seeding the
original first gives the reversed game 1,027 singletons and four runs.
All 1,025 observed file boundaries after a STORE record now break a run.
The lightly edited case keeps a run of 1,038 IDs.

Even on an empty store the large 3DS tree has 131,068 singletons. Its
23-byte files alternate with identical alignment gaps. Each reused gap
interrupts the sequence of new IDs. The undubs have long stretches of
unchanged data in the same order as the input cards. For those two
games, including the [measured store growth](../reuse/) of 136,931 and
130,320 bytes, the incremental cost would fall from 418,515 to 155,367
bytes and from 383,754 to 147,112 bytes respectively. There is no saving
on the store side.

## Open and random reads

Each pair gives ordinary / compact on the seeded store.

| Case | Open (ms) | Cold (µs) | Warm (µs) | Peak RSS (KiB) | Pages |
| --- | ---: | ---: | ---: | ---: | ---: |
| Switch unchanged | 0.063 / 0.078 | 570.276 / 566.282 | 1.202 / 1.351 | 6,184 / 6,100 | 1 |
| Switch fragmented | 0.072 / 0.114 | 586.769 / 552.538 | 1.234 / 1.153 | 6,204 / 6,200 | 1 |
| 3DS large reversed | 7.172 / 12.979 | 413.260 / 516.860 | 7.770 / 7.644 | 14,500 / 14,200 | 33 |
| Azran Legacy | 4.807 / 6.006 | 811.424 / 1166.495 | 0.840 / 0.869 | 10,908 / 11,156 | 34 |
| Miracle Mask | 5.244 / 6.284 | 827.501 / 1098.062 | 1.597 / 2.580 | 9,788 / 9,972 | 30 |

Both paths use the same partial store index and decode the same groups on
demand. The page count is the number of distinct 64 KiB v3 index body pages
covering the header, segments and referenced chunks and groups. It excludes
the CRC table and repeated reads. It is the same for both encodings because
the distinct IDs are identical. A shorter thin object does not reduce this
part of opening a game.

## Private encoding and checks

The experiment writes a disposable `.runs` file. It sets an unknown required
flag and uses an experimental tag, neither assigned in SPEC. The ordinary
reader must refuse it. All existing non-STORE bytes and singleton encodings
in the tested cartridge images stay the same.

For consecutive IDs within one area, write a tag followed by unsigned LEB128
values for total length, zigzagged first ID delta and count. End a run before
a nonconsecutive ID, a non-STORE record or an area boundary. Also split at
65,536 IDs or before exceeding the ordinary 16 MiB length limit. A run can
cross a file boundary. The last implied ID is the base of the next delta,
including across areas and generated records. The header and area counts
still count expanded records. Adjust the index length, CRC-32C and metadata
offset. The 16 MiB limit costs just 166 and 162 bytes over the earlier
uncapped estimates for the seeded undubs.

The reader checks the compact index CRC and walks it twice.

1. Bound the encoded index to 16 MiB and the entire expanded object to
   1,048,576 records before collecting IDs. Reject invalid varints, zero
   lengths, counts below two or above the remaining records, byte length or
   run limit, and overflowing first or last IDs. Sort and deduplicate the
   IDs for one partial load through `Index::load_for`.
2. Require every ID to be present, live and backed by a group. Subtract
   each positive chunk length from the declared length with checked
   arithmetic and require zero left. Restore the ordinary record stream.
   Mark the internal boundaries of runs so a run spanning two areas can
   be refused. The existing parser checks the expanded counts, area
   lengths, store UUID, group references and original metadata.

The global limit matters even if a single run is small. A sequence of runs
can repeatedly reference the same chunks. The two passes do work proportional
to the expanded count plus sorting and partial-index lookups. The ID list,
boundary map and restored records are bounded by that count. These are
experiment limits for the selected fixtures, with no claim that all existing
games fit. The encoder handles ZERO and generated fill bytes in addition
to STORE. It does not attempt other platforms' generators.

Each comparison checks the restored record stream byte for byte, compares
the distinct IDs and optional file trees, reads the reconstructed game against the input
image and compares the random read results. Negative checks cover malformed
or excessive counts, lengths and varints, ID underflow and overflow,
truncation, trailing data, missing partial-index entries, dead IDs and
length sums on either side of the expected value.

### What adoption would require

- Store maintenance must count each referenced ID once per object, even
  where two runs overlap or a singleton repeats a run member. The prototype
  is an alternate view of an existing object and adds no references.
- Inspection without a store could list ID intervals and logical ranges
  but could not give offsets within a run. Recount, compaction, repair
  and shared-index opens need that distinction. Detach must resolve and
  verify the individual lengths. Attach must compute runs using IDs in the
  destination store. These workflows are design constraints here, outside
  the measured reader.
- Any future proposal needs an explicit compatibility signal, a fallback
  writer for older readers, agreed limits and vectors. Include runs across
  files, backward deltas after runs, repeated IDs, runs ending exactly
  at an area boundary, a partial load spanning index pages, and malformed
  versions including runs crossing areas. Test ordinary and compact
  objects together with attach, detach and reference accounting.

## Reproduce

From this directory on Linux with Python 3.11+, GNU time, tar, Git history
and Rust, use a private `TMPDIR` with several GiB free. The first command
runs the synthetic cases alone. The second adds the two private undubs.

```sh
python3 -B measure.py > synthetic.csv
python3 -B measure.py --cards "$CARDS" \
  --recipe "$RECIPES/Professor Layton and the Azran Legacy (Europe) (Undub).toml" \
  --recipe "$RECIPES/Professor Layton and the Miracle Mask (Europe) (Undub).toml" > results.csv
```

The [reuse benchmark](../reuse/) supplies the build helper, fixtures,
manifest and writer. The fragmented Switch case permutes 1,024 files
by stride 513. Fresh and seeded runs use identical images. The recipes
are from oxyromon-alloys `1967bc3`. Input cards must be decrypted, named
as in the recipes plus `.3ds`, and match the pinned SHA-1s. The builder
also verifies its output. Only aggregate figures and recipe stems enter
the CSV. The temporary source tree, game data and store copies are
discarded on exit.

- Pinned oxyromon `6d978c6`, rustc 1.100.1, release with LTO disabled
  and 16 codegen units, Zstandard stream profile and default store
  parity. Ryzen 7 7840HS, Linux 7.3.9-2-cachyos, 30 GiB RAM, Btrfs.
- `ore` and `runs` are object bytes. `index` and `packed_index` count
  only the record stream and group count. `uncapped_saving` is the
  original model's byte saving without the count and length splits.
- `records` counts STORE occurrences. `singles` and `multi` count
  singleton and multi-ID sequences. `p95` and `longest` give sequence
  lengths in IDs including singletons. Each sequence ends exactly once.
  A nonconsecutive next ID already in the seed or seen earlier contributes
  to `dedup_breaks`, a new one to `jumps`. Other ends count as `splits`
  at a limit, `area_ends` or `generated_breaks` before a non-STORE.
  Independently, `file_ends` and `file_crossings` count breaks and
  continuations where a STORE ends at a file start or end.
- For each encoding the CSV reports the median of three process runs
  with alternating order. Each process times 32 fresh opens (middle
  order statistic), and a deterministic 4 KiB logical image read at a
  different offset after each open, repeated immediately (mean latencies).
  Times are nanoseconds. Cold means a fresh reader cache. OS pages are
  warm after verification. RSS is peak KiB per process. Small differences
  on a shared machine should be treated as noise.
