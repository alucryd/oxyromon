# Shared encryption parameters in ORE

**Decision for [#523](https://github.com/alucryd/oxyromon/issues/523) — keep inline keys.**
The largest saving on a dump was 13,383 bytes. Every dump had over
16.6 million bytes free under the 16 MiB metadata limit. Even with
32,768 synthetic PFS files the inline object had 9.6 MiB free. Saving
786,399 bytes there would require a second decoding path, validation and
compatibility signalling. It would leave the writer's separate area
budget unchanged. For example, with a 32-byte dump name the Vita
writer allows 87,381 areas (8 MiB divided by 64 + 32 bytes). Revisit
this if actual cards start hitting the budget, measuring the repeated
dump name first.

## What was measured

The baseline is `42034a3` after #521 and #522. One Vita VCI and two
Switch NSPs were freshly encoded as standalone OREs with the platform
keys, Zstandard and the stream profile. Copies of the same card count
once. A Vita PFS area is a whole file. Switch CTR areas track sections
even when the writer cuts chunks at many files within a section.

Only one distinct Vita card was available. For more file counts the
benchmark also packed payloads from five extracted Vita titles. These
are **models**. Each nonempty file outside `sce_pfs`, excluding
`param.sfo` and `clearsign`, gets one contiguous PFS extent and raw
padding to a 32 KiB boundary. They use synthetic masks, one synthetic
key and a fixed 32-byte dump name. They omit the card filesystem,
license generation, PFS databases and optional file index. Actual card
layouts and plain-file counts can differ. The synthetic Vita cases use
the same model with deterministic files of 4,097 to 8,192 bytes. The synthetic
Switch case uses the test suite's two-section Program NCA.

### Metadata

All sizes below are bytes. Free space is 16,777,216 minus the header's
`meta_len` for one object. The index, groups and file listing stay
identical. The name column measures a separate experiment that removes
all but the first copy of `area.file`. Both key encodings keep every
name. Ranges give per-object minima and maxima.

| Cohort | Areas | PFS or CTR | Inline | Table | Saved | Free inline | Free table | Repeated name |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| Vita VCI (1) | 1,119 | 559 | 92,597 | 79,214 | 13,383 | 16,684,619 | 16,698,002 | 20,124 |
| Vita models (5) | 130–814 | 65–407 | 13,634–83,950 | 12,107–74,215 | 1,527–9,735 | 16,693,266–16,763,582 | 16,703,001–16,765,109 | 5,031–31,707 |
| Switch NSPs (2) | 9–157 | 5–152 | 1,933–31,117 | 1,913–27,569 | 20–3,548 | 16,746,099–16,775,283 | 16,749,647–16,775,303 | 744–17,316 |
| Synthetic NSP | 3 | 2 | 788 | 768 | 20 | 16,776,428 | 16,776,448 | 30 |
| Synthetic Vita 64 | 128 | 64 | 13,322 | 11,819 | 1,503 | 16,763,894 | 16,765,397 | 4,953 |
| Synthetic Vita 512 | 1,024 | 512 | 104,715 | 92,460 | 12,255 | 16,672,501 | 16,684,756 | 39,897 |
| Synthetic Vita 32,768 | 65,536 | 32,768 | 6,684,941 | 5,898,542 | 786,399 | 10,092,275 | 10,878,674 | 2,555,865 |

The experimental CBOR stores each repeated pair of area kind and
carried key once in `media.keys`, in first-use order. Each reference
is a zero-based unsigned `k`. Singletons and named `keyreq` requests
stay inline. Every mask and initial counter stays with its area.
The two Switch dumps each had four distinct carried keys, with one
reused in 2 and 149 areas respectively. Each Vita object had one key.

For indices below 24, replacing the 27-byte `title_key` field with a
3-byte reference saves 24 bytes before the table. One shared key costs
33 bytes including the table for Vita and 28 for CTR. Thus two Switch
sections save only 20 bytes. On the synthetic stress case the repeated
name alone costs over three times the potential key saving.

### Reader costs

| Cohort | Open (µs) | Peak RSS (MiB) | Logical (µs) | Plaintext (µs) |
| --- | ---: | ---: | ---: | ---: |
| Vita VCI (1) | 2,565.3 / 2,549.3 | 25.7 / 25.1 | 384.56 / 382.24 | 349.02 / 333.64 |
| Vita models (5) | 2,521.6 / 2,537.7 | 24.1 / 24.3 | 257.41 / 237.50 | 211.49 / 195.72 |
| Switch NSPs (2) | 1,206.0 / 1,200.3 | 21.3 / 21.3 | 276.44 / 277.21 | 268.08 / 262.11 |
| Synthetic NSP | 18.8 / 21.2 | 4.6 / 4.8 | 0.62 / 0.44 | 0.06 / 0.06 |
| Synthetic Vita 64 | 86.5 / 87.1 | 5.5 / 5.7 | 5.04 / 5.00 | 0.19 / 0.19 |
| Synthetic Vita 512 | 762.2 / 756.9 | 10.9 / 10.0 | 6.70 / 6.80 | 0.27 / 0.29 |
| Synthetic Vita 32,768 | 45,065.5 / 45,159.0 | 78.4 / 64.7 | 214.14 / 211.41 | 207.14 / 202.39 |

The table showed no consistent improvement in open time or random
reads. The largest synthetic case did show a lower peak RSS, about
14 MiB less, much larger than the difference in encoded bytes. Treat
that as a process measurement. Both readers keep a key per area
after opening, so it does not imply a comparable reduction in retained
key storage.

Linux x86-64, Ryzen 7 7840HS, rustc 1.100.1, Cargo release builds.
Each cell gives **inline / table**, taking the median across objects
within a cohort. For each object the runner alternates order over five
pairs of fresh processes and takes the median for each build. Both
objects were staged on the same tmpfs, with no cache eviction.
Each process warms up once, times 15 opens excluding close, then uses a
fresh reader per view with an 8 MiB cache and read-ahead off. RSS is
the process high-water mark through both views, including cache and
allocator effects. Preparation runs separately.

Read times are medians of 511 deterministic random 4 KiB reads per view.
Starts sample encrypted bytes uniformly so cluster padding cannot dominate.
The logical view reconstructs the dump. The tree range reader returns
the stored plaintext. The runner checks that the two views differ, their
digests match between builds, and expanding the table at open reproduces
the original CBOR byte for byte. Both builds then use the same read code.

## Reproduction

Run on Linux with Python 3 and the repository's Rust toolchain from the
repository root. With no arguments this builds and runs all four synthetic
cases. No external keys or game data are needed.

```sh
python3 crates/ore-rs/bench/params/run.py
```

Arguments select individual cases in order. Use `switch`, a positive file
count, a trusted standalone ORE made by the current writer with decrypted
Vita or Switch areas, or an extracted Vita title directory. Output gives
metadata bytes, open time in ns, peak RSS in KiB and both read times in ns.
Keep private inputs and individual results local.

The runner builds two temporary copies of ore-rs and changes only the
second copy's metadata structs and decoder. Use a private `TMPDIR` with
space for Cargo and two copies of the largest object. Temporary
objects can contain game data and carried keys. The experimental encoding
is only for this comparison and has no assigned ORE feature flag.
