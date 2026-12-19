//! Shared writer for symbolic patch conversion and source matching.

use crate::delta::{COPY, FILL, LITERAL, MAGIC, MAX_EXTENTS, output_limit};
use crate::{Error, Extent, Layout, Result, Sources};
use sha1::{Digest, Sha1};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

// Map a target offset to the origin up to the next boundary. Literal bytes
// are available at that same offset in the reference decoder's output.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Origin {
    Source(u64),
    Literal,
    Fill(u8),
    // A one-byte overlapping copy. Read its value from the decoded target.
    Run,
}

impl Origin {
    fn advance(self, n: u64) -> Self {
        match self {
            Self::Source(at) => Self::Source(at + n),
            other => other,
        }
    }
}

#[derive(Default)]
pub(crate) struct Plan {
    spans: BTreeMap<u64, Origin>,
    end: u64,
}

impl Plan {
    fn at(&self, at: u64) -> Origin {
        let (&start, &origin) = self.spans.range(..=at).next_back().expect("covered target");
        origin.advance(at - start)
    }

    pub(crate) fn write(&mut self, at: u64, len: u64, origin: Origin) {
        if len == 0 {
            return;
        }
        let end = at + len;
        if at < self.end {
            // IPS records can overlap or arrive out of order. Keep the
            // untouched suffix, advancing a split source range with it.
            if end < self.end {
                self.spans.insert(end, self.at(end));
            }
            while let Some((&start, _)) = self.spans.range(at..end).next() {
                self.spans.remove(&start);
            }
        }
        if self.spans.len() >= MAX_EXTENTS {
            // Keep a pathological instruction stream bounded.
            self.spans.clear();
            self.spans.insert(0, Origin::Literal);
        } else if at == 0 || origin == Origin::Run || self.at(at) != origin {
            self.spans.insert(at, origin);
        }
        self.end = self.end.max(end);
    }

    #[cfg(feature = "convert")]
    pub(crate) fn copy(&mut self, at: u64, from: u64, len: u64) {
        // Copies into the growing target repeat the available prefix.
        // Look up each span, not each byte. Do not explode a short period
        // into thousands of references.
        let period = at - from;
        if period == 1 && len > 1 {
            self.write(at, len, Origin::Run);
            return;
        }
        if len / period > 256 {
            self.write(at, len, Origin::Literal);
            return;
        }
        let mut done = 0;
        for _ in 0..256 {
            if done == len {
                return;
            }
            let pos = from + done % period;
            let next = self.spans.range(pos + 1..at).next().map_or(at, |(&k, _)| k);
            let take = (next - pos).min(len - done);
            let origin = self.at(pos);
            self.write(at + done, take, origin);
            done += take;
        }
        if done < len {
            self.write(at, len, Origin::Literal);
        }
    }

    fn encode(&self, w: &mut impl Write, target: &mut File) -> Result<()> {
        let mut spans = self.spans.iter().peekable();
        while let Some((&at, &origin)) = spans.next() {
            let end = spans.peek().map_or(self.end, |&(&k, _)| k);
            let len = end - at;
            let tag = match origin {
                Origin::Source(_) => COPY,
                Origin::Literal => LITERAL,
                Origin::Fill(_) | Origin::Run => FILL,
            };
            w.write_all(&[tag])?;
            w.write_all(&len.to_le_bytes())?;
            match origin {
                Origin::Source(offset) => w.write_all(&offset.to_le_bytes())?,
                Origin::Fill(byte) => w.write_all(&[byte])?,
                Origin::Literal | Origin::Run => {
                    target.seek(SeekFrom::Start(at))?;
                    let n = if origin == Origin::Run { 1 } else { len };
                    std::io::copy(&mut target.take(n), w)?;
                }
            }
        }
        Ok(())
    }
}

fn identity(w: &mut impl Write, file: &mut File) -> Result<()> {
    file.rewind()?;
    let mut sha = Sha1::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        sha.update(&buf[..n]);
    }
    w.write_all(&file.metadata()?.len().to_le_bytes())?;
    w.write_all(&sha.finalize())?;
    Ok(())
}

pub(crate) fn finish(plan: Plan, mut input: File, mut target: File, output: &Path) -> Result<()> {
    let len = input.metadata()?.len();
    let part = crate::layout::part_path(output);
    let mut w = BufWriter::new(File::create_new(&part)?);
    let result = (|| {
        w.write_all(MAGIC)?;
        identity(&mut w, &mut input)?;
        identity(&mut w, &mut target)?;
        plan.encode(&mut w, &mut target)?;
        w.into_inner().map_err(|e| e.into_error())?.sync_all()?;

        let part = part.canonicalize()?;
        let name = part
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| Error::Recipe("non-UTF-8 delta name".into()))?;
        let mut sources = Sources {
            inputs: vec![Box::new(input)],
            payload: part.parent().map(Path::to_owned),
        };
        let base = Layout {
            extents: vec![Extent::Input {
                input: 0,
                offset: 0,
                len,
            }],
        };
        target.rewind()?;
        let mut target = BufReader::new(target);
        let mut buf = Vec::new();
        super::apply_checked(&mut sources, &base, name, &mut |_| {}, |bytes| {
            buf.resize(bytes.len(), 0);
            target.read_exact(&mut buf)?;
            if buf != bytes {
                return Err(Error::Corrupt("delta differs from target".into()));
            }
            Ok(())
        })?;
        std::fs::rename(&part, output)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

const WINDOW: usize = 32;
const BASE: u64 = 257;
const BLOCK: usize = 1 << 20;

fn fingerprint(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(0u64, |h, &b| h.wrapping_mul(BASE).wrapping_add(b.into()))
}

/// Generate a verified delta directly from two files. Sample the source
/// at aligned offsets and roll a window over every unmatched target byte
/// so an insertion need not align with a sample. Progress counts the bytes
/// of both files once. Memory use is bounded independently of their size.
pub fn generate(
    source: &Path,
    target: &Path,
    output: &Path,
    progress: &mut dyn FnMut(u64),
) -> Result<()> {
    let mut source = File::open(source)?;
    let mut target = File::open(target)?;
    let size = source.metadata()?.len();
    let mut left = target.metadata()?.len();
    if left > output_limit(size) {
        return Err(super::corrupt("target exceeds expansion limit"));
    }
    let stride = size
        .div_ceil(1 << 20)
        .max(WINDOW as u64)
        .next_power_of_two();
    let mut samples = std::collections::HashMap::new();
    let mut buf = vec![0; BLOCK];
    let mut offset = 0;
    while offset < size {
        let n = (size - offset).min(BLOCK as u64) as usize;
        source.read_exact(&mut buf[..n])?;
        if offset.is_multiple_of(stride) {
            for (i, sample) in buf[..n]
                .chunks(stride.min(BLOCK as u64) as usize)
                .enumerate()
            {
                if sample.len() >= WINDOW {
                    samples
                        .entry(fingerprint(&sample[..WINDOW]))
                        .or_insert(offset + i as u64 * stride);
                }
            }
        }
        offset += n as u64;
        progress(n as u64);
    }

    let mut plan = Plan::default();
    let mut compare = vec![0; 65536];
    let factor = BASE.wrapping_pow(WINDOW as u32);
    while left != 0 {
        let n = left.min(BLOCK as u64) as usize;
        target.read_exact(&mut buf[..n])?;
        let mut start = 0;
        let mut i = 0;
        let mut hash = 0u64;
        while i + WINDOW <= n {
            let window = &buf[i..i + WINDOW];
            hash = if i == start {
                fingerprint(window)
            } else {
                hash.wrapping_mul(BASE)
                    .wrapping_add(window[WINDOW - 1].into())
                    .wrapping_sub(factor.wrapping_mul(buf[i - 1].into()))
            };
            let (origin, len) = if window.iter().all(|&b| b == window[0]) {
                let len = buf[i..n].iter().take_while(|&&b| b == window[0]).count();
                (Origin::Fill(window[0]), len)
            } else if let Some(&offset) = samples.get(&hash) {
                // A hash hit is only a candidate, including on collisions.
                let count = (size - offset).min((n - i).min(compare.len()) as u64) as usize;
                source.seek(SeekFrom::Start(offset))?;
                source.read_exact(&mut compare[..count])?;
                let len = compare[..count]
                    .iter()
                    .zip(&buf[i..n])
                    .take_while(|(a, b)| a == b)
                    .count();
                (Origin::Source(offset), len)
            } else {
                i += 1;
                continue;
            };
            if len < WINDOW {
                i += 1;
                continue;
            }
            plan.write(plan.end, (i - start) as u64, Origin::Literal);
            plan.write(plan.end, len as u64, origin);
            i += len;
            start = i;
        }
        plan.write(plan.end, (n - start) as u64, Origin::Literal);
        left -= n as u64;
        progress(n as u64);
    }
    finish(plan, source, target, output)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `plan` written as a delta of `target` against `source`, checked
    /// against it, and its bytes.
    fn delta(plan: Plan, source: &[u8], target: &[u8]) -> Vec<u8> {
        let dir = tempfile::tempdir().unwrap();
        let (s, t, out) = (
            dir.path().join("s"),
            dir.path().join("t"),
            dir.path().join("d"),
        );
        std::fs::write(&s, source).unwrap();
        std::fs::write(&t, target).unwrap();
        let (s, t) = (File::open(s).unwrap(), File::open(t).unwrap());
        finish(plan, s, t, &out).unwrap();
        std::fs::read(out).unwrap()
    }

    #[test]
    fn past_the_extent_bound_a_plan_falls_back_to_literals() {
        // a fill per byte, alternating, so that no two spans join
        let len = MAX_EXTENTS + 10;
        let target: Vec<u8> = (0..len).map(|i| (i % 2) as u8).collect();
        let mut plan = Plan::default();
        for (i, &byte) in target.iter().enumerate() {
            plan.write(i as u64, 1, Origin::Fill(byte));
        }
        assert!(plan.spans.len() < 16);
        assert_eq!(plan.spans.first_key_value(), Some((&0, &Origin::Literal)));
        // still the target, now about its size
        let bytes = delta(plan, b"", &target);
        assert!(bytes.len() < len + 1024);
    }

    #[test]
    fn generating_from_or_to_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let (empty, data) = (dir.path().join("empty"), dir.path().join("data"));
        std::fs::write(&empty, b"").unwrap();
        std::fs::write(&data, vec![7u8; 100]).unwrap();
        for (source, target) in [(&empty, &data), (&data, &empty), (&empty, &empty)] {
            let out = dir.path().join("out");
            let _ = std::fs::remove_file(&out);
            generate(source, target, &out, &mut |_| {}).unwrap();
            // a 64-byte header, then for a target one fill record of 10
            let len = std::fs::read(&out).unwrap().len();
            let want = if target == &data { 64 + 10 } else { 64 };
            assert_eq!(len, want, "{source:?} -> {target:?}");
        }
    }

    #[test]
    fn a_target_past_the_expansion_limit_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let (source, target) = (dir.path().join("s"), dir.path().join("t"));
        std::fs::write(&source, b"").unwrap();
        // sparse: past the limit without writing it
        File::create(&target)
            .unwrap()
            .set_len(output_limit(0) + 1)
            .unwrap();
        let out = dir.path().join("out");
        assert!(generate(&source, &target, &out, &mut |_| {}).is_err());
        assert!(!out.exists());
    }
}
