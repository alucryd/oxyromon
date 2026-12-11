// SPDX-License-Identifier: MIT OR Apache-2.0
//! The store a library's games keep their chunks in: `.ore-store`, in the
//! directory of a system, holding `store.index`, its copy, and the segments
//! the groups lie in. A game stays a thin `.ore` of its own, naming its
//! chunks by their ids here.

use std::collections::{HashMap, HashSet};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak, mpsc};
use std::time::SystemTime;

use rayon::prelude::*;

use super::error::{Error, Result};
use super::format::*;
use super::io;
use super::pack::{Cache, decode_group, read_group};
use super::parity::{self, Layout};
use super::precache::Warm;
use super::reader::Reader;
use super::reader::is_ore;
use super::source::{Source, StoreFiles, read_exact_at};

#[cfg(feature = "write")]
mod write;
#[cfg(feature = "write")]
pub(super) use write::StoreWriter;
#[cfg(feature = "write")]
pub use write::{Compacted, Recounted, compact, create_store, recount, set_parity};

/// The name of a store's directory.
pub const STORE_DIR: &str = ".ore-store";
const INDEX: &str = "store.index";
const COPY: &str = "store.index.copy";
const LOCK: &str = "store.lock";

const INDEX_MAGIC: [u8; 4] = *b"ORSI";
const SEGMENT_MAGIC: [u8; 4] = *b"ORSS";
/// The index's version: 3 checks it by pages, 2 whole and records each
/// segment's parity, 1 one for all.
const VERSION: u16 = 3;
/// A segment's header's version, unchanged by the index's.
const SEGMENT_VERSION: u16 = 1;
const INDEX_HEADER: usize = 56;
const SEGMENT_HEADER: u64 = 32;
const SEGMENT_RECORD: usize = 13;
const GROUP_RECORD: usize = 21;
const CHUNK_RECORD: usize = 32;
/// The pages a version 3 index is checked by, each its own CRC-32C.
const PAGE: u64 = 1 << 16;
/// The group of a chunk no segment holds any more.
pub(super) const NOWHERE: u32 = u32::MAX;

/// How a store is made.
#[derive(Clone, Copy, Debug)]
pub struct StoreOptions {
    /// What a segment grows to before the next is started: under 4 GiB by
    /// default, as FAT32 takes no larger file. A segment holds one group at
    /// least, however small this is.
    pub segment_size: u64,
    /// The width of a chunk id, 32 or 64 bits: how many chunks the store
    /// may come to hold.
    pub id_bits: u8,
    /// Parity shards a segment, against its 239 data shards, from 0 to 16:
    /// how many of a row's blocks a check can rebuild. 16, the default,
    /// adds 6.7%; 8 adds 3.2%; 0, nothing, and rebuilds nothing.
    pub parity: u8,
}

impl Default for StoreOptions {
    fn default() -> Self {
        Self {
            segment_size: u32::MAX as u64,
            id_bits: 32,
            parity: 16,
        }
    }
}

pub(super) struct Segment {
    pub number: u32,
    /// What its parity covers: its header and groups.
    pub len: u64,
    /// Its parity shards, the store's when it was sealed.
    pub parity: u8,
}

pub(super) struct StoreGroup {
    /// The number of the segment it lies in.
    pub segment: u32,
    /// Where its envelope starts there.
    pub offset: u64,
    pub group: Group,
}

impl StoreGroup {
    fn envelope_len(&self) -> u64 {
        envelope_len(0, self.group.stored_len)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Chunk {
    /// The first half of its BLAKE3.
    pub digest: [u8; 16],
    pub group: u32,
    pub offset: u32,
    pub len: u32,
    /// How many games use it.
    pub refs: u32,
}

/// `store.index`: every chunk by its id, the groups they lie in, and the
/// segments those lie in. Opaque outside the crate: [`Index::load`] reads
/// one, and what it can answer is read through its methods, so a store's
/// index is loaded once and shared by everything that needs it.
pub struct Index {
    pub(crate) uuid: [u8; 16],
    id_bits: u8,
    /// Parity shards a segment sealed from now on is given.
    parity: u8,
    segment_size: u64,
    next_segment: u32,
    pub(crate) segments: Vec<Segment>,
    pub(crate) groups: Vec<StoreGroup>,
    pub(crate) chunks: Vec<Chunk>,
    /// Set for an index of some chunks only ([`Index::load_for`]), whose
    /// `chunks` and `groups` are then those, in the order of their ids;
    /// a chunk's `group` stays the store's number for it.
    partial: Option<Partial>,
}

struct Partial {
    chunk_ids: Vec<u64>,
    group_ids: Vec<u32>,
}

fn corrupt(what: &str) -> Error {
    Error::Corrupt(format!("store index: {what}"))
}

fn check_magic(bytes: &[u8]) -> Result<()> {
    if bytes[..4] != INDEX_MAGIC {
        return Err(Error::BadMagic {
            expected: "ORSI".into(),
            found: String::from_utf8_lossy(&bytes[..4]).into_owned(),
        });
    }
    Ok(())
}

fn version_of(header: &[u8]) -> u16 {
    u16::from_be_bytes([header[4], header[5]])
}

/// A version 3 index's page CRCs, checked against their own `crc`.
fn page_crcs(crcs: &[u8], crc: &[u8]) -> Result<Vec<[u8; 4]>> {
    if crc32c::crc32c(crcs).to_be_bytes() != crc {
        return Err(corrupt("its page CRCs fail their CRC"));
    }
    Ok(crcs.as_chunks::<4>().0.to_vec())
}

/// An index's header, checked against the length of its file.
struct Head {
    version: u16,
    id_bits: u8,
    parity: u8,
    uuid: [u8; 16],
    segment_size: u64,
    next_segment: u32,
    segment_count: u64,
    group_count: u64,
    chunk_count: u64,
    /// The header and the tables: what the CRCs cover.
    body: u64,
}

impl Head {
    /// From the index's first bytes, its file `len` bytes long.
    fn read(bytes: &[u8], len: u64) -> Result<Self> {
        let mut cursor = Cursor::new(&bytes[4..INDEX_HEADER]);
        let version = u16::from_be_bytes(cursor.be()?);
        if !(1..=VERSION).contains(&version) {
            return Err(Error::Unsupported(format!("store version {version}")));
        }
        let id_bits = cursor.u8()?;
        let parity = cursor.u8()?;
        if parity > 16 {
            return Err(corrupt("more than 16 parity shards"));
        }
        let mut head = Self {
            version,
            id_bits,
            parity,
            uuid: cursor.be()?,
            segment_size: u64::from_be_bytes(cursor.be()?),
            next_segment: u32::from_be_bytes(cursor.be()?),
            segment_count: u32::from_be_bytes(cursor.be()?) as u64,
            group_count: u64::from_be_bytes(cursor.be()?),
            chunk_count: u64::from_be_bytes(cursor.be()?),
            body: 0,
        };
        let body = INDEX_HEADER as u128
            + head.segment_count as u128 * head.segment_record() as u128
            + head.group_count as u128 * GROUP_RECORD as u128
            + head.chunk_count as u128 * CHUNK_RECORD as u128;
        let crcs = if version >= 3 {
            body.div_ceil(PAGE as u128) * 4
        } else {
            0
        };
        if len as u128 != body + crcs + 4 {
            return Err(corrupt("its tables do not add up to it"));
        }
        head.body = body as u64;
        if !matches!(id_bits, 32 | 64)
            || head.chunk_count as u128 > 1 << id_bits
            || head.group_count >= NOWHERE as u64
        {
            return Err(corrupt("more than it may hold"));
        }
        Ok(head)
    }

    /// Version 1 gave every segment the store's parity.
    fn segment_record(&self) -> usize {
        if self.version == 1 {
            12
        } else {
            SEGMENT_RECORD
        }
    }

    fn groups_at(&self) -> u64 {
        INDEX_HEADER as u64 + self.segment_count * self.segment_record() as u64
    }

    fn chunks_at(&self) -> u64 {
        self.groups_at() + self.group_count * GROUP_RECORD as u64
    }

    fn index(
        &self,
        segments: Vec<Segment>,
        groups: Vec<StoreGroup>,
        chunks: Vec<Chunk>,
        partial: Option<Partial>,
    ) -> Index {
        Index {
            uuid: self.uuid,
            id_bits: self.id_bits,
            parity: self.parity,
            segment_size: self.segment_size,
            next_segment: self.next_segment,
            segments,
            groups,
            chunks,
            partial,
        }
    }
}

/// The segment table, and each segment's length by its number.
fn read_segments(head: &Head, table: &[u8]) -> Result<(Vec<Segment>, HashMap<u32, u64>)> {
    let mut lens = HashMap::new();
    let mut segments = Vec::with_capacity(head.segment_count as usize);
    for record in table.chunks_exact(head.segment_record()) {
        let mut cursor = Cursor::new(record);
        let segment = Segment {
            number: u32::from_be_bytes(cursor.be()?),
            len: u64::from_be_bytes(cursor.be()?),
            parity: if head.version == 1 {
                head.parity
            } else {
                cursor.u8()?
            },
        };
        if segment.parity > 16 {
            return Err(corrupt("more than 16 parity shards"));
        }
        if segment.number >= head.next_segment || lens.insert(segment.number, segment.len).is_some()
        {
            return Err(corrupt("a segment's number"));
        }
        segments.push(segment);
    }
    Ok((segments, lens))
}

fn parse_group(record: &[u8], lens: &HashMap<u32, u64>) -> Result<StoreGroup> {
    let mut cursor = Cursor::new(record);
    let group = StoreGroup {
        segment: u32::from_be_bytes(cursor.be()?),
        offset: u64::from_be_bytes(cursor.be()?),
        group: Group {
            codec: Codec::from_id(cursor.u8()?)?,
            chunks: 0,
            logical_len: u32::from_be_bytes(cursor.be()?) as u64,
            stored_len: u32::from_be_bytes(cursor.be()?) as u64,
        },
    };
    let end = group
        .offset
        .checked_add(group.envelope_len() + group.group.stored_len);
    if group.group.logical_len > GROUP_MAX
        || group.group.stored_len < group.group.logical_len / 1024
        || group.offset < SEGMENT_HEADER
        || lens
            .get(&group.segment)
            .is_none_or(|&len| end.is_none_or(|end| end > len))
    {
        return Err(corrupt("a group outside its segment"));
    }
    Ok(group)
}

fn read_chunk(record: &[u8]) -> Chunk {
    let field = |at: usize| u32::from_be_bytes(record[at..at + 4].try_into().unwrap());
    Chunk {
        digest: record[..16].try_into().unwrap(),
        group: field(16),
        offset: field(20),
        len: field(24),
        refs: field(28),
    }
}

fn check_chunk(chunk: &Chunk, group: &StoreGroup) -> Result<()> {
    if chunk.len == 0 || chunk.offset as u64 + chunk.len as u64 > group.group.logical_len {
        return Err(corrupt("a chunk outside its group"));
    }
    Ok(())
}

/// What a read of an index's records reads at once at most.
const READ_MAX: u64 = 4 << 20;

/// The reads of the records of `size` bytes at `ids`, sorted, of the
/// table at `at`: for each, its first page, the page past its last, and
/// how many of the ids it holds. Neighbouring pages are read together, up
/// to `max` bytes, past which a run of them is split.
fn runs(at: u64, size: u64, ids: &[u64], page: u64, max: u64) -> Vec<(u64, u64, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < ids.len() {
        let first = (at + ids[i] * size) / page;
        let (mut last, mut j) = (first, i);
        while let Some(&id) = ids.get(j) {
            let from = at + id * size;
            let to = (from + size).div_ceil(page);
            if from / page > last || (j > i && (to - first) * page > max) {
                break;
            }
            last = last.max(to);
            j += 1;
        }
        out.push((first, last, j - i));
        i = j;
    }
    out
}

/// An index file read by pages: each checked against its CRC for a
/// version 3 index, read as they are for an older one, which is checked
/// whole.
struct IndexFile<'a> {
    file: &'a dyn Source,
    body: u64,
    crcs: Option<Vec<[u8; 4]>>,
}

impl IndexFile<'_> {
    /// Pages `first` to `last`, `last` excluded, the last cut at the end
    /// of the tables.
    fn read(&self, first: u64, last: u64) -> Result<Vec<u8>> {
        let start = first * PAGE;
        let mut buf = vec![0; ((last * PAGE).min(self.body) - start) as usize];
        read_exact_at(self.file, &mut buf, start)?;
        if let Some(crcs) = &self.crcs {
            for (page, bytes) in (first as usize..).zip(buf.chunks(PAGE as usize)) {
                if crc32c::crc32c(bytes).to_be_bytes() != crcs[page] {
                    return Err(corrupt("a page fails its CRC"));
                }
            }
        }
        Ok(buf)
    }

    /// The records of `size` bytes at `ids`, sorted, of the table at
    /// `at`, read by [`runs`].
    fn records<T>(
        &self,
        at: u64,
        size: usize,
        ids: &[u64],
        parse: impl Fn(&[u8]) -> Result<T>,
    ) -> Result<Vec<T>> {
        let mut out = Vec::with_capacity(ids.len());
        let mut i = 0;
        for (first, last, n) in runs(at, size as u64, ids, PAGE, READ_MAX) {
            let buf = self.read(first, last)?;
            for &id in &ids[i..i + n] {
                let from = (at + id * size as u64 - first * PAGE) as usize;
                out.push(parse(&buf[from..from + size])?);
            }
            i += n;
        }
        Ok(out)
    }
}

/// What tells two versions of an index file apart: its length, its mtime
/// and, on Unix, its inode, since a writer replaces the file by a rename.
/// A same-length rewrite in place within the mtime's granularity (1 s on
/// some shares), or damage that leaves the mtime alone, goes unseen until
/// the process restarts.
type Stamp = (u64, SystemTime, u64);

fn stamp(meta: &std::fs::Metadata) -> Option<Stamp> {
    #[cfg(unix)]
    let ino = std::os::unix::fs::MetadataExt::ino(meta);
    #[cfg(not(unix))]
    let ino = 0;
    Some((meta.len(), meta.modified().ok()?, ino))
}

/// Which version of a store's index is on disk: equal stamps, the same
/// index, as far as its file tells, with the limits of [`Stamp`]. What a
/// caller keeps derived from an index, sizes above all, holds while it does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IndexStamp(Stamp);

/// The [`IndexStamp`] of the index of the store at `dir`; `None` without
/// one, or when the platform keeps no mtime.
pub fn index_stamp(dir: &Path) -> Option<IndexStamp> {
    std::fs::metadata(dir.join(INDEX))
        .ok()
        .and_then(|meta| stamp(&meta))
        .map(IndexStamp)
}

/// Check the CRC of the index `file` at `path`, unless this process has
/// checked this version of it already.
fn verify_once(path: &Path, file: &dyn Source, len: u64, stamp: Option<Stamp>) -> Result<()> {
    static VERIFIED: Mutex<Vec<(PathBuf, Stamp)>> = Mutex::new(Vec::new());
    let verified = || VERIFIED.lock().unwrap_or_else(|poison| poison.into_inner());
    if stamp.is_some_and(|stamp| verified().iter().any(|e| e.0 == path && e.1 == stamp)) {
        return Ok(());
    }
    verify(file, len)?;
    if let Some(stamp) = stamp {
        let mut list = verified();
        list.retain(|e| e.0 != path);
        list.push((path.to_path_buf(), stamp));
    }
    Ok(())
}

/// Check the CRC of the index `file`, streamed through a small buffer.
fn verify(file: &dyn Source, len: u64) -> Result<()> {
    let body = len - 4;
    let (mut crc, mut buf, mut at) = (0, vec![0; 1 << 20], 0);
    while at < body {
        let n = buf.len().min((body - at) as usize);
        read_exact_at(file, &mut buf[..n], at)?;
        crc = crc32c::crc32c_append(crc, &buf[..n]);
        at += n as u64;
    }
    let mut stored = [0; 4];
    read_exact_at(file, &mut stored, body)?;
    if crc.to_be_bytes() != stored {
        return Err(corrupt("fails its CRC"));
    }
    Ok(())
}

impl Index {
    fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(
            INDEX_HEADER
                + self.segments.len() * SEGMENT_RECORD
                + self.groups.len() * GROUP_RECORD
                + self.chunks.len() * CHUNK_RECORD
                + 4,
        );
        out.extend_from_slice(&INDEX_MAGIC);
        out.extend_from_slice(&VERSION.to_be_bytes());
        out.extend_from_slice(&[self.id_bits, self.parity]);
        out.extend_from_slice(&self.uuid);
        out.extend_from_slice(&self.segment_size.to_be_bytes());
        out.extend_from_slice(&self.next_segment.to_be_bytes());
        out.extend_from_slice(&(self.segments.len() as u32).to_be_bytes());
        out.extend_from_slice(&(self.groups.len() as u64).to_be_bytes());
        out.extend_from_slice(&(self.chunks.len() as u64).to_be_bytes());
        for segment in &self.segments {
            out.extend_from_slice(&segment.number.to_be_bytes());
            out.extend_from_slice(&segment.len.to_be_bytes());
            out.push(segment.parity);
        }
        for group in &self.groups {
            out.extend_from_slice(&group.segment.to_be_bytes());
            out.extend_from_slice(&group.offset.to_be_bytes());
            out.push(group.group.codec.id());
            out.extend_from_slice(&(group.group.logical_len as u32).to_be_bytes());
            out.extend_from_slice(&(group.group.stored_len as u32).to_be_bytes());
        }
        for chunk in &self.chunks {
            out.extend_from_slice(&chunk.digest);
            out.extend_from_slice(&chunk.group.to_be_bytes());
            out.extend_from_slice(&chunk.offset.to_be_bytes());
            out.extend_from_slice(&chunk.len.to_be_bytes());
            out.extend_from_slice(&chunk.refs.to_be_bytes());
        }
        let crcs: Vec<u8> = out
            .chunks(PAGE as usize)
            .flat_map(|page| crc32c::crc32c(page).to_be_bytes())
            .collect();
        out.extend_from_slice(&crcs);
        out.extend_from_slice(&crc32c::crc32c(&crcs).to_be_bytes());
        out
    }

    fn from_bytes(bytes: &[u8]) -> Result<Self> {
        if bytes.len() < INDEX_HEADER + 4 {
            return Err(corrupt("cut short"));
        }
        check_magic(bytes)?;
        let (body, crc) = bytes.split_at(bytes.len() - 4);
        let head = if version_of(bytes) >= 3 {
            let head = Head::read(bytes, bytes.len() as u64)?;
            let (body, crcs) = body.split_at(head.body as usize);
            let crcs = page_crcs(crcs, crc)?;
            for (page, crc) in body.chunks(PAGE as usize).zip(crcs) {
                if crc32c::crc32c(page).to_be_bytes() != crc {
                    return Err(corrupt("a page fails its CRC"));
                }
            }
            head
        } else {
            if crc32c::crc32c(body).to_be_bytes() != crc {
                return Err(corrupt("fails its CRC"));
            }
            Head::read(bytes, bytes.len() as u64)?
        };
        let table = |at: u64, count: u64, size: usize| {
            body[at as usize..(at + count * size as u64) as usize].chunks_exact(size)
        };
        let (segments, lens) =
            read_segments(&head, &body[INDEX_HEADER..head.groups_at() as usize])?;
        let mut groups = table(head.groups_at(), head.group_count, GROUP_RECORD)
            .map(|record| parse_group(record, &lens))
            .collect::<Result<Vec<_>>>()?;
        let mut chunks = Vec::with_capacity(head.chunk_count as usize);
        for record in table(head.chunks_at(), head.chunk_count, CHUNK_RECORD) {
            let chunk = read_chunk(record);
            if chunk.group != NOWHERE {
                let group = groups
                    .get_mut(chunk.group as usize)
                    .ok_or_else(|| corrupt("a chunk in no group"))?;
                check_chunk(&chunk, group)?;
                group.group.chunks += 1;
            }
            chunks.push(chunk);
        }
        Ok(head.index(segments, groups, chunks, None))
    }

    /// The index at `dir` with only the chunks at `ids` and the groups
    /// they lie in, read from its tables where they are: what a thin ORE's
    /// reader needs of a store, where the whole index of a big one weighs
    /// hundreds of MiB. Its copy stands in as for [`Self::load`]. A
    /// version 3 index has each page read checked against its CRC; an
    /// older one's CRC covers the whole file, checked once a process for
    /// each version of the file, by its [`Stamp`], streamed through a
    /// small buffer. Ids past the table are left out, for the
    /// caller to refuse.
    pub(crate) fn load_for(dir: &Path, ids: &[u64]) -> Result<Self> {
        Self::load_from(&dir.to_path_buf(), ids)
    }

    /// [`Self::load_for`] of the store whose files `files` opens.
    pub(crate) fn load_from(files: &dyn StoreFiles, ids: &[u64]) -> Result<Self> {
        let read = |name| match files.folder() {
            Some(dir) => Self::read_for(&dir.join(name), ids),
            // No path to know a version of the file by: checked each time
            None => {
                let file = files.open(name)?;
                Self::read_from(&*file, file.size()?, ids, |file, len| verify(file, len))
            }
        };
        read(INDEX).or_else(|error| read(COPY).map_err(|_| error))
    }

    fn read_for(path: &Path, ids: &[u64]) -> Result<Self> {
        // Everything from one handle: a writer replaces the file whole,
        // under another inode, and this one keeps reading the old
        let file = File::open(path)?;
        let meta = file.metadata()?;
        Self::read_from(&file, meta.len(), ids, |file, len| {
            verify_once(path, file, len, stamp(&meta))
        })
    }

    /// The index `file`, `len` bytes long, `verify` checking an older
    /// one's CRC whole.
    fn read_from(
        file: &dyn Source,
        len: u64,
        ids: &[u64],
        verify: impl FnOnce(&dyn Source, u64) -> Result<()>,
    ) -> Result<Self> {
        if len < (INDEX_HEADER + 4) as u64 {
            return Err(corrupt("cut short"));
        }
        let mut header = [0; INDEX_HEADER];
        read_exact_at(file, &mut header, 0)?;
        check_magic(&header)?;
        // Version 3 checks the pages read; an older index, whole
        let (head, crcs) = if version_of(&header) >= 3 {
            let head = Head::read(&header, len)?;
            let mut crcs = vec![0; (len - head.body) as usize];
            read_exact_at(file, &mut crcs, head.body)?;
            let (crcs, crc) = crcs.split_at(crcs.len() - 4);
            (head, Some(page_crcs(crcs, crc)?))
        } else {
            verify(file, len)?;
            (Head::read(&header, len)?, None)
        };
        let pages = IndexFile {
            file,
            body: head.body,
            crcs,
        };
        // The first pages hold the header, read again checked, and the
        // segment table
        let table = pages.read(0, head.groups_at().div_ceil(PAGE))?;
        if table[..INDEX_HEADER] != header {
            return Err(corrupt("its header changed under its reader"));
        }
        let (segments, lens) =
            read_segments(&head, &table[INDEX_HEADER..head.groups_at() as usize])?;

        let mut chunk_ids = ids.to_vec();
        chunk_ids.sort_unstable();
        chunk_ids.dedup();
        chunk_ids.retain(|&id| id < head.chunk_count);
        let chunks = pages.records(head.chunks_at(), CHUNK_RECORD, &chunk_ids, |r| {
            Ok(read_chunk(r))
        })?;
        let mut group_ids: Vec<u64> = chunks
            .iter()
            .filter(|chunk| chunk.group != NOWHERE)
            .map(|chunk| chunk.group as u64)
            .collect();
        group_ids.sort_unstable();
        group_ids.dedup();
        if group_ids.last().is_some_and(|&g| g >= head.group_count) {
            return Err(corrupt("a chunk in no group"));
        }
        let groups = pages.records(head.groups_at(), GROUP_RECORD, &group_ids, |r| {
            parse_group(r, &lens)
        })?;
        let group_ids: Vec<u32> = group_ids.into_iter().map(|g| g as u32).collect();
        for chunk in chunks.iter().filter(|chunk| chunk.group != NOWHERE) {
            let at = group_ids.binary_search(&chunk.group).unwrap_or_default();
            check_chunk(chunk, &groups[at])?;
        }
        let partial = Partial {
            chunk_ids,
            group_ids,
        };
        Ok(head.index(segments, groups, chunks, Some(partial)))
    }

    /// The chunk of id `id`, if the index holds it.
    pub(crate) fn chunk(&self, id: u64) -> Option<&Chunk> {
        match &self.partial {
            None => self.chunks.get(id as usize),
            Some(partial) => partial
                .chunk_ids
                .binary_search(&id)
                .ok()
                .map(|at| &self.chunks[at]),
        }
    }

    /// The group numbered `number`, if the index holds it.
    pub(crate) fn group(&self, number: u32) -> Option<&StoreGroup> {
        match &self.partial {
            None => self.groups.get(number as usize),
            Some(partial) => partial
                .group_ids
                .binary_search(&number)
                .ok()
                .map(|at| &self.groups[at]),
        }
    }

    /// The ids a partial index was loaded for; `None` for a whole one.
    fn held_ids(&self) -> Option<&[u64]> {
        self.partial.as_ref().map(|partial| &partial.chunk_ids[..])
    }

    /// Read a store's index, or its copy if it is missing or damaged.
    pub fn load(dir: &Path) -> Result<Self> {
        let read = |name| Self::from_bytes(&std::fs::read(dir.join(name))?);
        read(INDEX).or_else(|error| read(COPY).map_err(|_| error))
    }

    /// [`Self::load`], shared with every reader of the process still
    /// holding it: a big store's index weighs hundreds of MiB, and an
    /// emulator opens a disc's ORE and each of its updates' and DLC's. An
    /// index written since, by its [`Stamp`], is loaded again.
    pub(crate) fn load_shared(dir: &Path) -> Result<Arc<Self>> {
        type Loaded = Vec<(PathBuf, Stamp, Weak<Index>)>;
        static LOADED: Mutex<Loaded> = Mutex::new(Vec::new());
        // Without its stamp, the index is the copy's: loaded, not shared
        let Some(stamp) = std::fs::metadata(dir.join(INDEX))
            .ok()
            .and_then(|meta| stamp(&meta))
        else {
            return Ok(Arc::new(Self::load(dir)?));
        };
        let mut loaded = LOADED.lock().unwrap_or_else(|poison| poison.into_inner());
        loaded.retain(|(_, _, index)| index.strong_count() > 0);
        if let Some(index) = loaded
            .iter()
            .find(|(path, at, _)| path == dir && *at == stamp)
            .and_then(|(_, _, index)| index.upgrade())
        {
            return Ok(index);
        }
        let index = Arc::new(Self::load(dir)?);
        loaded.retain(|(path, _, _)| path != dir);
        loaded.push((dir.to_path_buf(), stamp, Arc::downgrade(&index)));
        Ok(index)
    }

    /// Write the index, then its copy, each replaced only by a whole one.
    fn save(&self, dir: &Path) -> Result<()> {
        // A partial index holds what one game uses: saved, it would drop the rest
        if self.partial.is_some() {
            return Err(Error::Unsupported("saving a partial store index".into()));
        }
        let bytes = self.to_bytes();
        for name in [INDEX, COPY] {
            let path = dir.join(name);
            let part = io::part(&path);
            let mut file = File::create(&part)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            std::fs::rename(&part, &path)?;
        }
        Ok(())
    }

    /// What a chunk weighs without the parity of its segment: its part of
    /// its group's stored bytes, in proportion to its length.
    pub(crate) fn data_weight(&self, chunk: &Chunk) -> f64 {
        let Some(StoreGroup { group, .. }) = self.group(chunk.group) else {
            return 0.0;
        };
        group.stored_len as f64 * chunk.len as f64 / group.logical_len as f64
    }

    /// What a chunk weighs: its part of its group's stored bytes, in
    /// proportion to its length, and of its segment's parity, in
    /// proportion to those.
    pub(crate) fn weight(&self, chunk: &Chunk) -> f64 {
        let Some(at) = self.group(chunk.group) else {
            return 0.0;
        };
        // Segments stay in the order of their numbers
        let sealed = self
            .segments
            .binary_search_by_key(&at.segment, |segment| segment.number)
            .map_or(1.0, |i| {
                let segment = &self.segments[i];
                self.file_len(segment) as f64 / segment.len as f64
            });
        self.data_weight(chunk) * sealed
    }

    /// The size of a segment's file, sealed.
    fn file_len(&self, segment: &Segment) -> u64 {
        segment.len + Layout::new(segment.len, segment.parity).footer_len()
    }

    fn size(&self) -> u64 {
        self.segments
            .iter()
            .map(|segment| self.file_len(segment))
            .sum()
    }
}

fn segment_path(dir: &Path, number: u32) -> PathBuf {
    dir.join(segment_name(number))
}

fn segment_name(number: u32) -> String {
    format!("segment-{number:06}.ores")
}

fn segment_header(uuid: &[u8; 16], number: u32) -> [u8; SEGMENT_HEADER as usize] {
    let mut out = [0; SEGMENT_HEADER as usize];
    out[0..4].copy_from_slice(&SEGMENT_MAGIC);
    out[4..6].copy_from_slice(&SEGMENT_VERSION.to_be_bytes());
    out[8..12].copy_from_slice(&number.to_be_bytes());
    out[16..32].copy_from_slice(uuid);
    out
}

/// Open a segment to read, checking it is the store's.
fn open_segment(files: &dyn StoreFiles, uuid: &[u8; 16], number: u32) -> Result<Arc<dyn Source>> {
    let file = files.open(&segment_name(number))?;
    let mut header = [0; SEGMENT_HEADER as usize];
    read_exact_at(&*file, &mut header, 0)?;
    if header != segment_header(uuid, number) {
        return Err(Error::Corrupt(format!(
            "segment {number} is not this store's"
        )));
    }
    Ok(file)
}

pub(super) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The store of the file at `path`: the nearest one up from its folder.
pub fn find_store(path: &Path) -> Option<PathBuf> {
    // Its folder is empty for a bare file name: the current directory
    std::path::absolute(path)
        .ok()?
        .ancestors()
        .skip(1)
        .map(|dir| dir.join(STORE_DIR))
        .find(|store| store.is_dir())
}

/// A store being read: its index, shared by every reader of it, and the
/// groups last decoded.
// Readers take no lock: a segment a compaction or a fold removed under one
// is found again in the index, which the writer saves before removing it
pub(super) struct StoreReader {
    /// Its folder, or what messages call a store reached otherwise.
    dir: PathBuf,
    /// Where its files open from.
    opener: Arc<dyn StoreFiles>,
    pub index: Arc<Index>,
    files: HashMap<u32, Arc<dyn Source>>,
    /// Shared with every clone of the reader this store belongs to.
    cache: Arc<Cache>,
    /// The compressed bytes a precache thread has brought in for this
    /// store, shared with every clone too; `None` when nothing was
    /// asked to precache.
    pub(super) warm: Option<Arc<Warm>>,
    /// The cache's generation `index` was loaded at: a sharer that
    /// reloaded since clears it, and this reader then reloads too.
    generation: u64,
}

impl StoreReader {
    pub fn new(dir: PathBuf, index: Arc<Index>, cache_bytes: usize) -> Self {
        Self::opened(dir.clone(), Arc::new(dir), index, cache_bytes)
    }

    /// The store whose files `opener` opens, `dir` its name in messages.
    pub fn opened(
        dir: PathBuf,
        opener: Arc<dyn StoreFiles>,
        index: Arc<Index>,
        cache_bytes: usize,
    ) -> Self {
        Self {
            dir,
            opener,
            index,
            files: HashMap::new(),
            cache: Cache::shared(cache_bytes),
            warm: None,
            generation: 0,
        }
    }

    /// Another reader of the same store, sharing its index and its
    /// decoded groups; its segment files open as it needs them.
    pub fn shared(&self) -> Self {
        Self {
            dir: self.dir.clone(),
            opener: self.opener.clone(),
            index: self.index.clone(),
            files: HashMap::new(),
            cache: self.cache.clone(),
            warm: self.warm.clone(),
            generation: self.generation,
        }
    }

    /// The groups decoded from this store, counted once for all the
    /// readers sharing its cache.
    pub fn decodes(&self) -> u64 {
        self.cache.decodes()
    }

    /// Whether the cache holds this group: what a guesser asks before
    /// waking a prefetch for it.
    pub(super) fn holds(&self, group: u32) -> bool {
        self.cache.holds(group)
    }

    /// The groups of this store served from precached bytes rather than
    /// from a segment: a debug counter, summed by the reader's own.
    pub(super) fn warm_hits(&self) -> u64 {
        self.warm.as_ref().map_or(0, |w| w.hits())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The group a chunk lies in, decoded, and where it starts there. A
    /// segment gone since the index was loaded, compacted or folded into
    /// another, sends it to the index again: a chunk keeps its id.
    /// A sharer that met the compaction first cleared the cache: this
    /// reader's index is the old one too, and is loaded again, even
    /// though its own handles on the old segments still read.
    pub fn chunk(&mut self, id: u64) -> Result<(Arc<Vec<u8>>, usize)> {
        if self.generation != self.cache.generation() && !self.reload(id)? {
            return Err(Error::Corrupt(
                "the store was replaced under its reader".into(),
            ));
        }
        match self.chunk_in_index(id) {
            Err(Error::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => {
                if !self.reload(id)? {
                    return Err(Error::Io(e));
                }
                self.generation = self.cache.clear();
                if let Some(warm) = &self.warm {
                    // The groups moved; the positions they left hold
                    // other bytes now, or nothing.
                    warm.clear();
                }
                self.chunk_in_index(id)
            }
            result => result,
        }
    }

    /// Load the index on disk now: false if it is another store's, or no
    /// longer holds `id`, and the old one stays.
    fn reload(&mut self, id: u64) -> Result<bool> {
        // Taken before the load: a clear after it leaves this reader
        // behind again, never ahead.
        let generation = self.cache.generation();
        let index = match self.index.held_ids() {
            Some(ids) => Arc::new(Index::load_from(&*self.opener, ids)?),
            None => Index::load_shared(&self.dir)?,
        };
        if index.uuid != self.index.uuid || index.chunk(id).is_none() {
            return Ok(false);
        }
        self.index = index;
        self.files.clear();
        self.generation = generation;
        Ok(true)
    }

    fn chunk_in_index(&mut self, id: u64) -> Result<(Arc<Vec<u8>>, usize)> {
        let chunk = *self
            .index
            .chunk(id)
            .ok_or_else(|| corrupt(&format!("no chunk {id}")))?;
        let at = self
            .index
            .group(chunk.group)
            .ok_or_else(|| corrupt("a chunk in no group"))?;
        let warm = self.warm.clone();
        if !self.files.contains_key(&at.segment) {
            let file = open_segment(&*self.opener, &self.index.uuid, at.segment)?;
            self.files.insert(at.segment, file);
        }
        let file = &self.files[&at.segment];
        let group = self.cache.get_in(chunk.group, Some(self.generation), || {
            match warm.as_ref().and_then(|w| w.get((at.segment, at.offset))) {
                Some(bytes) => decode_group(&bytes, at.offset, at.envelope_len(), &at.group),
                None => read_group(&**file, at.offset, at.envelope_len(), &at.group),
            }
        })?;
        Ok((group, chunk.offset as usize))
    }

    /// The groups the chunks at `ids` lie in, each once, in the order a
    /// precache thread would cross them: segment first, position second.
    /// Ids the index no longer holds are skipped — a thread catches no
    /// ghosts, and a reader of such an id takes its chance at the file.
    pub(crate) fn precache_plan(&self, ids: &[u64]) -> Vec<(u32, u64, u64)> {
        let mut plan: Vec<(u32, u64, u64)> = ids
            .iter()
            .filter_map(|&id| {
                let chunk = self.index.chunk(id)?;
                let at = self.index.group(chunk.group)?;
                Some((
                    at.segment,
                    at.offset,
                    at.envelope_len() + at.group.stored_len,
                ))
            })
            .collect();
        plan.sort_unstable();
        plan.dedup();
        plan
    }

    /// A handle on a segment's file for a precache thread to read
    /// through: the store opens it once, on the thread's own reader,
    /// and every call after hands out a fresh clone of it.
    pub(crate) fn file_for(&mut self, segment: u32) -> Result<Arc<dyn Source>> {
        if !self.files.contains_key(&segment) {
            let file = open_segment(&*self.opener, &self.index.uuid, segment)?;
            self.files.insert(segment, file);
        }
        Ok(self.files[&segment].clone())
    }
}

/// Lock the store at `dir`, waiting for whoever holds it, until the file
/// returned is dropped.
fn lock(dir: &Path) -> Result<File> {
    let lock = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(dir.join(LOCK))?;
    lock.lock()?;
    Ok(lock)
}

/// Call `f` with every thin ORE of the store `uuid` at `store` and the
/// chunks it uses, from beneath the store's parent directory, which is
/// where a game finds its store from. A game that cannot be read fails,
/// unless `skip_unreadable`: a file whose ORE cannot be parsed then gives
/// no ids and no error, so it contributes nothing and the walk goes on.
///
/// `progress` is called once for every ORE whose header is read, the
/// unreadable ones included: what it adds up to is only known at the last.
fn for_each_game(
    store: &Path,
    uuid: &[u8; 16],
    mut unreadable: Option<&mut u64>,
    progress: &mut dyn FnMut(u64),
    f: &mut dyn FnMut(&Path, Vec<u64>) -> Result<()>,
) -> Result<()> {
    fn beneath(
        dir: &Path,
        uuid: &[u8; 16],
        unreadable: &mut Option<&mut u64>,
        progress: &mut dyn FnMut(u64),
        depth: u32,
        f: &mut dyn FnMut(&Path, Vec<u64>) -> Result<()>,
    ) -> Result<()> {
        for entry in std::fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                // Links may loop
                if depth < 32 && path.file_name().is_some_and(|name| name != STORE_DIR) {
                    beneath(&path, uuid, unreadable, progress, depth + 1, f)?;
                }
                continue;
            }
            let ore = path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("ore"));
            if !ore || !is_ore(&path)? {
                continue;
            }
            progress(1);
            let named = |error| Error::Corrupt(format!("{}: {error}", path.display()));
            let reader = match (Reader::inspect(&path), unreadable.as_deref_mut()) {
                (Ok(reader), _) => reader,
                (Err(_), Some(unreadable)) => {
                    *unreadable += 1;
                    continue;
                }
                (Err(error), None) => return Err(named(error)),
            };
            if let Some(ids) = reader.store_ids(uuid) {
                f(&path, ids)?;
            }
        }
        Ok(())
    }
    let store = std::path::absolute(store)?;
    beneath(
        store.parent().unwrap_or(&store),
        uuid,
        &mut unreadable,
        progress,
        0,
        f,
    )
}

/// What checking a store found.
#[derive(Debug, Clone, Default)]
pub struct StoreChecked {
    pub segments: u64,
    /// Blocks of its segments that failed their CRC.
    pub damaged: u64,
    /// Of those, the blocks rebuilt from parity.
    pub repaired: u64,
    /// Groups damaged and not repaired: past what parity rebuilds, or
    /// without `repair`.
    pub lost_groups: u64,
    /// The games using a chunk of those groups.
    pub lost_games: Vec<PathBuf>,
}

/// Progress through `work` units of work, reported as `total` bytes: what
/// is reported adds up to `total` once finished, however far the work went.
pub(crate) struct Scaled<'a> {
    progress: &'a mut dyn FnMut(u64),
    total: u64,
    work: u64,
    done: u64,
    reported: u64,
}

impl<'a> Scaled<'a> {
    pub fn new(progress: &'a mut dyn FnMut(u64), total: u64, work: u64) -> Self {
        Self {
            progress,
            total,
            work: work.max(1),
            done: 0,
            reported: 0,
        }
    }

    pub fn advance(&mut self, n: u64) {
        self.done = (self.done + n).min(self.work);
        let consumed = (self.done as u128 * self.total as u128 / self.work as u128) as u64;
        (self.progress)(consumed - self.reported);
        self.reported = consumed;
    }

    pub fn finish(mut self) {
        self.advance(self.work);
    }
}

/// The size of the store at `store`: of the files in it, what
/// [`check_store`]'s progress adds up to.
pub fn store_size(store: &Path) -> Result<u64> {
    let mut size = 0;
    for entry in std::fs::read_dir(store)? {
        size += entry?.metadata()?.len();
    }
    Ok(size)
}

/// What a store weighs besides its data: what its chunks weigh, what
/// dedup keeps from being stored twice, and what parity adds, as
/// [`store_stats`] gives them, in bytes. Each follows the same ledger as
/// [`Sizes::share`]: bytes on disk, divided by the compression of the
/// group holding them and scaled up by the parity covering the segment.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StoreStats {
    /// The distinct chunks it holds.
    pub chunks: u64,
    /// What they weigh where they lie.
    pub stored: u64,
    /// What storing each chunk again for every game past the first would
    /// have added: the saving of dedup.
    pub dedup_saved: u64,
    /// What the footers of parity add to the segments.
    pub parity: u64,
}

/// What the store at `store` saves by dedup and what its parity costs:
/// its index read, its chunks and segments counted, no data.
pub fn store_stats(store: &Path) -> Result<StoreStats> {
    Ok(Index::load(store)?.stats())
}

impl Index {
    /// What the store this is the index of saves by dedup and what its
    /// parity costs, counted off the index alone: what [`store_stats`]
    /// answers, for a caller that already holds the index. Summed over the
    /// store's games, [`Index::savings`] adds up to these: the dedup of
    /// every game that names a chunk, and the parity paid by the games
    /// whose chunks lie in each segment.
    pub fn stats(&self) -> StoreStats {
        let mut stored = 0f64;
        let mut dedup_saved = 0f64;
        for chunk in &self.chunks {
            let weight = self.weight(chunk);
            stored += weight;
            if chunk.refs > 1 {
                // Every game past the first would have stored the chunk
                // again: what refs-1 copies of it weigh
                dedup_saved += weight * f64::from(chunk.refs - 1);
            }
        }
        let parity = self
            .segments
            .iter()
            .map(|segment| Layout::new(segment.len, segment.parity).footer_len())
            .sum();
        StoreStats {
            chunks: self.chunks.len() as u64,
            stored: stored.round() as u64,
            dedup_saved: dedup_saved.round() as u64,
            parity,
        }
    }
}

/// Check the store at `store` whole: every segment against its CRCs, and
/// with `repair`, what fails them rebuilt from parity, in place; then
/// every group decoded, checked against its CRC, and every chunk against
/// its hash. Each chunk is read once, however many games share it.
///
/// `progress` is called with the bytes checked since the last call, scaled
/// so the calls add up to its [`store_size`].
pub fn check_store(
    store: &Path,
    repair: bool,
    progress: &mut dyn FnMut(u64),
) -> Result<StoreChecked> {
    let _lock = lock(store)?;
    let total = store_size(store)?;
    let index = Index::load(store)?;
    // Segments with parity are read whole, then every group
    let work = index
        .segments
        .iter()
        .filter(|segment| segment.parity > 0)
        .map(|segment| Layout::new(segment.len, segment.parity).table_at())
        .chain(
            index
                .groups
                .iter()
                .map(|group| group.envelope_len() + group.group.stored_len),
        )
        .sum::<u64>();
    let mut scaled = Scaled::new(progress, total, work);
    let mut checked = StoreChecked::default();
    let mut lost: HashSet<usize> = HashSet::new();
    let mut files = HashMap::new();
    for segment in &index.segments {
        checked.segments += 1;
        let groups = || {
            index
                .groups
                .iter()
                .enumerate()
                .filter(move |(_, group)| group.segment == segment.number)
        };
        let path = segment_path(store, segment.number);
        let Ok(file) = File::options().read(true).write(repair).open(&path) else {
            lost.extend(groups().map(|(number, _)| number));
            continue;
        };
        if segment.parity > 0 {
            let layout = Layout::new(segment.len, segment.parity);
            let found = parity::check(&file, &layout, repair, &mut |n| scaled.advance(n))?;
            checked.damaged += found.damaged;
            checked.repaired += found.repaired;
            for (number, group) in groups() {
                let end = group.offset + group.envelope_len() + group.group.stored_len;
                if found
                    .lost
                    .iter()
                    .any(|&(at, len)| at < end && group.offset < at + len)
                {
                    lost.insert(number);
                }
            }
        }
        let mut header = [0; SEGMENT_HEADER as usize];
        let read = io::read_exact_at(&file, &mut header, 0);
        if read.is_err() || header != segment_header(&index.uuid, segment.number) {
            lost.extend(groups().map(|(number, _)| number));
        }
        files.insert(segment.number, file);
    }

    let mut chunks: Vec<Vec<usize>> = vec![Vec::new(); index.groups.len()];
    for (id, chunk) in index.chunks.iter().enumerate() {
        if chunk.group != NOWHERE {
            chunks[chunk.group as usize].push(id);
        }
    }
    // Groups checked on every core, their progress reported from this thread
    let (sender, checked_len) = mpsc::channel();
    let (index, files, chunks, lost_ref) = (&index, &files, &chunks, &lost);
    let bad: Vec<usize> = std::thread::scope(|scope| {
        let checker = scope.spawn(move || {
            (0..index.groups.len())
                .into_par_iter()
                .filter(|number| !lost_ref.contains(number))
                .filter(|&number| {
                    let group = &index.groups[number];
                    let _ = sender.send(group.envelope_len() + group.group.stored_len);
                    let Some(file) = files.get(&group.segment) else {
                        return true;
                    };
                    match read_group(file, group.offset, group.envelope_len(), &group.group) {
                        Err(_) => true,
                        Ok(data) => chunks[number].iter().any(|&id| {
                            let chunk = &index.chunks[id];
                            let bytes = &data[chunk.offset as usize..][..chunk.len as usize];
                            blake3::hash(bytes).as_bytes()[..16] != chunk.digest
                        }),
                    }
                })
                .collect()
        });
        for len in checked_len {
            scaled.advance(len);
        }
        checker.join().expect("the group checker panicked")
    });
    scaled.finish();
    lost.extend(bad);
    checked.lost_groups = lost.len() as u64;
    if !lost.is_empty() {
        let ids: HashSet<u64> = lost
            .iter()
            .flat_map(|&number| chunks[number].iter().map(|&id| id as u64))
            .collect();
        for_each_game(store, &index.uuid, None, &mut |_| {}, &mut |path, used| {
            if used.iter().any(|id| ids.contains(id)) {
                checked.lost_games.push(path.to_path_buf());
            }
            Ok(())
        })?;
    }
    Ok(checked)
}

#[cfg(test)]
mod tests {
    use super::runs;

    #[test]
    fn records_are_read_by_runs_of_neighbouring_pages_up_to_the_max() {
        // Pages of 16 bytes, records of 4 from byte 8, 48 bytes a read at most
        let runs = |ids: &[u64]| runs(8, 4, ids, 16, 48);
        assert_eq!(runs(&[]), []);
        // Ids 0 and 1 in page 0, 2 to 5 in page 1, 6 in page 2: one run
        assert_eq!(runs(&[0, 1, 2, 5, 6]), [(0, 3, 5)]);
        // Id 14 starts in page 4, past page 3: a gap, two runs
        assert_eq!(runs(&[0, 14]), [(0, 1, 1), (4, 5, 1)]);
        // Pages 0 to 3 are 64 bytes, past the max: split before page 3
        assert_eq!(runs(&[0, 2, 6, 10]), [(0, 3, 3), (3, 4, 1)]);
        // Id 1 at bytes 12 to 16 ends with page 0
        assert_eq!(runs(&[1]), [(0, 1, 1)]);
        // A record at bytes 14 to 18 lies across pages 0 and 1
        assert_eq!(super::runs(14, 4, &[0], 16, 48), [(0, 2, 1)]);
    }
}
