//! FLUX version 1. A delta names its source and target by size and SHA-1.
//! Its copies are sliced out of the source layout, so even a chain of
//! patches still points at the original inputs and payloads.

pub(crate) mod encode;
pub use encode::generate;

use crate::{Error, Extent, Layout, Op, Recipe, Result, Sources};
use sha1::{Digest, Sha1};
use std::io::{self, BufReader, Read, Seek, SeekFrom};

/// File extension for a FLUX delta, without the leading dot.
pub const EXTENSION: &str = "flux";

pub(crate) const MAGIC: &[u8; 8] = b"FLUX\x01\0\0\0";
pub(crate) const COPY: u8 = 0;
pub(crate) const LITERAL: u8 = 1;
pub(crate) const FILL: u8 = 2;
pub(crate) const MAX_EXTENTS: usize = 1 << 20;

/// Same expansion budget as importing a patch.
pub fn output_limit(source: u64) -> u64 {
    source.saturating_mul(4).saturating_add(256 << 20)
}

fn corrupt(what: &str) -> Error {
    Error::Corrupt(format!("delta: {what}"))
}

fn bytes<const N: usize>(reader: &mut impl Read) -> Result<[u8; N]> {
    let mut buf = [0; N];
    reader.read_exact(&mut buf).map_err(|e| match e.kind() {
        io::ErrorKind::UnexpectedEof => corrupt("truncated"),
        _ => e.into(),
    })?;
    Ok(buf)
}

pub(crate) fn hash(
    sources: &mut Sources,
    layout: &Layout,
    progress: &mut dyn FnMut(u64),
) -> Result<[u8; 20]> {
    let mut hash = Sha1::new();
    sources.stream(&layout.extents, |chunk| {
        hash.update(chunk);
        progress(chunk.len() as u64);
        Ok(())
    })?;
    Ok(hash.finalize().into())
}

/// Index by exclusive end for random source copies, including those
/// crossing a previous delta's extent boundaries.
pub(crate) struct Index<'a> {
    layout: &'a Layout,
    ends: Vec<u64>,
}

impl<'a> Index<'a> {
    pub(crate) fn new(layout: &'a Layout) -> Self {
        let mut end = 0;
        let ends = layout
            .extents
            .iter()
            .map(|e| {
                end += e.len();
                end
            })
            .collect();
        Self { layout, ends }
    }

    pub(crate) fn copy(&self, out: &mut Layout, mut at: u64, len: u64) -> Result<()> {
        let end = at
            .checked_add(len)
            .filter(|end| *end <= self.ends.last().copied().unwrap_or(0))
            .ok_or_else(|| corrupt("copy past source"))?;
        let mut i = self.ends.partition_point(|&e| e <= at);
        while at < end {
            if out.extents.len() >= MAX_EXTENTS {
                return Err(corrupt("too many extents"));
            }
            let e = &self.layout.extents[i];
            let skip = at - (self.ends[i] - e.len());
            let len = end.min(self.ends[i]) - at;
            out.push(match e {
                Extent::Input { input, offset, .. } => Extent::Input {
                    input: *input,
                    offset: offset + skip,
                    len,
                },
                Extent::Payload { file, offset, .. } => Extent::Payload {
                    file: file.clone(),
                    offset: offset + skip,
                    len,
                },
                Extent::Fill { byte, .. } => Extent::Fill { byte: *byte, len },
                Extent::Bytes(b) => Extent::Bytes(b[skip as usize..(skip + len) as usize].to_vec()),
            });
            at += len;
            i += 1;
        }
        Ok(())
    }
}

/// Apply a payload delta to a layout. Literal data stays in the delta
/// file. Both identities are checked before the result is returned.
pub fn apply(
    sources: &mut Sources,
    source: &Layout,
    file: &str,
    progress: &mut dyn FnMut(u64),
) -> Result<Layout> {
    apply_checked(sources, source, file, progress, |_| Ok(()))
}

fn apply_checked(
    sources: &mut Sources,
    source: &Layout,
    file: &str,
    progress: &mut dyn FnMut(u64),
    mut check: impl FnMut(&[u8]) -> Result<()>,
) -> Result<Layout> {
    let payload = sources.payload_file(file)?;
    let size = payload.metadata()?.len();
    let mut r = BufReader::new(payload);
    if &bytes::<8>(&mut r)? != MAGIC {
        return Err(corrupt("expected FLUX version 1"));
    }
    let source_len = u64::from_le_bytes(bytes(&mut r)?);
    let source_sha = bytes::<20>(&mut r)?;
    let target_len = u64::from_le_bytes(bytes(&mut r)?);
    let target_sha = bytes::<20>(&mut r)?;
    if source_len != source.len() || hash(sources, source, progress)? != source_sha {
        return Err(Error::WrongSource(format!(
            "delta {file:?} needs a different source"
        )));
    }
    if target_len > output_limit(source_len) {
        return Err(corrupt("target exceeds expansion limit"));
    }
    let index = Index::new(source);
    let mut target = Layout::default();
    let mut left = target_len;
    let mut records = 0;
    while left != 0 {
        records += 1;
        if records > MAX_EXTENTS || target.extents.len() >= MAX_EXTENTS {
            return Err(corrupt("too many extents"));
        }
        let [tag] = bytes(&mut r)?;
        let len = u64::from_le_bytes(bytes(&mut r)?);
        if len == 0 || len > left {
            return Err(corrupt("invalid extent length"));
        }
        match tag {
            COPY => index.copy(&mut target, u64::from_le_bytes(bytes(&mut r)?), len)?,
            LITERAL => {
                let offset = r.stream_position()?;
                if len > size.saturating_sub(offset) {
                    return Err(corrupt("truncated literal"));
                }
                r.seek(SeekFrom::Start(offset + len))?;
                target.push(Extent::Payload {
                    file: file.into(),
                    offset,
                    len,
                });
            }
            FILL => target.push(Extent::Fill {
                byte: bytes::<1>(&mut r)?[0],
                len,
            }),
            _ => return Err(corrupt("unknown extent")),
        }
        left -= len;
    }
    if r.stream_position()? != size {
        return Err(corrupt("trailing bytes"));
    }
    let mut sha = Sha1::new();
    sources.stream(&target.extents, |chunk| {
        check(chunk)?;
        sha.update(chunk);
        progress(chunk.len() as u64);
        Ok(())
    })?;
    if <[u8; 20]>::from(sha.finalize()) != target_sha {
        return Err(corrupt("target SHA-1 mismatch"));
    }
    Ok(target)
}

/// A patched image as the builder's seekable input zero. Read only the
/// ranges it requests, without staging an intermediate card.
struct Image<'a> {
    index: &'a Index<'a>,
    sources: Sources<'a>,
    at: u64,
    len: u64,
}

impl Seek for Image<'_> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.at = match pos {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(n) => self.at.checked_add_signed(n),
            SeekFrom::End(n) => self.len.checked_add_signed(n),
        }
        .ok_or_else(|| io::Error::other("invalid image seek"))?;
        Ok(self.at)
    }
}

impl Read for Image<'_> {
    fn read(&mut self, mut buf: &mut [u8]) -> io::Result<usize> {
        let len = self.len.saturating_sub(self.at).min(buf.len() as u64);
        if len == 0 {
            return Ok(0);
        }
        let mut part = Layout::default();
        self.index
            .copy(&mut part, self.at, len)
            .map_err(io::Error::other)?;
        self.sources
            .stream(&part.extents, |b| {
                let (dest, tail) = std::mem::take(&mut buf).split_at_mut(b.len());
                dest.copy_from_slice(b);
                buf = tail;
                Ok(())
            })
            .map_err(io::Error::other)?;
        self.at += len;
        Ok(len as usize)
    }
}

pub(crate) fn image(
    recipe: &Recipe,
    sources: &mut Sources,
    lens: &[u64],
    progress: &mut dyn FnMut(u64),
) -> Result<Layout> {
    let mut base = Layout::default();
    base.push(Extent::Input {
        input: 0,
        offset: 0,
        len: lens[0],
    });
    for op in &recipe.ops {
        if let Op::Image { file } = op {
            base = apply(sources, &base, file, progress)?;
        }
    }
    Ok(base)
}

pub(crate) fn build(
    recipe: &Recipe,
    sources: &mut Sources,
    lens: &[u64],
    progress: &mut dyn FnMut(u64),
    build: crate::Build,
    context: &mut crate::Context,
) -> Result<Layout> {
    let base = image(recipe, sources, lens, progress)?;
    let index = Index::new(&base);
    let mut lens = lens.to_vec();
    lens[0] = base.len();
    let (first, rest) = sources
        .inputs
        .split_first_mut()
        .ok_or_else(|| corrupt("missing input"))?;
    let image = Image {
        index: &index,
        sources: Sources {
            inputs: vec![Box::new(first)],
            payload: sources.payload.clone(),
        },
        at: 0,
        len: lens[0],
    };
    let mut view = Sources {
        inputs: vec![Box::new(image)],
        payload: sources.payload.clone(),
    };
    for input in rest {
        view.inputs.push(Box::new(input));
    }
    let built = build(recipe, &mut view, &lens, progress, context)?;
    let mut out = Layout::default();
    for e in built.extents {
        match e {
            Extent::Input {
                input: 0,
                offset,
                len,
            } => index.copy(&mut out, offset, len)?,
            e => out.push(e),
        }
    }
    Ok(out)
}
