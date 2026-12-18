# FLUX version 1

A FLUX delta (`.flux`) describes a target as a sequence of ranges of one source, literal
bytes and repeated bytes. The same format patches a single file or a whole
image. All integers are unsigned and little-endian. Offsets and lengths
count bytes from zero. SHA-1 values are the raw 20 bytes of the digest.

## Header

| Offset | Bytes | Field |
| ---: | ---: | --- |
| 0 | 4 | ASCII `FLUX` |
| 4 | 1 | Version, 1 |
| 5 | 3 | Reserved, all zero |
| 8 | 8 | Source size |
| 16 | 20 | Source SHA-1 |
| 36 | 8 | Target size |
| 44 | 20 | Target SHA-1 |

## Extents

Starting at byte 64, append each extent to the target in order. Each has
a one-byte tag, an eight-byte length and the following data.

| Tag | Data | Append |
| ---: | --- | --- |
| 0 | Eight-byte source offset | The given length starting at that offset in the source |
| 1 | As many literal bytes as the length | The bytes as stored, without compression |
| 2 | One byte | The byte repeated for the given length |

Lengths must be positive. Reject unknown tags, copies that exceed the source,
truncated records, output past the declared size and any trailing bytes.
An empty target has just the header. Check both sizes and hashes. A copy
always addresses the source of this delta, even when that source is the
result of applying another delta.

The current reader limits a target to four times the source size plus
256 MiB and accepts at most 1,048,576 records and 1,048,576 resulting extents.
The writer checks the result byte for byte against the decoded patch or the
target passed to `alloy::delta::generate` before installing the file.
