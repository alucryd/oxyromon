# ORE 1.0 — the specification

**ORE**, oxyROMon's ROM Enclosure: one file holding one disc, cartridge ROM
or eShop title, bit-exact, deduplicated in content-defined chunks and
compressed in groups, readable at any offset without decoding the rest; and
the store a library of them can share their chunks in.

| | |
| --- | --- |
| Version | 1.0, `spec_version` 1, magic `ORE1` |
| Date | 2026-11-19 |
| Reference implementation | ore-rs, `crates/ore-rs` of [oxyROMon](https://github.com/alucryd/oxyromon) |
| Conformance vectors | [`spec/vectors`](spec/vectors), §16 |
| License | this text [CC BY 4.0](https://creativecommons.org/licenses/by/4.0/); the vectors [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/) |

An ORE written by ore-rs since this version reads in every later reader of
this layout (§14). The key words MUST, MUST NOT, SHOULD and MAY are as
RFC 2119 has them. A *reader* turns an ORE back into what it was written
from; a *writer* makes one. Where this document and ore-rs disagree, it is
a bug in one of them, to be reported.

## Contents

1. Conventions
2. The file
3. The header
4. Groups
5. Codecs
6. The index
7. The metadata
8. Areas and how they read
9. Generators
10. The logical stream, identity and outputs
11. Media classes
12. Stores
13. Limits a reader enforces
14. Compatibility
15. Reserved for later
16. Conformance vectors
- Appendix A: the GameCube and Wii padding generator
- Appendix B: CD sectors
- Appendix C: a store segment's parity
- Appendix D: the range coder
- Appendix E: `xa`
- Appendix F: `vag`
- Appendix G: `str`
- Appendix H: the Xbox filler generator

## 1. Conventions

- **Integers** in the container's structures are big endian, of the width
  given. `uvarint` is unsigned LEB128, at most 10 bytes and 64 bits; a
  writer MUST write the shortest form, as lengths are computed from it
  (§4). `zigzag` maps a signed integer `n` to `(n << 1) ^ (n >> 63)`.
- **CRC-32C** is CRC-32 of the Castagnoli polynomial (iSCSI, `0x1EDC6F41`,
  reflected, initial and final xor `0xFFFFFFFF`): its check value for the
  ASCII bytes `123456789` is `0xE3069283`. Stored big endian.
- **BLAKE3** is BLAKE3 in its default hashing mode, 32 bytes of output.
- **CBOR** is RFC 8949. §7 has what the metadata holds.
- **Payloads keep their own byte order**: a cartridge's ROM, a disc's
  sectors and CD audio's little-endian PCM are stored as they are.
- An offset in a region (an area, a layer, a group) is from that region's
  start; an offset in the file, from the file's.

## 2. The file

```
 offset 0          header, 192 bytes or more (§3)
 header_len        groups, each an envelope and its stored bytes, end to end (§4)
 index_offset      the index: records, then the group table (§6)
                   optional file index (§6.3)
 meta_offset       the metadata, CBOR (§7)
                   anything after, which readers ignore
```

The index and metadata are found by their offsets in the header, so they
may lie anywhere after the groups; ore-rs writes the index right after the
last group and the metadata after the index and any optional file index. A *thin* ORE (flag
`REQ_LIBRARY`) has no groups: its chunks lie in a store (§12).

## 3. The header

At offset 0. Bytes this table leaves out, and every field marked reserved,
are written zero and ignored by readers.

| Offset | Size | Field | |
| --- | --- | --- | --- |
| 0 | 4 | `magic` | `4F 52 45 31`, `ORE1` |
| 4 | 2 | `spec_version` | 1 for this document |
| 6 | 2 | `header_len` | 192; where the first group starts |
| 8 | 4 | `flags_required` | §3.1 |
| 12 | 4 | `flags_optional` | §3.1 |
| 16 | 1 | `profile` | 0 `stream`, 1 `archive`: informational |
| 17 | 1 | `fidelity` | 0, bit-exact |
| 18 | 2 | `media_class` | §11 |
| 20 | 1 | `index_kind` | 0 flat, 2 thin |
| 24 | 8 | `logical_size` | the logical stream's length, §10 |
| 32 | 4 | `chunk_nominal` | 0: chunks are of variable length |
| 36 | 4 | `chunk_max` | the longest record, informational |
| 40 | 4 | `chunk_count` | the index's records, every area's |
| 44 | 4 | `object_count` | 1 |
| 48 | 8 | `index_offset` | |
| 56 | 8 | `index_len` | |
| 64 | 4 | `index_crc` | CRC-32C of the index |
| 72 | 8 | `meta_offset` | |
| 80 | 4 | `meta_len` | |
| 84 | 4 | `meta_crc` | CRC-32C of the metadata |
| 88 | 32 | `logical_hash` | BLAKE3 of the logical stream |
| 120 | 32 | `merkle_root` | reserved, §15 |
| 152 | 32 | `fixity_offset`, `_len`, `_crc`, `aux_offset`, `_len`, `_crc` | reserved, §15 |
| 184 | 8 | `params_digest` | the first 8 bytes of BLAKE3 of the CBOR of `provenance.params`, informational |

A reader:

- MUST refuse a file whose magic is `ORE` and a digit above `1`, as of a
  later layout, naming it, and treat any other magic but `ORE1` as not an
  ORE.
- MUST NOT refuse a `spec_version` above 1 (§14).
- MUST refuse a `header_len` under 192, and otherwise skip the bytes past
  192: groups start at `header_len`.
- MUST refuse an unknown bit of `flags_required`, and ignore unknown bits of
  `flags_optional`.
- MUST refuse a `media_class` it does not know, an `object_count` other than
  1, and an `index_kind` other than 2 for a thin ORE and 0 otherwise.
- MUST refuse a metadata whose `class` is not the header's `media_class`,
  §13.

### 3.1 Flags

| Bit | `flags_required` | |
| --- | --- | --- |
| 0 | `REQ_VARIABLE_CHUNKS` | records carry their lengths; set by every writer of 1.0 |
| 1 | `REQ_LIBRARY` | thin: the chunks lie in the store `meta.store` names (§12) |
| 2-4 | reserved | §15 |
| 5 | `REQ_SOLID_GROUPS` | chunks are compressed in groups (§4); set on every standalone ORE |

Bit 0 of `flags_optional` is `OPT_FILE_INDEX` (§6.3). A reader that does
not use it skips directly to the metadata.

## 4. Groups

A standalone ORE's chunks are gathered, in the order their `CHUNK` records
come (§6), into groups of up to 16 MiB, each compressed on its own with one
codec. A group lies in the file as an envelope, then its stored bytes:

```
2   magic            4F 43, "OC"
1   kind             7
1   codec            the codec id (§5) << 4; the low nibble is 0
uvarint  logical_offset   the group's start in the chunks' stream: the sum of
                          the logical lengths of the groups before it
uvarint  stored_len       its stored bytes, which follow
4   crc              CRC-32C of what the group decodes to
```

The groups lie end to end from `header_len`, in the order of the group table
(§6), so a reader finds each from the table alone: a group's envelope starts
where the one before it ends, and its length is `8` plus the lengths of its
two uvarints, written as §1 requires. A store's groups (§12) take the same
envelope, with `logical_offset` 0.

A reader MUST check that the envelope's magic, kind and codec byte are as
the group table says, and that the CRC-32C of the decoded group is the
envelope's; it MAY ignore the envelope's uvarints, which let a damaged
index be rebuilt from the groups alone. The groups MUST end at or before
`index_offset`.

A group decodes to exactly its `logical_len` bytes, or it is corrupt. Its
`stored_len` MUST be at least `logical_len / 1024`, rounded down, and at
most 2²⁸: a decompression bomb is refused before it is decoded. A writer
pads a group that codes to less, as its codec allows (§5).

## 5. Codecs

| Id | Codec | A group is |
| --- | --- | --- |
| 2 | `zstd` | a Zstandard frame |
| 6 | `flac` | FLAC frames of CD audio |
| 8 | `lzma2` | an LZMA2 stream |
| 9 | `xa` | CD-ROM XA ADPCM records, lossless |
| 10 | `str` | STR video sectors' data, lossless |
| 11 | `vag` | SPU ADPCM blocks, lossless |
| 12 | `pcm` | 16-bit PCM as FLAC frames |

Any other id is refused where a group of it is met. `0`, `1`, `3`, `4`, `5`
and `7` are reserved for the draft's `none`, `deflate`, `lz4`, `lzma`,
`brotli` and `avhu`, `13` and up for later codecs.

The metadata names codecs by these names, in lowercase. The parameters a
writer picks (ore-rs: Zstandard level 19, LZMA2 preset 9, FLAC level 8,
each with a window or dictionary of the group's size) change the stored
bytes only; a decoder needs none of them but what follows.

- **`zstd`**: one Zstandard frame (RFC 8878) holding the group, without its
  checksum or with it, then nothing, or skippable frames, which a writer
  pads with (magic `0x184D2A50`). A writer keeps its window to the group's
  size, 16 MiB at most.
- **`lzma2`**: a raw LZMA2 stream, as the xz format's LZMA2 filter holds it:
  chunks, then the end marker `0x00`, then nothing, or zeros, which a writer
  pads with. The dictionary size is not stored: as a match reaches back no
  further than the group's start, a decoder's dictionary of
  2^max(12, ⌈log₂ `logical_len`⌉) bytes suffices.
- **`flac`**: the group is 16-bit stereo little-endian PCM, CD audio, its
  `logical_len` a multiple of 4. It is stored as FLAC frames (RFC 9639)
  alone, without the `fLaC` marker or any metadata block: 2 channels,
  16 bits, 44,100 Hz, blocks of 4,704 samples, 8 CD sectors, the last
  shorter. Each frame's header says all a decoder needs. The frames' samples,
  interleaved left then right, little endian, are the group. Zeros may
  follow the last frame, which a writer pads with.
- **`pcm`**: the group is 16-bit little-endian PCM of a PlayStation 2
  stream. Its first stored byte is its layout: 0 mono, 1 stereo interleaved
  a sample at a time, 2 stereo interleaved 512 bytes a channel. Let `period`
  be 2, 4 or 1,024 bytes, and `whole` the group's `logical_len` rounded down
  to a multiple of it. FLAC frames as `flac`'s follow, of 1 channel for
  layout 0 and 2 otherwise, holding `whole / 2` samples: for layout 2, each
  1,024-byte period holds 256 samples of the first channel then 256 of the
  second, and the frames take them a pair at a time, sample `i` of the first
  then sample `i` of the second. Then come the `logical_len − whole` bytes
  past the last whole period, as they are, then zeros, which a writer pads
  with.
- **`xa`**, **`vag`**, **`str`**: lossless models of PlayStation audio and
  video, each an adaptive binary range coder over what the group's format
  holds, every byte kept, so that any bytes go through. A group of `xa` is
  records of 2,328 bytes, each a sector's first subheader copy and its
  2,324 bytes of data (§8.4); of `vag`, 16-byte SPU ADPCM blocks, a stream's
  48-byte `VAGp` header included; of `str`, video sectors' data, 2,048
  bytes a Form 1 sector, 2,324 a Form 2. Appendices D to G define them.

A writer MAY store any group with `zstd` or `lzma2` instead of the codec its
area suggests (§7): ore-rs does when Zstandard codes a group of audio
smaller, as when a disc flags data as XA audio.

## 6. The index

`index_len` bytes at `index_offset`, its CRC-32C `index_crc`. First the
records, every area's in turn, in the order `meta.media.areas` lists the
areas, each area taking its `records` (§7); then the group table. Nothing
may follow the group table.

### 6.1 Records

A record covers the next `len` bytes of its area's *stored stream* (§8), in
order, from 0:

```
1        kind
uvarint  len              1 to 16 MiB
         what the kind adds
```

| Kind | Name | Adds | Its bytes |
| --- | --- | --- | --- |
| 2 | `ZERO` | nothing | `len` zeros |
| 4 | `GENERATED` | `gen:u8`, then what the generator takes | what generator `gen` produces (§9) |
| 5 | `DEDUP` | `target:uvarint` | the stored chunk `target`, again |
| 7 | `CHUNK` | nothing | the next stored chunk |
| 9 | `STORE` | `delta:uvarint` | the store's chunk `id` (§12) |

The *stored chunks* are the `CHUNK` records' chunks, numbered from 0 in the
order their records come; each is the next `len` bytes of the groups' decoded
stream, in group order (§6.2). A `DEDUP` record names one already numbered:
`target` MUST be below the count of `CHUNK` records before it, and `len`
that chunk's length. A `STORE` record's `delta` is `zigzag` of its id less
the id of the `STORE` record before it in the index, or of 0 for the first.

A standalone ORE takes kinds 2, 4, 5 and 7; a thin one, 2, 4 and 9. Any other
kind, or one of the other sort of ORE, is refused. Kinds 0, 1, 3, 6 and 8
are reserved for the draft's `RAW`, `CODEC`, `FILL`, `PARENT` and
`PLACEHOLDER`, 10 and up for later ones. Kind 7 was the draft's `SOLID`,
whose sub-chunks the group table now gives.

An area's records MUST add up to its stored stream's length exactly, and the
records of all areas to `chunk_count`.

### 6.2 The group table

```
uvarint  count
count times:
  1        codec            its id (§5), not shifted
  uvarint  chunks           how many stored chunks it holds, in order
  uvarint  logical_len      at most 16 MiB
  uvarint  stored_len
```

The stored chunks fill the groups in order: group 0 holds the first `chunks`
of them, and so on. A group's chunks' lengths MUST add up to its
`logical_len`, and the groups MUST hold every stored chunk, and no more. A
thin ORE's `count` is 0.

### 6.3 Optional file index

`OPT_FILE_INDEX` describes a tree inside the image. When set, the region
starts at `index_offset + index_len` and ends just before `meta_offset`.
These offsets MUST be in order and within the file. The region has its own
limits and checksums outside the record index and metadata. A reader MAY
skip the entire region. Its absence, contents or failure MUST NOT change
the logical stream, identities or output names (§10).

```
4   magic             4F 46 54 31, "OFT1" (version 1)
4   decoded_len       1 to 67,108,864
4   crc               CRC-32C of the concatenated decoded pages
    pages             to exactly decoded_len decoded bytes, no trailing bytes
```

A page decodes to 65,536 bytes or the remaining length if smaller. A page
starts with a four-byte stored length from 1 to its decoded length, followed
by that many bytes. Equal lengths mean plain bytes. Otherwise the bytes
MUST be one independent Zstandard frame without a dictionary, with a window
of at most 65,536 bytes and exactly the expected output length. Entries
can cross pages. Readers MUST bound the region before reading it to
`12 + 67,108,864 + 4 × 1024` bytes and bound decoding by the page lengths.

The decoded bytes hold 1 to 524,288 entries, with no count or padding.
Each entry begins with the following fields.

```
2   path_len          1 to 4096 bytes
1   kind              0 file, 1 directory, 2 file with BLAKE3
    path              path_len bytes of UTF-8
```

Paths are relative, strictly increasing by unsigned UTF-8 bytes, case
sensitive, without normalization. The root is implicit. Each parent MUST
already appear as a directory. Components separated by `/` MUST be nonempty
and MUST NOT be `.` or `..` or contain NUL, `\` or `:`. An extractor also
checks the target filesystem's own naming and collision rules.

A directory ends there. A file continues as follows.

```
8   size              file length, at most logical_size
8   valid             bytes backed by extents, at most size
4   count             number of extents
    extents           count pairs of (start:8, len:8), in file order
    blake3            32 bytes, kind 2 only
```

Each extent covers `len > 0` bytes at absolute logical position `start`,
wholly within the image. Extents concatenate to exactly `valid` bytes,
followed by `size − valid` zeros. Empty files have zero extents. A reader
MUST bound counts by bytes remaining and check all sums before use.
Files may share bytes. At each position, read the area's **stored stream**
at the position minus the area's start, crossing area boundaries as needed.
Only the following mappings are defined in version 1.

| Platform | Areas | Paths written by ore-rs |
| --- | --- | --- |
| `nds`, `dsi` | `raw` | NitroFS under `data/`, overlays by file ID under `overlay/`, system files at the root. FNT bytes map to U+0000 through U+00FF. |
| `3ds` | `raw`, `ncch` | The game partition's plaintext files under `exefs/` and `romfs/`. RomFS names are converted from UTF-16LE. |
| `vita` | `raw`, `vita-pfs` | The game partition's paths. Omit the game's `sce_pfs` only for a game stored decrypted in full. |
| `switch` | `ctr` | Under the NCA filename, `exefs/`, `logo/`, `pfs0/` or `romfs/`. Opaque and patched BKTR views are omitted. |

On XCI, count exact `.nca` filenames across all partitions before
filtering out unreadable NCAs. A unique filename keeps its path. When
a filename occurs in multiple partitions, append `@` and the partition's
zero-based position in the root HFS0 table in decimal without leading
zeros. For example, `game.nca@2/exefs/main` names a file in the third
partition. These directory names cannot coincide with a literal NCA
filename, which ends in `.nca`. A duplicate within one partition makes
the listing ambiguous and ore-rs omits the index. The usual path and
listing limits apply after qualification.

Thus `raw` reads unchanged and `ncch`, `ctr` and `vita-pfs` read plaintext before
the transforms in §8. An index can describe only a supported subset of
the image. An absent index allows native filesystem discovery. A reader
using the index MUST refuse the indexed view on unknown versions or kinds,
bad checksums, malformed entries or unsupported extents. Damage to the
index does not prevent independent native discovery.

The original filesystem is authoritative. Even a structurally valid index
can disagree with it. Paths, extents and digests are untrusted claims.
A consumer requiring agreement MUST compare with the original filesystem.
A kind 2 digest covers the entire file including its zero tail. A reader
MUST verify it on a whole-file read and MUST NOT treat a partial read as
verified. Version 1 of ore-rs writes kinds 0 and 1.

## 7. The metadata

`meta_len` bytes at `meta_offset`, at most 16 MiB, its CRC-32C `meta_crc`:
one CBOR map. Maps have text keys; integers are unsigned; byte strings are
CBOR byte strings; lengths are definite.

A reader MUST ignore keys it does not know, which is how later versions add
to it (§14), and MUST refuse a value it does not know where this section
gives the values a field takes, an area kind or a codec, say. It MUST NOT
depend on the order of keys: OREs written before ore-rs wrote them in
canonical order are 1.0 files too. A writer SHOULD write the metadata in
RFC 8949 §4.2.1 core deterministic encoding, as ore-rs does from this
change on, so that two encodes of the same input are the same bytes:
integers in their shortest form, lengths definite, no tags, and each
map's keys in bytewise order, which for text keys puts the shorter key
first. A writer leaves out an optional key without a value. The listings
below give the keys in that order.

Below, `?` marks an optional key, `[ ]` an array.

```
meta = {
  media:      media,
  ? store:    { uuid: bytes(16) },        ; a thin ORE's store, §12
  ledger:     [ step ],
  identity:   [ identity ],
  provenance: provenance,
}

media = {
  ? cue:      bytes,                      ; a CD's cue sheet, as its dump has it
  ? sbi:      bytes,                      ; a CD's SBI, as its dump has it
  size:       uint,                       ; = logical_size
  areas:      [ area ],                   ; in the order their records come
  class:      uint,                       ; must equal the header's media_class, §13
  ? ticket:   { name: text, bytes: bytes },   ; an eShop title's ticket, a file of its folder
  platform:   text,                       ; §11
}

area = {
  len:          uint,                     ; bytes of the logical stream it covers, > 0
  ? file:       text,                     ; the file it is, or part of, §10
  ? hash:       { len: uint, pad: bool, block: uint, source: uint },  ; §8.13
  kind:         "raw" / "wii-partition" / "cd-data" / "cd-audio" / "wiiu" / "repeat" / "ps3" / "ctr" / "vita-pfs" / "sha256-blocks" / "xts" / "sha256-ctr" / "ncch",
  ? ncch:       { ? outer: layer, ? pieces: [ { len: uint, layer: layer, offset: uint } ] },  ; §8.14
  ? wiiu:       { ? outer: layer, ? pieces: [ { len: uint, layer: layer, offset: uint } ] },
  ? codec:      codec name,               ; what its groups were meant for, informational
  ? frame:      uint,                     ; a CD track's first sector, frames from 00:00:00
  start:        uint,                     ; where it starts in the logical stream
  ? period:     uint,                     ; a repeat's, §8.7, or a `sha256-blocks` area's, §8.11
  records:      uint,                     ; the index records it takes
  ? sectors:    bytes,                    ; a CD data track's sector map, §8.4
  ? title_key:  bytes(16) / bytes(32),    ; 32 only for `xts` (§8.12), 16 for all other keys
  ? iv:         bytes(16),                ; a `ctr` or `sha256-ctr` counter, §8.9, or a `vita-pfs` file's mask, §8.10
  ? keyreq:     text,                     ; a `ctr` region's key by name, not carried, §8.9
  ? exceptions: [ { block: uint, hashes: bytes(1024) } ],   ; a Wii partition's, §8.5
}

layer = { ? iv: bytes(16), ? ivs: bytes, key: bytes(16),
          mode: "chain" / "blocks" / "hashed" / "ctr", index: uint (< 65536) }
                                          ; `iv` and "ctr" for an `ncch` area's pieces only, §8.14

step       = { id: text, ? bytes: uint, verified: bool }
identity   = { algo: text, view: text, value: bytes }
provenance = { tool: text, params: { codec: codec name, group: uint, level: uint,
               chunker: { max: uint, min: uint, name: text } },
               ? decrypt_policy: "stored-encrypted" / "stored-decrypted" }
```

`ledger` and `provenance` are informational: what the writer did to the
input, and with what. A reader MUST NOT depend on either but to parse them;
ore-rs's steps are `wii-decrypt`, `wii-hashes`, `gc-wii-filler-prng`, `zero`,
`fill`, `mincdc-dedup`, `cd-sectors`, `wiiu-decrypt`, `wiiu-repeat`,
`ps3-decrypt`, `psn-decrypt`, `vita-files`, `vita-decrypt`,
`switch-decrypt`, `ctr-hashes` and `ctr-decrypt`, each
with the bytes it accounts for. `identity` is §10's.

## 8. Areas and how they read

The areas tile the logical stream: sorted by `start`, the first starts at
0, each where the one before it ends, the last at `logical_size`, none
empty. They are listed in the order their records come, which may differ:
a PlayStation 2 DVD's audio streams come after the rest of it.

Each area has a *stored stream*, which its records cover in order (§6.1),
and its bytes of logical stream are made from it as its kind says:

| Kind | Stored stream | Logical bytes |
| --- | --- | --- |
| `raw` | `len` bytes | the stored stream |
| `cd-audio` | `len` bytes | the stored stream: a CD track's PCM |
| `cd-data` | its sector map's planes (§8.4) | the track's sectors rebuilt |
| `wii-partition` | `len / 0x8000 × 0x7C00` bytes | the partition's blocks hashed and encrypted (§8.5) |
| `wiiu` | `len` bytes | the stored stream encrypted by its layers (§8.6) |
| `repeat` | none | the logical stream `period` bytes before (§8.7) |
| `ps3` | `len` bytes | the stored stream encrypted sector by sector (§8.8) |
| `ctr` | `len` bytes | the stored stream encrypted as one AES-128-CTR stream (§8.9) |
| `vita-pfs` | `len` bytes | the stored stream encrypted sector by sector as a PS Vita game's file (§8.10) |
| `xts` | 3,072 bytes | a Switch NCA header encrypted in six AES-128-XTS sectors (§8.12) |
| `sha256-blocks` | none | the SHA-256 of 4 KiB blocks of the logical stream before it (§8.11) |
| `sha256-ctr` | none | encrypted SHA-256 digests of stored plaintext blocks (§8.13) |
| `ncch` | `len` bytes | a 3DS NCCH: the stored stream encrypted by its CTR regions, then its CDN chain if any (§8.14) |

A reader MUST refuse an area missing what its kind needs: `cd-data` its
`sectors` and `frame`, `cd-audio` its `frame`, `wii-partition` its
`title_key`, `wiiu` its `wiiu`, `repeat` its `period`, `ps3` its
`title_key`, `xts` its `title_key`, `ctr` its `iv` and one of `keyreq` and `title_key`,
`vita-pfs` its `iv` and `title_key`, `sha256-blocks` its `period`,
`sha256-ctr` its `hash`, `iv` and `title_key`, `ncch` its `ncch` — and one carrying what its kind must
not: a `ctr` area carrying both `keyreq` and `title_key`, a `vita-pfs`
area carrying `keyreq`.

### 8.1 `raw`

The stored stream is the logical bytes. A cartridge's ROM, a disc image's
bytes outside its partitions, a title's files kept as they are.

### 8.2 `cd-audio`

A CD audio track, its `len` a multiple of 2,352, its `frame` at most
2³¹ − 1: its 16-bit little-endian stereo PCM, as its BIN holds it. Its
groups are usually `flac`.

### 8.3 Sectors and frames

A CD track's sector `i` lies at frame `frame + i`, frames counted from
00:00:00 at 75 a second, so that a disc's first sector, at LBA 0, is frame
150. A GD-ROM's tracks count their frames the same way, its high-density
area starting at LBA 45,000, frame 45,150.

### 8.4 `cd-data`

A CD data track, its `len` a multiple of 2,352, its `frame` at most
2³¹ − 1. Only what cannot be generated of its sectors is stored, in three
planes, and its `sectors` map says what each sector is.

**The map** is Zstandard compressed. Decompressed, it is for each sector, in
order, one byte, `kind | DIFFERS (0x80) | VIDEO (0x40)`, then, for a kind
with a subheader, the subheader's first 4-byte copy, and its second when
`DIFFERS` is set:

| Kind | Sector | Data bytes | Subheader |
| --- | --- | --- | --- |
| 0 | raw: kept whole | 2,352 | no |
| 1 | all zeros | 0 | no |
| 2 | Mode 1 | 2,048 | no |
| 3 | Mode 2 Form 1 | 2,048 | yes |
| 4 | Mode 2 Form 2 | 2,324 | yes |
| 5 | Mode 2 Form 2, its EDC zero | 2,324 | yes |

Without `DIFFERS`, the subheader's second copy is its first. A reader MUST
refuse a kind above 5, `DIFFERS` or `VIDEO` on a sector without a
subheader, and a map whose sectors are not the track's, `len / 2,352`; it
MUST bound what it decompresses by 9 bytes a sector before allocating it.

**The planes.** Each sector's data goes in one plane:

- *video*, if `VIDEO` is set: STR video, its data, 2,048 or 2,324 bytes as
  its kind has;
- else *XA*, if it is of kind 4 or 5 and its subheader's third byte has bit
  `0x04` set and its fourth byte has neither bit of `0x30`: XA ADPCM, a
  record of 2,328 bytes, its subheader's first copy then its 2,324 bytes of
  data;
- else *data*: its data bytes, as many as its kind has.

The stored stream is the data plane, then the video plane, then the XA
plane, each its sectors' records in the order of the sectors. A reader takes
an XA sector's subheader from the map, its record's first 4 bytes being
only what the `xa` codec models. The planes are usually stored in groups of
`zstd`, `str` and `xa`, in that order.

**A sector is rebuilt** from its kind, its frame, its subheader and its
data as Appendix B says.

### 8.5 `wii-partition`

A Wii partition's data area, from its first block, its `len` a multiple of
0x8000: 32 KiB blocks, each 0x400 bytes of hashes then 0x7C00 of data, as
the disc holds them encrypted with the partition's title key, `title_key`,
stored decrypted. The stored stream is the blocks' data alone, 0x7C00 bytes
a block, in order; the hashes are recomputed.

The blocks are in groups of 64, 2 MiB, the last group perhaps shorter. For
each group, its blocks' data, with zero blocks for the ones a last group
lacks, is hashed with SHA-1 as a Wii disc does:

- each block's H0 table, at 0x000 of its hashes, is the SHA-1 of each of
  its 31 KiB of data, 20 bytes each, 31 of them;
- each block's H1 table, at 0x280, is the SHA-1 of the H0 tables of the 8
  blocks of its eighth of the group, in order, the same in all 8;
- each block's H2 table, at 0x340, is the SHA-1 of the H1 table of each of
  the group's 8 eighths, in order, the same in all 64;
- the rest of its hashes, at 0x26C, 0x320 and 0x3E0, is zeros.

Then each block whose number counted from the partition's first block,
`group × 64 + j`, an `exceptions` entry names takes that entry's 1,024
bytes instead, as the disc has them decrypted. Each block is then
encrypted with AES-128-CBC and the title key: its hashes from an IV of
zeros, then its data from the IV that is bytes 0x3D0 to 0x3E0 of its
encrypted hashes.

### 8.6 `wiiu`

A region of a Wii U disc, or an eShop title's content, its `len` a multiple
of 16, stored decrypted: the stored stream is its plaintext, and its
logical bytes are that plaintext encrypted by the region's layers, first
each piece's, then the outer layer's.

- A **piece** encrypts its `len` bytes from `offset` in the region with its
  layer, the piece's first byte being its layer's byte 0. Pieces are sorted
  by offset, do not overlap, lie within the region, start on a multiple of
  16 and are not empty; their mode is `chain` or `hashed`.
- The **outer** layer, if any, encrypts the whole region, after the pieces.

Each layer is AES-128-CBC with its `key`, over `n` bytes, a multiple of 16,
in one of three modes. Let `iv(k)` be, for `k` = 0, 16 bytes of zeros with
`index` big endian in the first two; for `k` > 0, 16 bytes of zeros with
`k` big endian in the last eight.

- **`chain`**: one CBC chain from `iv(0)`. `ivs` holds 16 bytes for each
  64 KiB boundary within the layer, `⌈n / 0x10000⌉ − 1` of them: the
  ciphertext's 16 bytes before it, so that a reader encrypts from any
  boundary, taking it as the IV there. A reader MUST refuse `ivs` of any
  other length, and any `ivs` on a layer of another mode.
- **`blocks`**: each 64 KiB block `k` of the layer is a chain of its own
  from `iv(k)`. Outer layers only.
- **`hashed`**: `n` is a multiple of 0x10000. Each 64 KiB block `k` of the
  layer is 0x400 bytes of hashes, encrypted from an IV of zeros, then 0xFC00
  of data, encrypted from the IV that is the 16 bytes at `20 × (k mod 16)`
  of its plaintext hashes, which are stored, as the disc has them, with
  its data.

`index` is the content's index in its title, or the cluster's on the disc,
as the title or partition gives it.

### 8.7 `repeat`

A Wii U disc's mastering fills a partition's free space with the region
before it. A `repeat` area's logical bytes are the logical stream's
`period` bytes before them, read from what comes before, perhaps from
another `repeat`: byte `x` of the area is byte `start + x − period` of the
logical stream. `period` MUST be above 0, a multiple of 0x8000, and at most
`start`, and the area takes no records.

### 8.8 `ps3`

A PlayStation 3 disc's sector 0 lists the regions it leaves plain; those
between them are encrypted, each 2,048-byte sector on its own with
AES-128-CBC, the disc key `title_key`, its IV the sector's number counted
from the disc's first, as a 128-bit big-endian integer. A `ps3` area is
such a region stored decrypted: its logical bytes are its stored stream,
each whole sector encrypted so. `start` and `len` MUST be multiples of
2,048. A writer without the disc key stores the region as `raw`, as it is.

### 8.9 `ctr`

A region stored decrypted and encrypted back on read as one AES-128-CTR
stream: the counter at offset *o* of the area is `iv` plus *o*/16, a
128-bit big-endian integer, and the key is the area's `title_key`, a key
the object carries, or else the one `keyreq` names, which it does not. A
reader resolves a `keyreq` from its built-in constants of the format
before any keyring; `ps3-pkg-retail`, the key of
every retail PlayStation 3 package, is one. The keystream follows from
the key, the `iv` and the offset alone, so a read may start at any byte.
What a writer without the key stores instead is `raw`, and
`provenance.decrypt_policy` says `stored-encrypted`.

### 8.10 `vita-pfs`

A PS Vita game's file, as a game card's PFS encrypts it, stored
decrypted: the area is the whole file. Its logical bytes are its stored
stream in sectors of 32,768 bytes, the last perhaps shorter, each
AES-128-CBC under `title_key`, the game's data key, from its own IV:
the sector's offset in the file, a 64-bit little-endian integer in the
IV's first 8 bytes, its last 8 zero, XORed with `iv`, the file's mask.
A sector's last bytes short of a 16-byte block are XORed with the
encryption under `title_key` of the ciphertext block before them, or of
the IV in a sector shorter than a block. Both keys are the title's own,
derived by the writer from the card's license and the user's keys, and
the object carries them. What a writer without the keys, or without the
card's secret, stores instead is `raw`.

If a writer uses `vita-pfs` for any file of a game, it MUST use it for
every PFS-encrypted file of that game. A tree reader can then serve the
stored game without its `sce_pfs` directory. When any encrypted file
cannot be stored decrypted, the writer MUST leave the entire game as
the card holds it.

### 8.11 `sha256-blocks`

Hashes a reader recomputes rather than reads: a 3DS card's RomFS keeps,
after its files, its level 2, the SHA-256 of each 4 KiB block of its
level 3. A `sha256-blocks` area's logical bytes are, 32 for each block in
order, the SHA-256 of each 4,096-byte block of the logical stream from
`period` bytes before the area: bytes `32i` to `32i + 31` of the area are
the SHA-256 of the logical stream's bytes `start − period + 4096i` to
`start − period + 4096i + 4095`, read from what comes before. `len` MUST
be a multiple of 32, `period` at most `start` and at least
`len / 32 × 4096`, so that every block ends before the area, and the area
takes no records. The blocks MUST NOT overlap any `sha256-blocks`, `sha256-ctr`
or `repeat` area, nor the blocks any other area hashes: a hash
is of stored bytes, and a block makes one hash, so that what one read
costs is bounded, whatever the metadata says. A writer whose
input's hashes are not those stores them as `raw`.

### 8.12 `xts`

One decrypted Switch NCA header, the first 0xC00 bytes of the NCA.
A reader MUST refuse this kind outside platform `switch` and classes
96 and 97, a `len` other than 0xC00, a missing or non-32-byte `title_key`,
or an `iv` or `keyreq`. The start in the enclosing image need not be
sector aligned.

The logical bytes are the stored bytes encrypted with AES-128-XTS.
Split `title_key` into the first 16 bytes (data key) and last 16 bytes
(tweak key). Each 512-byte sector is a separate data unit. Its number
is 0 through 5 relative to the start of this header, encoded as a
128-bit **big-endian** integer. Encrypt that integer with the tweak
key to obtain the first tweak. For each 16-byte block, XOR with the
tweak, encrypt with the data key, then XOR with the same tweak. Advance
the tweak by multiplying by x in the XTS field, interpreting it as
little-endian, shifting left one bit and XORing 0x87 into the first
byte if the high bit carried out. No sector has a partial block.

A writer without a working header key leaves the header `raw`. A header
can be decrypted even if a section stays opaque. The key is the user's
console-wide header key, carried in full even in a thin ORE. Readers
unaware of this kind MUST refuse the object (§14).

Native tree discovery can follow the NSP's PFS0 or the XCI's root and
partition HFS0 tables to NCAs starting at `xts` areas. It uses the FS
headers to find ordinary CTR sections stored decrypted, then the last
hash region's PFS0 or RomFS. File paths and plaintext extents follow
§6.3. The header itself is never an indexed file extent. A patched
RomFS that needs its base game is omitted.

### 8.13 `sha256-ctr`

A Switch NCA section or a 3DS card's encrypted RomFS can regenerate the
table that hashes its data. This kind takes no records, no `period` and no
`keyreq`. Both `title_key` and `iv` are 16 bytes. Only this kind may carry
`hash`.

`hash.source` is an absolute byte offset in the logical image. The range
of `hash.len` bytes there MUST be nonempty. No two hash sources may overlap
(§8.11). Only the following layouts are valid.

- On `switch` (class 96 or 97), the source lies entirely in the `ctr`
  area immediately following the table in logical order. That area MUST
  carry the same key and continue the counter, its IV equal to the table's
  IV plus `len / 16` modulo 2^128, big endian. The source may start after
  a gap within that area.
- On `3ds` (class 17), the table holds RomFS level 2. The source is
  level 3 including its final alignment bytes. Its length MUST be a
  multiple of 4096, `hash.block` MUST be 4096 and `hash.pad` false. The
  source lies entirely in the last piece of the immediately preceding
  `ncch` area (§8.14). That area MUST have no outer layer and the piece
  MUST end at the table. The table uses the piece's key and continues
  its counter at the next AES block. Any encrypted alignment bytes after
  level 2 continue the same counter in a separate `ncch` area.

Split the source's **stored plaintext** from its first byte into blocks
of `hash.block` bytes, a power of two from 512 through 1,048,576 inclusive.
For a short final block, append zeros up to the block size if `hash.pad`
is true (IVFC) or hash the short block as is if false (HierarchicalSha256).
Concatenate each block's SHA-256 digest in order. The table's `len` MUST
equal `32 × ceil(hash.len / hash.block)`. Encrypt the digests as in §8.9
using the table's key and IV to obtain the logical bytes. A reader MUST
refuse any violation of these constraints at open.

A Switch writer takes the block size from the FS header, using the data level's
log2 size for IVFC. On both platforms the writer MUST check every digest
against the decrypted dump before omitting the table. On mismatch it stores the original table.
Upper hash levels and alignment bytes remain stored in either case.

Only the level that hashes the data is regenerated, on either platform:
no hash source lies in a hash area (§8.11), so no level is computed from a
computed one. On real cards the levels above it were at most 0.0061% of
the hashed data. Regenerating them would make a cold read of one 32-byte
entry hash 512 KiB of a 3DS RomFS, 8 MiB of a Switch section, and, at the
top of a Switch table, the whole section.

### 8.14 `ncch`

A 3DS NCCH, an eShop title's content or all or part of a game card's partition, stored
decrypted: the stored stream is its plaintext, and its logical bytes are that plaintext encrypted by
its `ncch`, laid out as a `wiiu` area's layers are (§8.6), first each
piece's, then the outer layer's. `len` is a multiple of 16.

- The **outer** layer, if any, is the CDN's, and a card's partition has
  none: AES-128-CBC of mode `chain`
  under the title key, from `iv(0)` of the content's `index`, its `ivs`
  as §8.6 gives them. No other mode is valid.
- Each **piece** is one of the NCCH's own regions, or part of one, of mode
  `ctr`: AES-128-CTR under its `key`, its `iv` the counter of the area's
  16-byte block its first byte lies in. Byte `o` of the area within the
  piece takes keystream byte `o mod 16` of the AES block whose counter is
  `iv + ⌊o / 16⌋ − ⌊offset / 16⌋`, a 128-bit big-endian integer. A piece
  may start and end anywhere: an ExeFS file under the secondary key ends
  where its bytes do, and the ExeFS's key takes over within that block.
  Pieces are sorted by offset, do not overlap, lie within the area and are
  not empty. A `ctr` piece carries `iv`, 16 bytes, and no `ivs`; no other
  mode is valid, and no other layer carries `iv`.

A writer derives each key with the console's key scrambler from the
user's keys, and stores the NCCH's layer decrypted only when the NCCH's
ExHeader hash and its ExeFS's and RomFS's superblock hashes check out
under them; otherwise its pieces are left out and the NCCH is stored as
the CDN's chain leaves it. Without the title key, the content is `raw`; a
card's partition whose layer is not decrypted is `raw` too.
A reader needs no key: each layer carries its own.

## 9. Generators

A `GENERATED` record names its generator with a byte, then what it takes:

| Id | Generator | Takes | Produces |
| --- | --- | --- | --- |
| 4 | `gc-wii-filler-prng` | `seed`, 68 bytes | the padding of a GameCube or Wii disc (Appendix A) |
| 5 | `fill` | `byte`, 1 byte | `len` copies of `byte`, as a ROM's padding |
| 7 | `xbox-filler-prng` | `state`, 12 bytes | the filler of an Xbox disc an early layout tool mastered (Appendix H) |

Any other id is refused. 0 to 3 and 6 are reserved for the draft's
`cd-edc`, `cd-ecc-c22`, `cd-sync-header`, `pattern-run` and
`zero-fill-tail`, 8 and up for later ones. A generator is never changed in
place: a new one takes a new id.

**`gc-wii-filler-prng`** restarts at each record. The record lying at
offset `at` of its area's stored stream produces, from its byte `x`, the
generator's output for `seed` from offset `((phase + at) mod 0x8000) + x`,
where `phase` is the area's `start` for a `raw` area and 0 for any other:
the padding counts from the disc's 32 KiB blocks outside a Wii partition,
and from its data's within one.

**`xbox-filler-prng`** restarts at each record, from its `state`: the
record's byte `x` is the generator's output from byte `x` of that state.

## 10. The logical stream, identity and outputs

The **logical stream** is the bytes the areas make, from 0 to
`logical_size`: a disc's image as its DAT lists it; a cartridge's ROM; a
CD's tracks' BIN files, end to end in the order its cue sheet names them;
an eShop title's files, end to end in the order of their names.
`logical_hash` is its BLAKE3. A reader that reads it all MUST check it, and
report a mismatch as damage.

**Identity** lists the hashes a DAT knows the input by, recorded as it was
written: each an `algo`, `blake3-256`, `sha-1`, `md5` or `crc-32` (ISO-HDLC,
the zlib one, 4 bytes big endian), and a `view`, what it covers: `logical`,
the logical stream; `image`, a game card's image a dump holds behind a
header (§11), as a DAT listing the image alone hashes it; `trimmed`, a
Switch game card's dump up to its valid data end, as a DAT listing trimmed
dumps hashes it; or a file's name, for each file of a CD (its tracks, its
cue sheet, its SBI), of a title (its files, its ticket) or of a set (its
files). The `blake3-256`
of the `logical` view is `logical_hash`. A stored hash is a claim: a check
that matters recomputes it.

**Outputs.** What a reader writes the logical stream back out as:

- a disc image or a ROM, the logical stream as one file; a cartridge's ROM
  SHOULD take its first area's `file` as its name;
- a game card's dump, of class 96, the logical stream as one file, which
  SHOULD take its first area's `file` as its name;
- a set, of class 16 or 17, whose areas name more than one `file`: a game's
  ROMs, a floppy game's disks or a cartridge's chips, a folder of its files,
  each the areas, by `start`, that run on with the same `file`, from the
  first's `start` for their lengths together;
- a CD or GD-ROM, which has a `cue`: the cue sheet, `cue`'s bytes; each area
  a track's file named `file`, beside the cue sheet, its bytes from `start`
  to `start + len`; and if there is an `sbi`, its bytes, named as the cue
  sheet with the extension `.sbi`;
- an eShop title, of class 97: a folder of its files, each the areas, by
  `start`, that run on with the same `file`, from the first's `start` for
  their lengths together; and its `ticket`, `bytes` under `name` — one
  file, a Switch NSP, when its areas name only that file and it has no
  `ticket`;
- a PlayStation Network package, of class 98: its files, each the areas
  that run on with the same `file`, as a set's are — one file, the
  package, when it has no licence, a folder of the two when it has.

A reader MUST refuse to write a file whose name is not a bare file name,
holding no directory, or that another file of the same output takes.

## 11. Media classes

| Id | Class | What | `platform` | Areas |
| --- | --- | --- | --- | --- |
| 16 | `rom-flat` | a file taken whole, as a DAT hashes it: a floppy's image, or a game's several | §11.1 | `raw` |
| 17 | `rom-cartridge` | a cartridge's ROM, as its dump holds it, or a game's several | §11.1 | `raw`, and a 3DS card's `sha256-blocks`, `ncch` and `sha256-ctr` |
| 32 | `cd-2352` | a CD of data tracks, 2,352-byte sectors | `cd` | `cd-data` |
| 33 | `cd-mixed` | a CD with audio tracks | `cd` | `cd-data`, `cd-audio` |
| 48 | `gd-rom` | a GD-ROM: a CD's single-density area and its high-density area | `gd-rom` | `cd-data`, `cd-audio` |
| 64 | `dvd-2048` | a disc image of 2,048-byte sectors, or a Wii U disc's of 32 KiB | `gamecube`, `wii`, `ps2`, `ps3`, `psp`, `wiiu`, `xbox`, `xbox360` | `raw`, `wii-partition`, `wiiu`, `repeat`, `ps3` |
| 96 | `gamecard` | a game card's dump, as its DAT lists it: a PS Vita card whole, its image, or its image behind a PSV or VCI header; a Switch card's XCI | `vita`, `switch` | `raw`, `ctr`, `xts`, `sha256-ctr`, `vita-pfs` |
| 97 | `cdn-title` | an eShop title as its CDN delivers it: a Wii U or 3DS title's CDN folder, or a Switch NSP, its CDN files in one PFS0 | `wiiu`, `3ds`, `switch` | `raw`, `wiiu`, `ncch`, `ctr`, `xts`, `sha256-ctr` |
| 98 | `psn-package` | a PlayStation Network entry as its CDN delivers it: a PKG, its licence beside it when there is one | `ps3` | `raw`, `ctr` |

The class tells a reader what an emulator is handed: sectors of 2,352 bytes
with a cue sheet's tracks, an image, a ROM, or a folder of files. Ids the
draft's registry names and 1.0 does not build are reserved: 0 `opaque`, 49 `gdr1`, 65 `dvd-raw-2352`, 80 `bd-2048`, 112
`nand`, 128-130 `hdd-512`, `hdd-4096`, `mo`, 144 `av-frames`, 160
`folder`, 240 `flux-track`, 241 `tape-pulse`.

### 11.1 Platforms

`platform` names the system, for a reader to tell an emulator; it does not
change how the ORE decodes. A cartridge's is one of `32x`, `3ds`, `a2600`,
`a5200`, `a7800`, `colecovision`, `dsi`, `gb`, `gba`, `gbc`, `gg`, `jaguar`,
`lynx`, `md`, `n64`, `nds`, `nes`, `ngp`, `ngpc`, `odyssey2`, `pce`,
`pokemini`, `satellaview`, `sg1000`, `sgx`, `sms`, `snes`, `sufami`, `vb`,
`ws` and `wsc`; a floppy's, of class 16, one of `amiga`, `fds`, `n64dd` and `st`,
the image an FDS or a 64DD disk's, its BIOS's, or an IPF as the DAT lists it. A reader SHOULD accept a platform it does not know.

## 12. Stores

A store holds the chunks of many thin OREs, each kept once: a folder named
`.ore-store`, holding `store.index`, its copy `store.index.copy`, its
segments, and `store.lock`, which writers lock. A thin ORE finds its store
as the nearest `.ore-store` up from its own folder, its own folder's first:
a system's folder holds its store, and every folder beneath it finds it.
The store's index MUST have the uuid `meta.store` names, or it is another
store.

### 12.1 `store.index`

A reader reads `store.index`, or `store.index.copy` if the former is missing
or unreadable; a writer replaces each whole, the index first.

```
4   magic          "ORSI"
2   version        3, or 2 or 1 (below)
1   id_bits        32 or 64: chunk ids' width; at most 2^id_bits chunks
1   parity         parity shards new segments are given, 0 to 16
16  uuid
8   segment_size   what a writer grows a segment to, informational
4   next_segment   the number the next segment takes
4   segments       their count
8   groups         their count, under 2^32 − 1
8   chunks         their count
then segments × 13: number:u32, len:u64, parity:u8
then groups × 21:   segment:u32, offset:u64, codec:u8, logical_len:u32, stored_len:u32
then chunks × 32:   digest:16, group:u32, offset:u32, len:u32, refs:u32
then pages × 4:     CRC-32C of each page
4   CRC-32C of the page CRCs
```

A *page* is 65,536 bytes of the header and the tables, from the index's
first byte, the last one shorter where the chunk table ends; its CRC is
the CRC-32C of its bytes. A reader MUST check each page it reads against
its CRC, and the page CRCs against theirs, and MAY read only the pages
holding the records it needs: a thin ORE's reader needs the segment table
and its own chunks' and groups' records, not a store's whole index.

The tables and the page CRCs MUST add up to the index's length. Version 2
has no page CRCs: one CRC-32C of all the bytes before it follows the
tables, and a reader checks the whole index against it. Version 1 is
version 2 with 12-byte segment records, without `parity`: each segment
takes the header's. A writer writes version 3.

A segment's number is below `next_segment`, and no two share it. A group lies in its
segment from `offset`, at least 32, its envelope and stored bytes ending
within the segment's `len`, its `logical_len` at most 16 MiB and its
`stored_len` at least `logical_len / 1024`, as §4's. A chunk is the bytes
from `offset` of its group's decoded bytes, `len` of them, above 0; its
`digest` is the first 16 bytes of the BLAKE3 of those bytes; `refs` counts
the games using it, informational. A chunk whose `group` is `0xFFFFFFFF` is
in no group any more, its id kept for when it comes back.

A thin ORE's `STORE` record names a chunk by its id, its number in the
table. A reader MUST refuse an id the table does not hold, a chunk in no
group, or one whose `len` is not the record's. It MAY check a chunk's bytes
against its `digest` where it reads a game whole, as a check or a
conversion does: a group's CRC already finds damage to its bytes, and the
logical BLAKE3 a whole game's, so a read for an emulator need not.

### 12.2 Segments

Segment `n` is the file `segment-` and `n` in six or more decimal digits,
zero padded, then `.ores`: `segment-000001.ores`. It starts with a 32-byte
header, then its groups, each an envelope and its stored bytes (§4), to its
`len`:

```
4   magic     "ORSS"
2   version   1
2   zero
4   number
4   zero
16  uuid      the store's
```

A reader MUST check the header is exactly this before reading a group of it.
A segment with `parity` above 0 is *sealed*: its parity follows its `len`
bytes (Appendix C). Parity is for checking and repair; reading needs none
of it.

## 13. Limits a reader enforces

A reader MUST refuse, rather than allocate, loop or read past what the file
holds, when:

- a region, the index or the metadata, lies past the end of the file, fails
  its CRC, or, for the metadata, is above 16 MiB;
- a store index's page it reads, or its page CRCs, fail their CRC, or, for
  version 1 or 2, the index fails its CRC;
- the metadata's `size` is not `logical_size`, its `class` is not
  `media_class`, a thin ORE names no store or
  a standalone one names one, or a uuid is not 16 bytes;
- the areas do not tile the logical stream, or one fails §8's rules;
- a record is of an unknown kind or generator, of length 0 or above 16 MiB,
  or names a chunk §6 does not allow;
- an area's records do not add up to its stored stream, or all of them to
  `chunk_count`;
- a group's codec is unknown, its `logical_len` above 16 MiB, its
  `stored_len` above 2²⁸ or below `logical_len / 1024`, its chunks not its
  length, or the groups overlap the index;
- the index holds more than it describes;
- a group's envelope, CRC or decoded length is not what its table says;
- a store's index or segment, or a chunk, fails §12's rules.

It MUST bound what a length from the file makes it allocate by what the file
can hold, as §8.4 does a sector map, and MUST NOT recurse on the metadata.

## 14. Compatibility

What is in a file of this layout reads the same in every later reader;
what a later writer adds, a reader of this layout reads past, unless it
cannot decode without it:

- **A layout break** changes the magic, `ORE1` to `ORE2`, which a reader of
  this layout refuses, naming it. Nothing planned needs one.
- **An addition** raises `spec_version`, which is not a gate: a reader of
  this layout reads a file of a later version.
- **What a reader needs to decode** — a record kind, a generator, a codec, an
  area kind, a media class — is refused where it is met by a reader not
  knowing it, as for a `flags_required` bit.
- **What a reader can do without** sets a `flags_optional` bit or fills a
  region a reader leaves unread: bytes after its last structure, the header
  past 192 bytes or its reserved fields, metadata keys it does not know.

ore-rs's `tests/compat.rs` holds its reader to this: a higher
`spec_version`, an unknown optional flag, filled reserved fields, a longer
header and appended bytes read the same; an unknown required flag, a shorter
header and `ORE2` are refused.

## 15. Reserved for later

The design draft this version was finalized from specifies more than 1.0 builds. These keep their place, so that they
arrive as additions (§14):

- **Fixity**: a BLAKE3 tree over the chunks, its root in `merkle_root`, in
  the region `fixity_*` names; and in-file parity, `OPT_PARITY`. Zero while
  absent.
- **AUX**: non-reproducible provenance, the region `aux_*` names, outside
  identity.
- **Tail index**, `OPT_TAIL_INDEX`: a copy of the index after the rest.
- **The `deep` profile**, 2: informational, as the profile byte is.
- **Sparse indexes**, `index_kind` 1, and **library files**, several objects
  in one, `object_count` above 1.
- **Required flags** 2-4, the draft's `REQ_SEALED`, `REQ_LEDGER_SIGNED` and
  `REQ_PLANES`; **prefilters**, the codec byte's low nibble; **parent
  objects**, `PARENT` records; **key requests**, `meta.keyreq`; **fidelity**
  grades 1 and 2.

## 16. Conformance vectors

[`spec/vectors`](spec/vectors) holds OREs of every media class and record
kind, every codec, a store with sealed segments and the thin OREs that read
through it, and hostile files a reader MUST refuse. Its `manifest.tsv` lists,
for each:

```
vector  <path>  ok      <logical_size>  <logical BLAKE3, hex>  <what it covers>
vector  <path>  refuse  -               -                      <why>
file    <path>  <output file>  <size>  <SHA-1, hex>
```

A reader conforms to 1.0 when it reads every `ok` vector's logical stream to
its size and BLAKE3, writes each of its outputs (§10) to the manifest's
sizes and SHA-1s, and refuses every `refuse` vector. ore-rs's
`tests/vectors.rs` holds it to them. The vectors' inputs are synthetic, made
by ore-rs's tests, with test keys of no console.

The two file-index vectors reconstruct the same DS image. In `files.ore`,
`data/voice/en` contains the five ASCII bytes `hello` and `data/empty` is
empty. In `files-bad-crc.ore` the indexed view alone fails its CRC.

`switch.ore` holds an NSP with no file index. Its NCA
`00112233445566778899aabbccddeeff.nca` contains `exefs/main` with
the ASCII bytes `program` and `romfs/sound` with `music`.
`hostile/xts-key.ore` shortens the header key to 31 bytes, and
`hostile/xts-iv.ore` gives the header area an `iv`.

`switch-partitions.ore` holds an XCI with `game.nca@1/exefs/main` and
`game.nca@2/exefs/main` containing the ASCII bytes `normal` and `secure`
respectively. The unique `other.nca/exefs/main` contains `unique`.
Each of these three roots also holds `romfs/sound` containing `music`.

`switch-hashes.ore` holds the same files as `switch.ore` with computed PFS0 and IVFC
tables. The `hostile/hash-*.ore` vectors cover zero and oversized blocks,
a source crossing an area boundary, a different key and chained tables.

`3ds-encrypted.ore` holds an encrypted 3DS card, its partition stored
decrypted in an `ncch` area without an outer layer. `3ds-title.ore` holds
a 3DS title's CDN folder, each content stored decrypted in an `ncch` area
under its CDN chain, its ticket an output that is not in the logical
stream. Both carry their keys, so a reader needs none to read them.

## Appendix A: the GameCube and Wii padding generator

A lagged Fibonacci generator, k = 521, j = 32, of 32-bit words: what a
GameCube or Wii disc's mastering fills unused space with, and RVZ stores as
its seed. A port of Dolphin's `LaggedFibonacciGenerator`.

**Seeding.** The seed is 68 bytes, 17 words `s[0..17]`, each big endian.

1. `b[i] = s[i]` for `i` in 0..17.
2. For `i` in 17..521: `b[i] = (b[i−17] << 23) ^ (b[i−16] >> 9) ^ b[i−1]`,
   in 32 bits.
3. Each word `b[i] = (b[i] & 0xFF00FFFF) | ((b[i] >> 2) & 0x00FF0000)`.
4. Step 4 times.

**A step** is, for `i` in 0..32, `b[i] ^= b[i + 489]`; then for `i` in
32..521, `b[i] ^= b[i − 32]`.

**Output.** The generator's output is the 2,084 bytes of `b[0..521]`, each
word big endian, then a step, the next 2,084 bytes, and so on. Its output
from offset `o` skips the first `o` bytes.

## Appendix B: CD sectors

As ECMA-130 lays them out. A sector of kind 0 is its 2,352 bytes of data; of
kind 1, 2,352 zeros. Every other sector starts with the sync, `00`, ten
`FF`, `00`; then its address, its frame `f` as minutes `f / 4500`, seconds
`f / 75 mod 60` and frames `f mod 75`, each a BCD byte; then its mode byte;
its data at the offset its kind gives; and zeros where nothing else is put:

| Kind | Mode byte | Bytes 16-23 | Data | EDC | Then |
| --- | --- | --- | --- | --- | --- |
| 2, Mode 1 | 1 | — | 16, 2,048 bytes | of bytes 0-2063, at 2064 | 8 zeros, then P and Q parity at 2076 |
| 3, Form 1 | 2 | subheader, both copies | 24, 2,048 bytes | of bytes 16-2071, at 2072 | P and Q parity at 2076 |
| 4, Form 2 | 2 | subheader, both copies | 24, 2,324 bytes | of bytes 16-2347, at 2348 | — |
| 5, Form 2 | 2 | subheader, both copies | 24, 2,324 bytes | zero | — |

**The EDC** is a CRC-32 of the reflected polynomial `0xD8018001` (normal
`0x8001801B`), initial value and final xor 0, stored little endian.

**The P and Q parity** are ECMA-130 Annex A's Reed-Solomon product code: P,
172 bytes at 2076, over bytes 12 to 2075, 86 columns of 24; Q, 104 bytes at
2248, over bytes 12 to 2247, P included, 52 diagonals of 43. For a Mode 2
sector, the 4 address and mode bytes are taken as zeros. MAME's
`cdrom_file::ecc_generate` and ore-rs's `crates/cd/src/ecc.rs` compute it.

## Appendix C: a store segment's parity

A sealed segment, of `len` bytes and `p` parity shards, 1 to 16, is followed
by its parity shards, its table of CRCs twice, and a trailer.

**Shards.** Let `shard` = ⌈`len` / 239⌉ rounded up to a multiple of 4,096,
and 4,096 at least. Data shard `i`, for `i` in 0..239, is the segment's bytes
from `i × shard`, `shard` of them, zeros past its end. Parity shard `j`, for
`j` in 0..`p`, is `Σ M[239 + j][i] · data[i]` over GF(2⁸), byte by byte,
where GF(2⁸) is of the polynomial `x⁸ + x⁴ + x³ + x² + 1` (`0x11D`), and
`M = V × T⁻¹`: `V` the `(239 + p) × 239` Vandermonde matrix
`V[r][c] = r^c` (`0^0 = 1`), `T` its top 239 rows. So `M`'s top rows are the
identity, as a systematic code's. This is the construction of
Backblaze's JavaReedSolomon and of the `reed-solomon-erasure` crate.

**Blocks.** The segment's bytes are its *data blocks*, 4,096 bytes from each
multiple of 4,096, the last perhaps shorter; the parity shards' bytes, in
order, are its *parity blocks*, 4,096 bytes each. A *row* is the block at
the same place in every shard: a data shard's block wholly past `len` is
zeros, and not stored.

**The table** is the CRC-32C of each block, big endian, the data blocks' in
order then the parity blocks'; a short last data block's CRC is of its bytes
alone. It is written twice, the second copy right after the first.

**The trailer**, 32 bytes, ends the file:

```
4   magic    "ORSP"
2   version  1
1   p
1   zero
8   len
8   shard
4   zero
4   CRC-32C of the 28 bytes before it
```

A block that fails both tables' CRCs is an erasure in its row, and a row
that has no more of them than `p` is rebuilt by the code.

## Appendix D: the range coder

`xa`, `vag` and `str` code a group with one adaptive binary range coder,
LZMA's, its probabilities each the mean of a fast and a slow estimate. This
appendix and the next three define what a group decodes to; an encoder is
free in its choices wherever the decoder is told them, and conforms when
its output decodes to the group. Integers below are two's complement; `>>`
of a signed integer is arithmetic, rounding towards minus infinity; `/`
rounds towards zero; `clamp(x, a, b)` is `min(max(x, a), b)`.

**A probability** is two 16-bit integers, `fast` and `slow`, both 32,768 at
first: `p = clamp((fast + slow) >> 1, 32, 65,504)` is the chance of a 0, in
65,536ths. Coding bit `b` with it updates it: for a 0, `fast += (65,535 −
fast) >> 4` and `slow += (65,535 − slow) >> 7`; for a 1, `fast −= fast >> 4`
and `slow −= slow >> 7`. Every probability of a model starts afresh with
each group.

**The decoder** has a 32-bit `range`, `0xFFFFFFFF`, and a 32-bit `code`,
the group's first 5 bytes, shifted in one at a time, `code = code << 8 |
byte`, in 32 bits; a byte past the stored bytes is 0. To decode a bit with
probability `p`: `bound = (range >> 16) × p`; if `code < bound`, the bit is
0 and `range = bound`; otherwise it is 1, `code −= bound` and `range −=
bound`. Then `p` is updated, and while `range < 2²⁴`, `range <<= 8` and
`code = code << 8 | next byte`.

**A tree** of `n` bits, an array of `2ⁿ` probabilities, codes a value of
`n` bits high bit first: `node = 1`; `n` times, `node = node × 2 + bit`,
the bit decoded with probability `node`; the value is `node − 2ⁿ`. A
*byte tree* is a tree of 8 bits.

**A number** of a 64-probability array `P`, a value `v` below 2¹⁶, is its
bit length `c` in unary, then its bits below its top one. The unary is, for
`i` = 0, 1, …, a bit of `P[i]`, 1 while `i < c`, ending at its first 0 or
after 16 ones. Then, for `c` above 1, `v`'s `c − 1` bits below its top one,
high bit first, each of `P[32 + c]`. So 0 is `0`, 1 is `1 0`, 5 is `1 1 1 0`
then `0 1`.

The ore-rs encoder is LZMA's: a 64-bit `low`, a cache byte and a count of
pending `FF` bytes, flushed with 5 shifts at the end.

## Appendix E: `xa`

A group is records of 2,328 bytes, a sector's 4-byte subheader then its
2,324 bytes of data, and whatever bytes follow the last whole record.

**The model**, afresh each group: 4 byte trees for the subheader's 4
bytes; 256 byte trees for a sound unit's parameter, by the channel's last;
a probability for the copies; a byte tree for raw bytes; 192 trees of 4
bits for the samples; a probability for the tail. And the channels, by key,
each made when first met: XA's last two samples `old` and `older`, 0;
`last_param`, 0; the predictor's 11 inputs and 11 weights, 0; and `error`,
512.

**The predictor.** Its inputs are the channel's last 8 samples, newest
first, then 3 of the other channel's. It predicts `predicted =
clamp((Σ inputᵢ × weightᵢ) >> 16, −65,536, 65,536)`, in 64 bits. Learning a
sample `s` it predicted: `energy = max(Σ inputᵢ², 2²⁰)`; `factor = ((6,554 ×
(s − predicted)) << 16) / energy`; each `weightᵢ = clamp(weightᵢ + (factor ×
inputᵢ) / 65,536, −2²⁰, 2²⁰)`; then its own 8 inputs shift down, the oldest
dropped, `s` the newest, and `older = old`, `old = s`. Its last 3 inputs
change only as set below.

**A record.** Its 4 subheader bytes, each with its byte tree. A record is
ADPCM when the subheader's third byte has bit `0x04` and its fourth has
neither bit of `0x30`; one that is not is its 2,324 bytes, each with the
raw byte tree. An ADPCM record is stereo when its fourth byte's low 2 bits
are 1; its channels' keys are `byte0 << 16 | byte1 << 8`, plus 1 for a
stereo record's odd sound units, its right channel.

The data is 18 sound groups of 128 bytes, then a tail of 20. A sound
group's bytes 4 to 11 are its 8 units' parameters, bytes 0 to 3 and 12 to
15 their copies, and bytes 16 to 127 its 28 words of 4 bytes, the samples:
unit `u`'s sample `j` the nibble of byte `16 + 4j + u / 2`, the low one for
an even `u`. For each sound group:

1. For each unit `u`, 0 to 7, its parameter, byte `4 + u`, with the
   parameter tree of its channel's `last_param`, which it then becomes.
2. A bit of the copies' probability: 1 when bytes 0-3 are bytes 4-7 and
   bytes 12-15 bytes 8-11, which they are set to; 0, then bytes 0-3 and
   12-15, each with the raw byte tree.
3. For each unit `u`, 0 to 7, its channel `ch`, its parameter's `shift`,
   its low 4 bits, taken as 9 above 12, and `filter`, bits 4-5; then for
   each sample `j`, 0 to 27:
   - for a right channel, its inputs 8 to 10 are `left[min(max(j + d − 1,
     0), 27)]` for `d` = 0, 1, 2;
   - `pred = (ch.old × K0[filter] + ch.older × K1[filter] + 32) >> 6`, with
     `K0 = [0, 60, 115, 98]` and `K1 = [0, 0, −52, −55]`;
   - `predicted` the channel's prediction, `expected = ((predicted − pred)
     << shift) >> 4`;
   - the nibble, with the sample tree `(clamp((expected + 64) >> 7, −16, 15)
     + 16) × 6 + min(ch.error >> 7, 5)`;
   - `t` the nibble sign-extended from 4 bits, the sample `s =
     clamp(((t << 12) >> shift) + pred, −32,768, 32,767)`;
   - `ch.error = (ch.error × 9 + min(|(t << 8) − expected|, 4,096)) / 10`;
   - the channel learns `s` (above); and `left[j] = s` for a mono record or
     an even unit.

After the 18 sound groups, a bit of the tail's probability: 1 when the 20
tail bytes are zeros; 0, then each with the raw byte tree.

The bytes after the last whole record are each of the raw byte tree.

## Appendix F: `vag`

A group is 16-byte SPU ADPCM blocks, each its parameter, its flags, then 28
samples of 4 bits, low nibble first, and `VAGp` headers among them.

**The model**, afresh each group: a probability for headers; 256 byte trees
for a block's parameter, by the last; 256 for its flags, by the last; a
byte tree for raw bytes; 192 trees of 4 bits for the samples. One channel
as `xa`'s, whose 3 inputs of the other channel stay 0; a last parameter and
last flags, 0.

From the group's start, `at`, while a block of 16 bytes is left:

1. If 48 bytes are left, a bit of the header probability: 1 is a header,
   48 bytes with the raw byte tree, its first 4 then set to `VAGp`; the
   channel, last parameter and last flags start again, and `at` moves 48.
2. Otherwise, the block: its parameter with the parameter tree of the last,
   its flags with the flags tree of the last, both then the last; `shift`
   the parameter's low 4 bits, taken as 9 above 12, `filter` its high 4,
   taken as 0 above 4. Its 28 samples are coded as `xa`'s, step 3, its
   nibble `j` that of byte `2 + j / 2`, the low one for an even `j`, with
   `K0 = [0, 60, 115, 98, 122]` and `K1 = [0, 0, −52, −55, −60]`, and no
   other channel. `at` moves 16.

The bytes after the last block are each of the raw byte tree.

## Appendix G: `str`

A group is STR video sectors' data, as a CD data track's video plane holds
them (§8.4): 2,048 bytes a Form 1 sector, 2,324 a Form 2 one. A frame's
sectors are gathered, its MDEC bitstream parsed into its codes, and the
codes coded in context of the frame before's.

### G.1 The bitstream

A frame's bitstream, after an 8-byte BS header, is 16-bit little-endian
words, each read high bit first. The BS header's version, its bytes 6-7, is
1 or 2, both read as v2, or 3. A frame of `m` macroblocks holds `6m`
blocks, each macroblock's Cr, Cb, Y1, Y2, Y3 and Y4; a block is a DC, then
AC codes, then the end of block, `10`:

- **v2's DC** is 10 bits, two's complement.
- **v3's DC** is MPEG-1's: a size class `k`, by its code, chroma's `00 01
  10 110 1110 11110 111110 1111110 11111110` or luma's `100 00 01 101 110
  1110 11110 111110 1111110` for classes 0 to 8, then `k` bits `v`, the
  difference `v` if its top bit is 1, `v − 2ᵏ + 1` if 0, 0 for class 0.
  The DC is the sum of the frame's differences so far of its kind, Cr's,
  Cb's or the four lumas', and 4 times it lies within −512 to 511.
- **An AC code** is MPEG-1 video's `dct_coeff_next` code of its run and
  level (ISO/IEC 11172-2 Annex B; MPEG-2's Table B.14), then a sign bit, 1
  negative; or the escape, `000001`, its run in 6 bits and its
  level in 10, two's complement. A block's codes reach no further than its
  64th coefficient: each moves `run + 1` from the DC.

A code is *escaped* when it is written as the escape though the table has
its run and level. Writing codes back: the BS header's 8 bytes; each code
as above, a v3 DC as its difference from its kind's last, of the class of
that difference's bit length, at most 8; then the frame's *tail*, the bits
after the codes to the frame's end; and the bits, high bit first, made
16-bit little-endian words again.

### G.2 The model

Afresh each group: a tree of 3 bits for what comes next; a 64-probability
number for a frame's sectors; *fields* for the sectors' headers of each
frame kind, 32, 8 and 32 bytes, and for the BS header, 8; a byte tree for
raw bytes; probabilities for the camera, whether a frame is parsed, its
padding, and its tail's zeros; a byte tree for the padding; 11 tail
probabilities; and for the codes, 4 *same* probabilities, 24 64-probability
numbers and 24 sign probabilities for DCs, 4,096 end-of-block probabilities,
128 numbers for runs, 2,048 numbers for levels, and a sign and an escape
probability.

*Fields* of `n` bytes code `n` bytes in place: for each position `i`, a bit
of its `same` probability, 1 when the byte is the last coded at `i`; 0, then
the byte with its byte tree. The last at each position starts 0.

`bucket(v)` is 0 for 0, 1 for 1, 2 for 2 and 3, and 3 above.

### G.3 A group

`last`, the frame before, starts with no blocks. From the group's start,
while 2,048 bytes are left, a value of the 3-bit tree says what comes next:

- **1, a standard frame**, of Form 1 sectors, 32-byte headers; **2, a Final
  Fantasy VIII frame**, `SMJ\1`, of Form 1 sectors, 8-byte headers; **3, a
  Final Fantasy IX frame**, of Form 2 sectors, 32-byte headers;
- **4, a Form 2 sector of no frame**, 2,324 bytes, and **any other value, a
  Form 1 sector of no frame**, 2,048: each byte with the raw byte tree.

A frame: its sectors' count, a number above 0, the sectors within the
group; each sector's header, in
order, with its kind's fields. A Final Fantasy IX frame's sectors are then
taken last first. The first sector taken gives the frame's size: for a
standard frame, `used`, its header's 32-bit little-endian word at 12, and
`m = ⌈w / 16⌉ × ⌈h / 16⌉`, `w` and `h` its 16-bit words at 16 and 18; a
Final Fantasy IX frame's `used` is 4 times its word at 12, its `m` as a
standard frame's; a Final Fantasy VIII frame's `used` is all of it, and its
`m` 280. The frame's payload is its sectors' bytes after their headers, in
the order taken; its first `used` bytes, at most all of them, are coded as
G.4 says, then the rest, its padding: a bit of the padding probability, 1
when it is one byte over and over, that byte with the padding tree, 0 when
there is none; 0, then each byte with the raw byte tree.

The bytes after the last item are each of the raw byte tree.

### G.4 A frame's bytes

1. A bit of the camera probability: 1 when the first 40 bytes are Final
   Fantasy VII's camera data, each then with the raw byte tree.
2. A bit of the parsed probability: 0, then the rest, the bitstream, each
   byte with the raw byte tree, and `last` stays as it was; 1, it is coded
   as its codes:
3. Its BS header, with the BS header's fields. The bitstream is at least 8
   bytes, of an even length, at least `3m` bytes, `m` above 0, its version
   known, or the group is corrupt.
4. Its `6m` blocks' codes (G.5), against `last`.
5. Its tail, of as many bits as the codes written back leave: its first 10
   bits, each with its tail probability `i`; then, if more are left, a bit
   of the tail's zeros probability: 1, they are zeros; 0, each with tail
   probability 10.
6. The codes and the tail, written back as G.1 says, are the bitstream;
   `last` is now this frame.

### G.5 A frame's blocks

`comparable` is whether `last` has as many blocks. `dc[3]`, the last DC of
each kind, Cr, Cb and luma, `class[3]` and `left` start 0. For each block
`b`: `luma` is 1 for Y1 to Y4, `kind` its DC's, `before` block `b` of
`last`, none if it has no such block.

1. If `comparable`, a bit of `same[luma × 2 + left]`, which `left` then is:
   1, the block is `before`, and `dc[kind]` its DC.
2. Otherwise, from `before`: `size = bucket(max(codes − 2, 0))`, its codes
   counted with its DC and end; `there[i]`, the magnitude of its AC level at
   position `i`, 0 to 63, positions counted from the DC, `run + 1` each, past
   63 at 63; and `later[i]`, whether `there` has a non-zero level at `i` or
   past it.
3. The DC: `ctx = kind × 8 + class[kind]`; a magnitude, the DC number
   `ctx`; for one above 0, a bit of the DC sign `ctx`, 1 negative; the DC
   is `dc[kind]` plus or minus it, which `dc[kind]` then is;
   `class[kind]` is the magnitude's bit length, at most 7.
4. Its codes, `position`, `coded` and `previous` starting 0:
   - The end, at position 63 or past without a bit; otherwise a bit of
     end-of-block `((((luma × 64 + position) × 4 + bucket(coded)) × 4 +
     size) × 2 + later[position + 1])`, 1 the end.
   - The run, the run number `(luma × 16 + min(position, 15)) × 4 +
     bucket(previous)`, at most `62 − position`; `position` moves `run + 1`.
   - The level's magnitude, the level number `((luma × 64 + position) × 4 +
     bucket(previous)) × 4 + bucket(there[position])`, at most 512; for one
     above 0, a bit of the sign probability, 1 negative.
   - Whether it is escaped: a bit of the escape probability when the table
     has its run and magnitude, escaped without a bit when it has not.
   - `coded` counts it, and `previous` is its magnitude.

## Appendix H: the Xbox filler generator

What an Xbox disc's layout tool before version 4831 fills unused space
with, as xboxdevwiki's XDVDFS page describes it: a 32-bit counter stepped
modulo the prime `p = 0xFFFFFFFB`. Later tools use RC4, which no record
regenerates.

**State.** Three 32-bit words, `a`, `b` and `c`, each big endian, in that
order. A tool seeded it from a 32-bit `seed` as `a = 0`, `b = B[seed & 7]`,
`c = seed`, then `a` = a step's value, where `B` is 0x52F690D5, 0x534D7DDE,
0x5B71A70F, 0x66793320, 0x9B7E5ED5, 0xA465265E, 0xA53F1D11, 0xB154430F.

**A step** sets `c = ((c + 1) · b) mod p`, computed in 64 bits, and its
value is `c ^ a`.

**Output.** Each step gives two bytes, bits 8 to 23 of its value, little
endian. The output from offset `o` skips the first `o` bytes.
