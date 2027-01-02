# Stream compression groups and sparse reads

For [#764](https://github.com/alucryd/oxyromon/issues/764), **keep the 1 MiB
stream default**. A 256 KiB group is worth testing for a local, seek-heavy
player. Before exposing another writer setting, replay traces from actual
emulators and measure more than one network latency. A boot model with
sparse assets favors small groups, while a scan of the same image over a
high-latency source favors large ones.

## Measurements

Times in ms for the standalone noise case with a 32 MiB cache and
four-group read-ahead. Each column gives local time followed by time
with a 250 µs delay per source request.

| Trace | 256 KiB | 512 KiB | 1 MiB |
| --- | ---: | ---: | ---: |
| Sequential | 29.4 / 110.2 | 29.0 / 67.7 | 30.8 / 50.1 |
| Random | 52.8 / 230.1 | 79.3 / 255.9 | 140.6 / 306.8 |
| Local | 3.9 / 9.0 | 4.3 / 7.5 | 5.1 / 6.5 |
| Boot model | 15.7 / 51.8 | 25.2 / 53.8 | 35.0 / 61.1 |
| Seek model | 14.5 / 40.4 | 18.1 / 37.1 | 24.1 / 37.9 |

The random trace requested 4 MiB. Smaller groups reduce work per miss,
even with a few more misses. Disabling read-ahead gave the same source
byte counts. At 8 MiB of cache the difference widened to 54 vs 217 ms
for the smallest and largest groups. The larger groups work well for
the localized trace because just five source requests warm its working
set. At 256 KiB it takes 17 requests.

| Random, local | Source MiB | Decodes | Process CPU ms | p50 / p95 / p99 µs | Peak MiB |
| --- | ---: | ---: | ---: | ---: | ---: |
| 256 KiB | 132.0 | 548 | 52.5 | 45 / 162 / 245 | 104.1 |
| 512 KiB | 263.5 | 539 | 78.7 | 79 / 259 / 424 | 107.7 |
| 1 MiB | 521.3 | 530 | 139.5 | 127 / 479 / 722 | 111.3 |

For a sequential read, 256 KiB groups took 266 source requests against
65 at 1 MiB. Throughput on the delayed source fell from about 1,277
to 581 MiB/s. The same trade-off appeared on the thin noise image.
Shrinking the groups cut local random time from 155 to 59 ms but
increased delayed sequential time from 53 to 116 ms. Storage cost was
small on noise. The standalone object grew by 6,471 bytes and the
first thin object plus its store by 12,723 bytes. The second thin copy
added 19,378 bytes at every setting.

The mixed standalone image showed the same direction. At 256 KiB vs
1 MiB, local random reads took 45 vs 106 ms and delayed scans took
123 vs 53 ms. The smaller groups added 7,341 stored bytes to the
standalone image and 13,585 to the first thin image with its store.
The second thin copy added 19,691 bytes at every setting.

## Workload and reproduction

Run on Linux with Python 3, Cargo, GNU time and space for about 2 GiB of
temporary images and build output. `TMPDIR` chooses the filesystem.
The benchmark copies ore-rs into a temporary directory, changes the stream
group target only in that copy, and uses the checkout's test-support crate.

```sh
python3 crates/ore-rs/bench/stream-groups/run.py > /tmp/stream-groups.csv
```

[Results](results.csv) are from `773348d6`, Linux, a Ryzen 7 7840HS,
tmpfs and a release build. All three group sizes share a filesystem,
the same data, stream Zstandard settings and chunk boundaries. Two
synthetic Switch NSPs have a 64 MiB RomFS payload. Noise uses the
empty BLAKE3 XOF. Mixed keeps 4 KiB of noise at the start of each
16 KiB block and fills the rest with zeros. Both have ordinary stored
tables to isolate group size from hash regeneration. Each variant is
written standalone and into a fresh store. A second identical thin
object measures reuse.

The harness checks the entire reconstructed image and compares every
returned slice with its original bytes. Every trace opens a new reader
with the default group setting restored. Each row reports the median of
three fresh processes per setting with shuffled group sizes. The default
cache holds 32 MiB of decoded data per cache and read-ahead uses four
groups. Thin readers have separate object and store caches. Controls use
8 MiB, disable read-ahead, or sleep 250 µs per source read. This last case
models request latency alone. Network bandwidth, queuing and actual
device caching are outside the experiment.

| Trace | Requests |
| --- | --- |
| Sequential | The full image in 64 KiB reads |
| Random | 1,024 seeded aligned 4 KiB reads across the image |
| Local | 1,024 seeded aligned 4 KiB reads within 4 MiB |
| Boot model | The first 2 MiB in 64 KiB reads, then 128 scattered 16 KiB assets |
| Seek model | 64 scattered bursts of four consecutive 64 KiB reads |

Wall and process CPU time cover the loop including byte comparisons,
excluding open and trace generation. Throughput divides requested bytes
by wall time. Request percentiles cover individual reader calls and use
nearest rank. Source counters count completed reads after open, including
prefetch completed by the end of the trace. In-flight work can vary
between runs. Peak RSS includes the original image used for validation.
Storage includes the first object and its store files where applicable.
Duplicate bytes are additional storage for the second object, zero for
standalone cases where this experiment is skipped.

## Compatibility

The profile field is informational (§3). The reader uses each stored
group's actual length and codec, bounded by the 16 MiB limit in §13.
All variants passed byte comparisons without changing reader behavior.
Group boundaries can change compression, record locations, parity and
the exact bytes of a regenerated vector. Changing a default would need
a compatibility and reproducibility check against published vectors and
existing stores. Reusing an identical object in one store does not
estimate reuse across a collection with different revisions.
