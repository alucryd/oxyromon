# Regenerating more than one hash level

**Decision for [#524](https://github.com/alucryd/oxyromon/issues/524): keep
one regenerated level.** ORE regenerates the hash level directly over the
data: level 2 of a 3DS RomFS (SPEC §8.11) and the data's own level of a
Switch IVFC or HierarchicalSha256 table (§8.13). The levels above it were
0.0023% of the hashed data across 14 real cards: 2.9 MiB of 126 GiB. That
is the most that regenerating them could save, before compression. Their
alignment bytes are zeros, which compress away already. Regenerating them
would cost a lot: one cold 32-byte read just above the current level
hashes 8 MiB of a Switch section, and one at the top hashes all of it.
Revisit this only if a platform's upper levels turn out to be a measurable
share of its dumps.

## What was measured

`measure.py` reads only headers, so it ran in place on the read-only test
library: two plaintext 3DS cards and twelve XCIs, 4.3 to 16 GiB of hashed
data each. For each RomFS or NCA section it reports the bytes of the hash
levels above the regenerated one and below the master hash, which the FS
header already holds. It also reports how much data a cold read of one
32-byte entry of those levels would have to hash.

| Platform | Cards | Hashed data | Upper levels | Share | Cold data for one entry |
| --- | --- | --- | --- | --- | --- |
| 3DS RomFS | 2 | 1,764 MiB | 113,024 B | 0.0061% | 512 KiB |
| Switch | 12 | 124,373 MiB | 2,899,968 B | 0.0022% | 8 MiB, up to the whole section |

Per card, Switch upper levels were 0.0014% to 0.0046% and 3DS 0.0061%. All
38 IVFC sections had six levels of 16 KiB blocks. All 36
HierarchicalSha256 sections had a single hash level, with 4, 32 or 64 KiB
blocks.

## Why regeneration costs more than it saves

A level's 32-byte entry hashes one block of the level below. With every
level regenerated, a cold read multiplies down the chain:

- **3DS:** one level 1 entry is one 4 KiB block of level 2, 128 hashes of
  4 KiB of level 3: 512 KiB of data. A 4 KiB read of level 1 hashes
  64 MiB.
- **Switch IVFC:** one entry of level 4, above the regenerated level 5, is
  one 16 KiB block, 512 hashes of 16 KiB: 8 MiB. Each level higher
  multiplies by 512, so level 3 already covers 4 GiB and level 1 covers
  the whole section.

On Switch the tables precede their data, so a sequential decode reads
level 1 first and must hash the whole section before writing its first
bytes. A section larger than the block cache is then decoded twice.
Bounding that would take a dependency graph checked at open time, limits on
depth, fan-out and work per read, and new hostile vectors, all to save
0.002%. SPEC §8.11 therefore keeps refusing a hash source inside another
hash area, so no level is computed from a computed level.

## One descriptor, two kinds

Both kinds fill in the same descriptor: a source range, a block size,
whether the last block is padded, which view is read and what transform
is applied to the output.

| | `sha256-blocks` (§8.11) | `sha256-ctr` (§8.13) |
| --- | --- | --- |
| Source | `start − period`, before the table | `hash.source`, in the `ctr` area after it |
| Length | `len / 32 × 4096` | `hash.len` |
| Block | 4,096 bytes | `hash.block`, 512 B to 1 MiB |
| Short last block | none: blocks end before the table | `hash.pad`: zero-filled or hashed as is |
| Input | the logical stream | the stored plaintext |
| Output | the digests | the digests, CTR-encrypted |

They stay separate kinds. A reader that knows only `sha256-blocks` must
refuse a Switch table rather than misread it, and §8.11 needs no fields for
values every 3DS card shares. Sources before the table (3DS) and after it
(Switch) are both covered. `hashed_program_nsp` in `test-support` builds
the Switch case, with the table before its data.

## Running it

```sh
python3 crates/ore-rs/bench/hash-levels/measure.py [--keys ~/.switch/prod.keys] CARD.3ds CARD.xci ...
```

XCIs need the console's `header_key` to decrypt their NCA headers.
`measure.py` reads it from `prod.keys` and never prints it. 3DS cards must
be plaintext: the script skips encrypted partitions.
