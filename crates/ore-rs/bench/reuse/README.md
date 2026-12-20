# File reuse before ORE 1.0

[Issue #525](https://github.com/alucryd/oxyromon/issues/525) asks what a
store gains when files move. The answer depends on whether their boundaries
survived the original encode. The two Layton undubs already reused every
whole STORE record inside unchanged files at #518. In a Switch section
with unaligned files, and on a 3DS card with more file boundaries than the
old area budget could hold, preserving those boundaries made a substantial
difference.

[All measurements](results.csv) include standalone and thin outputs for
unchanged, reordered and edited images. Sizes are bytes. Store growth
includes both index copies and parity. A game's thin file is separate.

## Moving files

| Fixture | Store growth #518 | After #521 | At 9f3881e | Thin #518 | Thin at 9f3881e |
| --- | ---: | ---: | ---: | ---: | ---: |
| DS | 5,860 | 5,860 | 5,860 | 114,117 | 18,017 |
| 3DS | 5,934 | 5,934 | 5,934 | 109,385 | 18,385 |
| Vita | 933 | 933 | 933 | 6,580 | 2,051 |
| Switch | 624,891 | 15,221 | 6,519 | 106,192 | 15,908 |
| 3DS, 65,536 files | 1,837,944 | 150,944 | 150,944 | 3,211 | 846,240 |

- **Keep exact cuts within reconstruction areas (#521).** The moved Switch
  files had 502,969 of 1,046,540 bytes in reused records at #518. With
  exact cuts all 1,046,540 bytes were reused. The large 3DS case went from
  zero to all 1,507,328 file bytes reused. Its thin file now describes
  131,429 records instead of 484. Even including that file the second game
  cost 997,184 bytes instead of 1,841,155. The standalone image grew from
  1,698,033 to 2,235,997 bytes. Small records have a real cost.
- **Keep the optional index (#522).** On the moved DS image the area count
  fell from 2,056 to one, freeing 104,225 metadata bytes. Its file index
  used 8,125 bytes. On the moved Vita card the native listing took 705 µs
  and the indexed listing took 33 µs. The large tree's 205,052-byte index
  took 18.2 ms to list. No image read depends on this listing. Older
  objects without a supported native tree report zero files.
- **Keep Switch header reconstruction and verified single-level hashes
  (#519, #520).** The intermediate Switch runs show 15,221 bytes of
  growth with the optional index, 15,213 with decrypted headers and 6,519
  after regenerating the verified hash table. This synthetic table has
  small blocks. The savings depend on the input. Keep [inline keys](../params/)
  (#523) and [stored upper levels](../hash-levels/) (#524) for the reasons
  measured in those experiments.

### Sequential reads

The large tree exposed a cost invisible to random reads. A reader looking
ahead four groups could walk to the end of the area after every 23-byte
file, repeatedly looking up the same store IDs. Limit the search for each
new group to 512 records, enough for a 4 MiB group of 8 KiB chunks. A later
read closer to the next group can still prefetch it. No disk format,
identity, ABI or conformance vector changes.

On the thin base fixture the scan took 85.09 s before the bound and
0.59 s with it. Repeating with `--scan` in the opposite order gave
81.15 s and 0.53 s respectively. All four runs decoded three groups.
The timer starts after listing and covers one read of every file in
path order.

## Compiling real undubs

Each recipe from oxyromon-alloys at `1967bc3` used its own two decrypted
input cards, each 1 GiB. Each trial started from a copy of that pair's
store. Both paths checked the recipe's output size, CRC32 and SHA-1.
Reopening each output and comparing its entire image against the compiled
card also checks streaming against the pinned builder.

| Undub | Rebuild and import | Stream | Store growth either way | Thin | Reused whole records in unchanged files |
| --- | ---: | ---: | ---: | ---: | ---: |
| Azran Legacy | 12.13 s | 3.31 s | 136,931 | 281,584 | 57,247 / 57,247 |
| Miracle Mask | 12.74 s | 3.19 s | 130,320 | 253,434 | 51,401 / 51,401 |

**Keep streaming the layout (#507).** Each stream avoided exactly
1,073,741,824 bytes of application writes. Input reads fell from 3.01 to
1.93 GB and 2.78 to 1.70 GB respectively. Both paths still read files for
verification. The builder reads ordinary files here, so timings exclude
decoding the source OREs. The earlier #507 figures used LZMA2 and a
single four-card seed. Those absolute growth numbers need not agree.

### Follow-up measurements

- **Consecutive IDs (#533)** merit a separate reader prototype. Encoding
  each maximal consecutive STORE run within an area as kind, total length,
  first ID delta and count would save 263,314 and 236,804 bytes on the
  two undubs, over 93% of each thin file. The next delta still starts at
  the last ID. The moved large tree would save only 1,405 bytes. This
  model allows runs across file boundaries. It does not measure a new
  decoder or account for compatibility signalling. Any decoder would need
  to bound counts before expansion, check all IDs, lengths and liveness,
  and preserve distinct references and partial index loads.
- **Write amplification (#534)** varies with the seed. Azran Legacy
  wrote 5,026,757 bytes while growing its store by 136,931. The two
  index copies accounted for 4,608,950 bytes written. Neither undub
  folded a segment. A one-byte edit on the small Switch fixture grew
  the store by 9,175 bytes but copied 1,052,501 bytes of existing groups.
  Compare batching and disabled folding separately before changing commit
  policy.
- **Lookup and digests (#535)** still need separate comparisons. The
  listing measurement includes the existing full integrity check. Random
  reads use entries already listed. File hashes used here are independent
  verification data and add nothing to the ORE.

## Reproduction

Linux, Python 3.11+, GNU time at `/usr/bin/time`, Git history including
the pinned commits, tar and Rust are required. Run from this directory.
Set `TMPDIR` to a private directory on the filesystem being measured,
with enough space for the builds and several copies of a store. All
temporary files are removed on normal exit.

```sh
python3 run.py > endpoints.csv
python3 run.py --all > synthetic.csv
python3 run.py --scan
python3 run.py --all --cards "$CARDS" \
  --recipe "$RECIPES/Professor Layton and the Azran Legacy (Europe) (Undub).toml" \
  --recipe "$RECIPES/Professor Layton and the Miracle Mask (Europe) (Undub).toml" > results.csv
```

The optional last command reads private inputs named after each recipe's
input name plus `.3ds`. Only aggregate measurements and recipe stems go
to stdout. No card, key, file path from inside a game or file hash belongs
in the checked-in results.

### Method

- AMD Ryzen 7 7840HS, 16 logical CPUs, 30 GiB RAM, Linux
  7.3.9-2-cachyos, Btrfs, rustc 1.100.1, Cargo release builds with
  16 codegen units, LTO disabled and each revision's lockfile. All use
  Zstandard, stream profile, 1 MiB groups, 32-bit IDs and 16 parity
  shards. Each revision has a separate target directory to prevent
  Cargo reusing local crates with matching versions across snapshots.
- The endpoints are `ae9b021` (#518) and `9f3881e`. `--all` adds
  `f878c08` (#521), `42034a3` (#522), `a7b414b` (#519) and `3c590ab`
  (#520) for synthetic images. The fixture generator and reader are
  pinned to `9f3881e` for every writer. Only `--scan` also builds the
  checkout's reader in the same private snapshot.
- Deterministic BLAKE3 output seeded by file number supplies the data.
  DS, 3DS and Switch have 1,024 payloads, including a seven-byte file
  and a 512 KiB plus three-byte file. Switch uses an encrypted ExeFS with
  test keys. Vita uses 48 contiguous plaintext files. The large 3DS
  case has 65,536 files of 23 bytes separated by alignment gaps.
  Moving reverses file order. DS reassigns names because the fixture
  lays files out by name. Editing flips one bit just past the midpoint
  of the second payload in the original order.
- Every thin trial copies the same seed for that revision and fixture.
  `base` reimports the original game. `thin` on a recipe imports its
  already built image. `rebuild` also times making that image. `stream`
  compiles directly to the store. Standalone trials use no store.
- One observation per row on a shared machine, with no system cache
  flush. Other builds and tests ran during parts of the experiment.
  Timings and peak memory are indicative. Use repeated runs on an idle
  host for latency comparisons. A second run of all 60 synthetic
  endpoint cases reproduced the sizes, record counts and reuse figures.

### Reading the CSV

- `image`, `ore`, `metadata` and `file_index` count logical image,
  output, CBOR metadata and optional index bytes respectively. `growth`
  counts net store bytes. `index_growth` is the part from both store
  indexes and `index_bytes` their combined final size. `folded` counts
  copied group bytes, `new_groups` new compressed groups with envelopes,
  and `footer` the new segments' parity and checksums. These exclude
  32-byte segment headers. Standalone store metrics are zero.
- `write_us` includes commit, excluding seeding. `read_bytes` and
  `written_bytes` are Linux process rchar and wchar, including startup
  and temporary files. They measure application I/O. Device traffic may
  differ. The writer also rewrites the 192-byte ORE header.
  Peak RSS in KiB covers each writer or inspection process, including
  verification buffers, reference manifests and index analysis.
- `open_us` and `list_us` time opening and tree lookup. `cold_ns` and
  `warm_ns` average 32 deterministic reads up to 4 KiB, each on a newly
  opened reader and repeated immediately. Only the reader cache starts
  cold. Zero means no files available. `decode_us` sums sequential
  read time in 1 MiB windows on a fresh reader, excluding comparisons.
  Divide `image` by `decode_us` for decimal MB/s.
- Every image is compared byte for byte. Every listed file's name, size
  and BLAKE3 are checked against the alloy parser for DS and 3DS or the
  synthetic layout for Vita and Switch. This untimed file verification
  disables read-ahead. Timed reads use the default. Unchanged means
  identical full content anywhere in the seed. `file_records` counts
  STORE records wholly inside unchanged files and `reused_records` those
  using a seed ID. `reused_bytes` counts even partial intersections of
  such reused STORE spans with `unchanged_bytes`, so a boundary-crossing
  record cannot make reuse look better by disappearing from the denominator.
- `runs` counts runs of two or more consecutive IDs. `longest_run`
  includes singletons. `run_savings` models the varint difference above.
  `index_pages` counts distinct 64 KiB v3 body pages containing the
  header, segments and referenced chunks and groups, excluding CRCs.
