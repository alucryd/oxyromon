//! Wii v1 edits the DATA partition of a hashed Wii ISO. Leave the ticket,
//! TMD, other partitions and all untouched groups exactly as supplied.

use std::collections::BTreeSet;
use std::io::{self, Read, Seek, SeekFrom, Write};

use sha1::{Digest, Sha1};

use crate::fst;
use crate::gcwii::disc::{PARTITION_H3_SIZE, WII_MAGIC};
use crate::gcwii::wii::*;
use crate::layout::ReadSeek;
use crate::{Context, Error, Extent, Image, Layout, Recipe, Result, Sources, WithTrees};

pub const VERSION: u32 = 1;

fn corrupt(message: &str) -> Error {
    Error::Corrupt(format!("Wii partition: {message}"))
}

fn word(bytes: &[u8], at: usize) -> u64 {
    u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()) as u64
}

struct Partition {
    h3: u64,
    data: u64,
    len: u64,
    key: Option<[u8; 16]>,
}

fn partition(
    sources: &mut Sources,
    input: usize,
    len: u64,
    keys: &[[u8; 16]],
) -> Result<Partition> {
    let mut disc = [0; 0x62];
    sources.read_input(input, 0, &mut disc)?;
    if word(&disc, 0x18) != WII_MAGIC as u64 {
        return Err(Error::BadMagic {
            expected: "Wii disc".into(),
            found: format!("{:08x}", word(&disc, 0x18)),
        });
    }
    if disc[0x60] != 0 {
        return Err(Error::Unsupported(
            "Wii disc without partition hashes".into(),
        ));
    }
    let mut tables = [0; 32];
    sources.read_input(input, 0x40000, &mut tables)?;
    let mut offsets = BTreeSet::new();
    let mut game = None;
    for table in tables.as_chunks::<8>().0 {
        let count = word(table, 0);
        if count == 0 {
            continue;
        }
        let start = 4 * word(table, 4);
        if count > 256 || start < 0x40020 || start + count * 8 > len.min(0x50000) {
            return Err(corrupt("invalid partition table"));
        }
        let mut entries = vec![0; count as usize * 8];
        sources.read_input(input, start, &mut entries)?;
        for entry in entries.as_chunks::<8>().0 {
            let at = 4 * word(entry, 0);
            if at < 0x50000 || at + 0x2c0 > len || !offsets.insert(at) {
                return Err(corrupt("invalid partition offset"));
            }
            if word(entry, 4) == 0 && game.replace(at).is_some() {
                return Err(Error::Unsupported("multiple Wii DATA partitions".into()));
            }
        }
    }
    let start = game.ok_or_else(|| corrupt("missing DATA partition"))?;
    let limit = offsets.range(start + 1..).next().copied().unwrap_or(len);
    let mut header = [0; 0x2c0];
    sources.read_input(input, start, &mut header)?;
    let h3 = start + 4 * word(&header, 0x2b4);
    let data = start + 4 * word(&header, 0x2b8);
    let size = 4 * word(&header, 0x2bc);
    if h3 < start + 0x2c0
        || h3 + PARTITION_H3_SIZE > data
        || data + size > limit
        || size == 0
        || !size.is_multiple_of(BLOCK_TOTAL_SIZE)
        || size.div_ceil(GROUP_TOTAL_SIZE) * DIGEST_SIZE as u64 > PARTITION_H3_SIZE
    {
        return Err(corrupt("invalid H3 or data range"));
    }
    for at in [0x2a4, 0x2ac] {
        let offset = start + 4 * word(&header, at + 4);
        let end = offset + word(&header, at);
        if end > data || (offset < h3 + PARTITION_H3_SIZE && end > h3) {
            return Err(corrupt("invalid TMD or certificate range"));
        }
    }
    let key = if disc[0x61] == 0 {
        let mut first = vec![0; BLOCK_TOTAL_SIZE as usize];
        sources.read_input(input, data, &mut first)?;
        Some(
            keys.iter()
                .map(|key| title_key(&header, key))
                .find(|key| key_fits(key, &first))
                .ok_or_else(|| {
                    Error::WrongSource(format!("no matching Wii common key for input {input}"))
                })?,
        )
    } else {
        None
    };
    Ok(Partition {
        h3,
        data,
        len: size / BLOCK_TOTAL_SIZE * BLOCK_DATA_SIZE,
        key,
    })
}

/// Seekable logical partition, skipping the hash header of each block.
struct View<'a> {
    raw: &'a mut dyn ReadSeek,
    partition: &'a Partition,
    pos: u64,
}

impl Seek for View<'_> {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        self.pos = match from {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
            SeekFrom::End(n) => self.partition.len.checked_add_signed(n),
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}

impl Read for View<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.pos >= self.partition.len || buf.is_empty() {
            return Ok(0);
        }
        let index = self.pos / BLOCK_DATA_SIZE;
        let within = (self.pos % BLOCK_DATA_SIZE) as usize;
        let n = buf.len().min(BLOCK_DATA_SIZE as usize - within);
        let offset = self.partition.data + index * BLOCK_TOTAL_SIZE;
        match &self.partition.key {
            Some(key) => {
                self.raw.seek(SeekFrom::Start(offset))?;
                let mut block = [0; BLOCK_TOTAL_SIZE as usize];
                self.raw.read_exact(&mut block)?;
                let mut plain = [0; BLOCK_DATA_SIZE as usize];
                decrypt_data(key, &block, &mut plain);
                buf[..n].copy_from_slice(&plain[within..within + n]);
            }
            None => {
                self.raw
                    .seek(SeekFrom::Start(offset + BLOCK_HEADER_SIZE + within as u64))?;
                self.raw.read_exact(&mut buf[..n])?;
            }
        }
        self.pos += n as u64;
        Ok(n)
    }
}

/// A rebuilt boot header and FST can be identical. In particular do not
/// normalise an untouched group's hash exceptions on a no-op rebuild.
fn modified(plan: &Layout, views: &mut Sources) -> Result<BTreeSet<u64>> {
    let mut groups = BTreeSet::new();
    let mut pos = 0;
    for extent in &plan.extents {
        let end = pos + extent.len();
        let same = match extent {
            Extent::Input {
                input: 0, offset, ..
            } => *offset == pos,
            Extent::Bytes(bytes) => {
                let mut original = vec![0; bytes.len()];
                views.read_input(0, pos, &mut original)?;
                original == *bytes
            }
            _ => false,
        };
        if !same {
            groups.extend(pos / GROUP_DATA_SIZE..end.div_ceil(GROUP_DATA_SIZE));
        }
        pos = end;
    }
    Ok(groups)
}

fn partitions(sources: &mut Sources, lens: &[u64], keys: &[[u8; 16]]) -> Result<Vec<Partition>> {
    (lens.iter().enumerate())
        .map(|(i, &len)| partition(sources, i, len, keys))
        .collect()
}

/// `sources` as their DATA partitions' logical data.
fn views<'a>(sources: &'a mut Sources<'_>, partitions: &'a [Partition]) -> Sources<'a> {
    let mut views = Sources {
        inputs: Vec::new(),
        payload: sources.payload.clone(),
    };
    for (raw, partition) in sources.inputs.iter_mut().zip(partitions) {
        views.inputs.push(Box::new(View {
            raw: raw.as_mut(),
            partition,
            pos: 0,
        }));
    }
    views
}

/// `with` each input's files, and the sources their offsets are in.
pub(crate) fn trees(
    sources: &mut Sources,
    lens: &[u64],
    keys: &[[u8; 16]],
    with: &mut WithTrees,
) -> Result<()> {
    let partitions = partitions(sources, lens, keys)?;
    let lengths: Vec<_> = partitions.iter().map(|p| p.len).collect();
    let mut views = views(sources, &partitions);
    let trees = fst::trees(&mut views, &lengths, fst::Format::Wii)?;
    with(&trees, &mut views)
}

pub(crate) fn layout(
    recipe: &Recipe,
    sources: &mut Sources,
    lens: &[u64],
    progress: &mut dyn FnMut(u64),
    context: &mut Context,
) -> Result<Layout> {
    let partitions = partitions(sources, lens, context.options.wii_keys)?;
    let base = &partitions[0];
    let lengths: Vec<_> = partitions.iter().map(|p| p.len).collect();
    let mut views = views(sources, &partitions);
    let plan = fst::layout(recipe, &mut views, &lengths, progress, fst::Format::Wii)?;
    let groups = modified(&plan, &mut views)?;
    let mut image = Image::new(&plan, views);
    let raw = |offset, len| Extent::Input {
        input: 0,
        offset,
        len,
    };
    let mut header = Layout::default();
    let mut body = Layout::default();
    let mut cursor = 0;
    let mut at = base.data;
    let mut written = 0;
    if !groups.is_empty() {
        let mut scratch = context.options.scratch_file()?;
        let mut data = vec![0; GROUP_DATA_SIZE as usize];
        let mut out = vec![0; GROUP_TOTAL_SIZE as usize];
        for group in groups {
            let pos = group * GROUP_DATA_SIZE;
            let n = GROUP_DATA_SIZE.min(base.len - pos) as usize;
            image.read_at(pos, &mut data[..n])?;
            data[n..].fill(0);
            progress(n as u64);
            let blocks = data.as_chunks::<{ BLOCK_DATA_SIZE as usize }>().0;
            let hashes = hash_group(blocks);
            let digest = Sha1::digest(&hashes[0][H2.0..H2.0 + H2.1]);
            let entry = base.h3 + group * DIGEST_SIZE as u64;
            header.push(raw(cursor, entry - cursor));
            header.push(Extent::Bytes(digest.to_vec()));
            cursor = entry + DIGEST_SIZE as u64;
            if let Some(key) = &base.key {
                encrypt_group(key, &hashes, blocks, &mut out);
            } else {
                for ((block, hash), plain) in out
                    .as_chunks_mut::<{ BLOCK_TOTAL_SIZE as usize }>()
                    .0
                    .iter_mut()
                    .zip(hashes.iter())
                    .zip(blocks)
                {
                    block[..BLOCK_HEADER_SIZE as usize].copy_from_slice(hash);
                    block[BLOCK_HEADER_SIZE as usize..].copy_from_slice(plain);
                }
            }
            let len = n as u64 / BLOCK_DATA_SIZE * BLOCK_TOTAL_SIZE;
            scratch.write_all(&out[..len as usize])?;
            let start = base.data + group * GROUP_TOTAL_SIZE;
            body.push(raw(at, start - at));
            body.push(Extent::Input {
                input: lens.len(),
                offset: written,
                len,
            });
            written += len;
            at = start + len;
        }
        context.scratch = Some(scratch);
    }
    header.push(raw(cursor, base.data - cursor));
    header.append(body);
    header.push(raw(at, lens[0] - at));
    Ok(header)
}
