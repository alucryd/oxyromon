//! Wii U v1 edits the files of a disc's game partition. Leave the ticket,
//! TMD, other partitions and all untouched blocks exactly as supplied.
//!
//! A partition's files lie in clusters, and a file stays in its own. One that
//! outgrows its place goes in the cluster's smallest gap, or at its end, which
//! grows it. A cluster with no room to grow on the disc moves, whole, to the
//! partition's smallest gap. Blocks are encrypted by their place in the
//! cluster, so the ones that did not change are the base's even then.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::path::PathBuf;

use sha1::{Digest, Sha1};

use crate::layout::{ReadSeek, Scratch};
use crate::space::Space;
use crate::tree::{Data, Tree};
use crate::wiiu::crypto::{Key, cbc_decrypt, encrypt};
use crate::wiiu::disc::{self, Fst, Mode, SECTOR, Source};
use crate::wiiu::image::ReadAt;
use crate::wiiu::plan::{self, BLOCK, HASHES};
use crate::wiiu::{error, nus};
use crate::{Context, Error, Extent, Image, Layout, Op, Recipe, Result, Sources, WithTrees};

pub const VERSION: u32 = 1;

/// A hashed block's data.
const DATA: u64 = BLOCK - HASHES as u64;
/// How many blocks share the H2 hashes one H3 hash covers.
const GROUP: u64 = 4096;
/// The hashes a level holds for 16 blocks, or 16 runs of the level below.
const LEVEL: usize = 16 * 20;
/// More than any title's file table, ticket or TMD.
const MAX_TABLE: u64 = 32 << 20;
/// Files count in their cluster on 32 bits.
const MAX_CLUSTER: u64 = 1 << 32;

fn corrupt(message: &str) -> Error {
    Error::Corrupt(format!("Wii U disc: {message}"))
}

fn word(bytes: &[u8], at: usize) -> u64 {
    u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap()).into()
}

/// An input as it is, read by both its decrypted view and the encryption.
struct Raw<'a>(RefCell<&'a mut dyn ReadSeek>);

impl ReadAt for Raw<'_> {
    fn read_exact_at(&self, buf: &mut [u8], offset: u64) -> error::Result<()> {
        let mut raw = self.0.borrow_mut();
        raw.seek(SeekFrom::Start(offset))?;
        Ok(raw.read_exact(buf)?)
    }
}

/// The clusters of the partition starting at `offset`.
struct Partition<'a> {
    raw: &'a dyn ReadAt,
    offset: u64,
}

impl Source for Partition<'_> {
    fn read_cluster(
        &self,
        _index: u16,
        start: u64,
        offset: u64,
        buf: &mut [u8],
    ) -> error::Result<()> {
        self.raw.read_exact_at(buf, self.offset + start + offset)
    }
}

/// A content of the game partition, the first its FST.
struct Cluster {
    index: u16,
    hashed: bool,
    /// Where it starts on the disc, and the bytes it takes there.
    at: u64,
    len: u64,
    /// Where its data starts in the view, all clusters' end to end.
    view: u64,
}

impl Cluster {
    fn data_len(&self) -> u64 {
        match self.hashed {
            true => self.len / BLOCK * DATA,
            false => self.len,
        }
    }
}

struct Disc {
    /// The game partition, up to the next one.
    range: Range<u64>,
    header: Vec<u8>,
    key: Key,
    fst: Fst,
    clusters: Vec<Cluster>,
    tree: Tree,
    /// Each file's FST entry.
    entries: BTreeMap<String, usize>,
}

impl Disc {
    fn cluster(&self, index: u16) -> Option<&Cluster> {
        self.clusters.iter().find(|c| c.index == index)
    }
}

fn read_fst(raw: &Raw, location: (u64, u32)) -> Result<Vec<u8>> {
    if u64::from(location.1) > MAX_TABLE {
        return Err(corrupt("file table too large"));
    }
    Ok(disc::read_fst(raw, location)?)
}

fn open(raw: &Raw, input: usize, len: u64, keys: &[Key]) -> Result<Disc> {
    disc::check_magic(raw)?;
    let disc_key = disc::find_disc_key(raw, keys)?;
    let partitions = disc::partitions(raw, &disc_key)?;
    let find = |prefix: &str| {
        partitions
            .iter()
            .position(|p| p.name.starts_with(prefix))
            .ok_or_else(|| corrupt(&format!("no {prefix} partition")))
    };
    let (si, gm) = (find("SI")?, find("GM")?);

    // The SI partition holds each game's ticket and TMD in a folder named by
    // the game partition's index.
    let header = disc::partition_header(raw, &partitions[si])?;
    let si_fst = Fst::open_in(
        "the SI partition",
        read_fst(raw, header.fst)?,
        header.fst.1,
        disc_key,
        header.hashed,
    )?;
    let source = Partition {
        raw,
        offset: partitions[si].offset,
    };
    let title = |name: &str| -> Result<Vec<u8>> {
        let path = format!("{gm:02x}/{name}");
        let file = si_fst
            .find(&path)
            .filter(|&file| si_fst.extent(file).2 <= MAX_TABLE)
            .ok_or_else(|| corrupt(&format!("no {path} in the SI partition")))?;
        Ok(si_fst.read(&source, file)?)
    };
    let (title_id, encrypted_key) = plan::parse_ticket(&title("title.tik")?)?;
    let tmd = nus::parse_tmd(&title("title.tmd")?)?;

    let start = partitions[gm].offset;
    let end = partitions
        .iter()
        .map(|p| p.offset)
        .filter(|&offset| offset > start)
        .min()
        .unwrap_or(len)
        .min(len);
    let header = disc::partition_header(raw, &partitions[gm])?;
    if !header.hashed || header.disc_key {
        return Err(Error::Unsupported("Wii U game partition unhashed".into()));
    }
    let header_len = header.fst.0 - start;
    if header_len == 0 || header_len > MAX_TABLE {
        return Err(corrupt("invalid partition header"));
    }
    let table = read_fst(raw, header.fst)?;
    let key = plan::title_key(&table, title_id, &encrypted_key, keys)?;
    let fst = Fst::open("the game partition", table, header.fst.1, key)?;

    let mut clusters = Vec::new();
    let mut view = 0;
    for content in &tmd.contents {
        let len = content.size.next_multiple_of(16);
        let (at, len) = match content.index {
            0 => (header.fst.0, len),
            index => {
                let (offset, sectors, mode) = fst
                    .clusters()
                    .nth(index.into())
                    .ok_or_else(|| corrupt("content without a cluster"))?;
                if (mode == Mode::Hashed) != content.is_hashed() {
                    return Err(corrupt("cluster and content differ"));
                }
                // The TMD, signed, keeps the size of a content an edit grew.
                let size = match content.is_hashed() {
                    true => (sectors * SECTOR).div_ceil(DATA) * BLOCK,
                    false => sectors * SECTOR,
                };
                (start + offset, len.max(size))
            }
        };
        if at < header.fst.0
            || at > end
            || len > end - at
            || len > MAX_CLUSTER
            || content.is_hashed() && !len.is_multiple_of(BLOCK)
        {
            return Err(corrupt("content outside the partition"));
        }
        let cluster = Cluster {
            index: content.index,
            hashed: content.is_hashed(),
            at,
            len,
            view,
        };
        view += cluster.data_len();
        clusters.push(cluster);
    }
    let mut ranges: Vec<_> = clusters.iter().map(|c| (c.at, c.at + c.len)).collect();
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair[0].1 > pair[1].0)
        || clusters
            .iter()
            .map(|c| c.index)
            .collect::<BTreeSet<_>>()
            .len()
            != clusters.len()
        || !clusters
            .iter()
            .any(|c| c.index == 0 && !c.hashed && c.len >= header.fst.1.into())
    {
        return Err(corrupt("overlapping or missing contents"));
    }

    let mut disc = Disc {
        range: start..end,
        header: vec![0; header_len as usize],
        key,
        fst,
        clusters,
        tree: Tree::default(),
        entries: BTreeMap::new(),
    };
    raw.read_exact_at(&mut disc.header, start)?;
    read_tree(&mut disc, input)?;
    Ok(disc)
}

fn read_tree(disc: &mut Disc, input: usize) -> Result<()> {
    let mut dirs = HashMap::from([(0, String::new())]);
    // A long name can be repeated by many short entries.
    let mut path_bytes = 0;
    for item in plan::tree(&disc.fst) {
        let name = std::str::from_utf8(disc.fst.name(item.entry)?)
            .ok()
            .filter(|name| !matches!(*name, "" | "." | "..") && !name.contains(['/', '\\']))
            .ok_or_else(|| corrupt("invalid file name"))?;
        let path = format!("{}{name}", dirs[&item.parent]);
        path_bytes += path.len() as u64;
        if path_bytes > MAX_TABLE || disc.tree.dirs.contains(&path) {
            return Err(corrupt("too many or duplicate paths"));
        }
        if item.is_dir {
            if disc.tree.files.contains_key(&path) {
                return Err(corrupt("duplicate path"));
            }
            dirs.insert(item.entry, format!("{path}/"));
            disc.tree.dirs.insert(path);
            continue;
        }
        let (index, offset, len) = disc.fst.extent(item.entry);
        let at = match disc.cluster(index) {
            _ if len == 0 => 0,
            Some(c) if index != 0 && offset + len <= c.data_len() => c.view + offset,
            _ => return Err(corrupt(&format!("{path} outside its cluster"))),
        };
        let data = Data::Input {
            input,
            offset: at,
            len,
        };
        if disc.tree.files.insert(path.clone(), data).is_some() {
            return Err(corrupt("duplicate path"));
        }
        disc.entries.insert(path, item.entry);
    }
    Ok(())
}

/// The game partition's decrypted data, all clusters' end to end.
struct View<'a> {
    raw: &'a dyn ReadAt,
    disc: &'a Disc,
    pos: u64,
}

impl Seek for View<'_> {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        self.pos = match from {
            SeekFrom::Start(n) => Some(n),
            SeekFrom::Current(n) => self.pos.checked_add_signed(n),
            SeekFrom::End(_) => None,
        }
        .ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.pos)
    }
}

impl Read for View<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let i = self.disc.clusters.partition_point(|c| c.view <= self.pos);
        let cluster = &self.disc.clusters[i - 1];
        let at = self.pos - cluster.view;
        if at >= cluster.data_len() || buf.is_empty() {
            return Ok(0);
        }
        let key = &self.disc.key;
        let (skip, data) = if cluster.hashed {
            let index = at / DATA;
            let mut block = vec![0; BLOCK as usize];
            self.raw
                .read_exact_at(&mut block, cluster.at + index * BLOCK)
                .map_err(io::Error::other)?;
            let mut data = block.split_off(HASHES);
            cbc_decrypt(key, &mut [0; 16], &mut block);
            let hash = &block[index as usize % 16 * 20..][..20];
            cbc_decrypt(key, &mut hash[..16].try_into().unwrap(), &mut data);
            if Sha1::digest(&data).as_slice() != hash {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("block {index} of content {} fails its hash", cluster.index),
                ));
            }
            ((at % DATA) as usize, data)
        } else {
            let start = at & !15;
            let mut iv = raw_iv(self.raw, cluster, start).map_err(io::Error::other)?;
            let len = (at - start + buf.len() as u64)
                .next_multiple_of(16)
                .min(BLOCK)
                .min(cluster.len - start);
            let mut data = vec![0; len as usize];
            self.raw
                .read_exact_at(&mut data, cluster.at + start)
                .map_err(io::Error::other)?;
            cbc_decrypt(key, &mut iv, &mut data);
            ((at - start) as usize, data)
        };
        let n = buf.len().min(data.len() - skip);
        buf[..n].copy_from_slice(&data[skip..skip + n]);
        self.pos += n as u64;
        Ok(n)
    }
}

/// The IV of a raw cluster's stream from `at` on, a multiple of 16.
fn raw_iv(raw: &dyn ReadAt, cluster: &Cluster, at: u64) -> error::Result<[u8; 16]> {
    if at == 0 {
        return Ok(disc::block_iv(cluster.index, 0));
    }
    let mut iv = [0; 16];
    raw.read_exact_at(&mut iv, cluster.at + at - 16)?;
    Ok(iv)
}

/// A cluster to write again: its data, and the ranges of it that changed.
struct Edit<'a> {
    cluster: &'a Cluster,
    /// Its bytes on the disc, once changed.
    len: u64,
    data: Layout,
    changed: Vec<Range<u64>>,
}

impl<'a> Edit<'a> {
    /// `cluster`'s data with `writes`, by offset, zeros past its old end.
    fn new(cluster: &'a Cluster, len: u64, writes: BTreeMap<u64, Layout>) -> Self {
        let old = cluster.data_len();
        let new = match cluster.hashed {
            true => len / BLOCK * DATA,
            false => len,
        };
        let mut changed: Vec<_> = (writes.iter())
            .map(|(&offset, write)| offset..offset + write.len())
            .collect();
        if new > old {
            changed.push(old..new);
        }
        Self {
            cluster,
            len,
            data: Layout::overlay(cluster.view, old, new, writes),
            changed,
        }
    }

    fn encode(
        &self,
        raw: &Raw,
        key: &Key,
        views: &mut Sources,
        scratch: &mut Scratch,
        header: &mut [u8],
        progress: &mut dyn FnMut(u64),
    ) -> Result<Layout> {
        let mut plain = Image::new(&self.data, views.reborrow());
        match self.cluster.hashed {
            true => self.hashed(raw, key, &mut plain, scratch, header, progress),
            false => self.raw(raw, key, &mut plain, scratch, progress),
        }
    }

    fn original(&self, offset: u64, len: u64) -> Extent {
        Extent::Input {
            input: 0,
            offset: self.cluster.at + offset,
            len,
        }
    }

    /// CBC chains everything after the first change to it.
    fn raw(
        &self,
        raw: &Raw,
        key: &Key,
        plain: &mut Image,
        scratch: &mut Scratch,
        progress: &mut dyn FnMut(u64),
    ) -> Result<Layout> {
        let start = self.changed.iter().map(|r| r.start).min().unwrap_or(0) & !15;
        let mut iv = raw_iv(raw, self.cluster, start)?;
        let mut out = Layout::default();
        out.push(self.original(0, start));
        let mut at = start;
        let mut buf = vec![0; 1 << 20];
        while at < self.len {
            let n = (self.len - at).min(buf.len() as u64) as usize;
            plain.read_at(at, &mut buf[..n])?;
            encrypt(key, &mut iv, &mut buf[..n]);
            out.push(scratch.push(&buf[..n])?);
            progress(n as u64);
            at += n as u64;
        }
        Ok(out)
    }

    /// Every block repeats the hashes of the 16, 256 and 4096 it belongs to,
    /// so a change rewrites the hash areas of all 4096 blocks around it, but
    /// the data of its own block alone.
    fn hashed(
        &self,
        raw: &Raw,
        key: &Key,
        plain: &mut Image,
        scratch: &mut Scratch,
        header: &mut [u8],
        progress: &mut dyn FnMut(u64),
    ) -> Result<Layout> {
        let old = self.cluster.len / BLOCK;
        let blocks = self.len / BLOCK;
        let changed: BTreeSet<u64> = self
            .changed
            .iter()
            .filter(|r| !r.is_empty())
            .flat_map(|r| r.start / DATA..r.end.div_ceil(DATA))
            .collect();
        let area = |block: u64| -> Result<Vec<u8>> {
            let mut area = vec![0; HASHES];
            if block < old {
                raw.read_exact_at(&mut area, self.cluster.at + block * BLOCK)?;
                cbc_decrypt(key, &mut [0; 16], &mut area);
            }
            Ok(area)
        };
        let slot = |index: u64| index as usize % 16 * 20;

        let mut out = Layout::default();
        let mut data = vec![0; DATA as usize];
        for group in 0..blocks.div_ceil(GROUP) {
            let range = group * GROUP..((group + 1) * GROUP).min(blocks);
            let touched: Vec<u64> = changed.range(range.clone()).copied().collect();
            if touched.is_empty() {
                out.push(self.original(range.start * BLOCK, (range.end - range.start) * BLOCK));
                continue;
            }
            // Each level's hashes for the runs of 16 with a change, by run.
            let mut h0 = BTreeMap::<u64, Vec<u8>>::new();
            let mut h1 = BTreeMap::<u64, Vec<u8>>::new();
            let mut h2 = area(range.start)?[2 * LEVEL..3 * LEVEL].to_vec();
            let old_h3 = Sha1::digest(&h2);
            let mut stored = BTreeMap::new();
            for block in touched {
                plain.read_at(block * DATA, &mut data)?;
                let hash = Sha1::digest(&data);
                encrypt(key, &mut hash[..16].try_into().unwrap(), &mut data);
                stored.insert(block, scratch.push(&data)?);
                progress(DATA);
                let run = block / 16;
                if let std::collections::btree_map::Entry::Vacant(entry) = h0.entry(run) {
                    entry.insert(area(run * 16)?[..LEVEL].to_vec());
                }
                h0.get_mut(&run).unwrap()[slot(block)..][..20].copy_from_slice(&hash);
            }
            for (&run, hashes) in &h0 {
                if let std::collections::btree_map::Entry::Vacant(entry) = h1.entry(run / 16) {
                    entry.insert(area(run / 16 * 256)?[LEVEL..2 * LEVEL].to_vec());
                }
                h1.get_mut(&(run / 16)).unwrap()[slot(run)..][..20]
                    .copy_from_slice(&Sha1::digest(hashes));
            }
            for (&run, hashes) in &h1 {
                h2[slot(run)..][..20].copy_from_slice(&Sha1::digest(hashes));
            }
            // The partition's header lists every H3 hash, unencrypted.
            let mut listed = (0..header.len().saturating_sub(19))
                .filter(|&at| header[at..at + 20] == old_h3[..]);
            let (Some(at), None) = (listed.next(), listed.next()) else {
                return Err(Error::Unsupported(format!(
                    "content {}'s hash is not in the partition's header once",
                    self.cluster.index
                )));
            };
            header[at..at + 20].copy_from_slice(&Sha1::digest(&h2));
            for block in range {
                let mut area = area(block)?;
                if let Some(hashes) = h0.get(&(block / 16)) {
                    area[..LEVEL].copy_from_slice(hashes);
                }
                if let Some(hashes) = h1.get(&(block / 256)) {
                    area[LEVEL..2 * LEVEL].copy_from_slice(hashes);
                }
                area[2 * LEVEL..3 * LEVEL].copy_from_slice(&h2);
                encrypt(key, &mut [0; 16], &mut area);
                out.push(scratch.push(&area)?);
                out.push(
                    stored
                        .remove(&block)
                        .unwrap_or_else(|| self.original(block * BLOCK + HASHES as u64, DATA)),
                );
            }
        }
        Ok(out)
    }
}

/// The most data a cluster can grow to: no more H3 hashes than the partition's
/// header lists for it.
fn limit(cluster: &Cluster) -> u64 {
    match cluster.hashed {
        true => {
            let blocks = (cluster.len / BLOCK).next_multiple_of(GROUP);
            (blocks * DATA / SECTOR * SECTOR).max(cluster.data_len())
        }
        false => MAX_CLUSTER - SECTOR,
    }
}

fn raws<'a>(sources: &'a mut Sources<'_>) -> Vec<Raw<'a>> {
    (sources.inputs.iter_mut())
        .map(|input| Raw(RefCell::new(input.as_mut())))
        .collect()
}

fn discs(raws: &[Raw], lens: &[u64], keys: &[Key]) -> Result<Vec<Disc>> {
    (raws.iter().zip(lens).enumerate())
        .map(|(i, (raw, &len))| open(raw, i, len, keys))
        .collect()
}

/// The discs as their game partitions' decrypted data.
fn views<'a>(raws: &'a [Raw], discs: &'a [Disc], payload: Option<PathBuf>) -> Sources<'a> {
    let mut views = Sources {
        inputs: Vec::new(),
        payload,
    };
    for (raw, disc) in raws.iter().zip(discs) {
        views.inputs.push(Box::new(View { raw, disc, pos: 0 }));
    }
    views
}

/// `with` each input's files, and the sources their offsets are in.
pub(crate) fn trees(
    sources: &mut Sources,
    lens: &[u64],
    keys: &[Key],
    with: &mut WithTrees,
) -> Result<()> {
    let payload = sources.payload.clone();
    let raws = raws(sources);
    let discs = discs(&raws, lens, keys)?;
    let trees: Vec<Tree> = discs.iter().map(|disc| disc.tree.clone()).collect();
    with(&trees, &mut views(&raws, &discs, payload))
}

pub(crate) fn layout(
    recipe: &Recipe,
    sources: &mut Sources,
    lens: &[u64],
    progress: &mut dyn FnMut(u64),
    context: &mut Context,
) -> Result<Layout> {
    let payload = sources.payload.clone();
    let raws = raws(sources);
    let discs = discs(&raws, lens, context.options.wiiu_keys)?;
    let mut views = views(&raws, &discs, payload);
    if recipe
        .ops
        .iter()
        .any(|op| matches!(op, Op::Add { .. } | Op::Delete { .. }))
    {
        return Err(Error::Unsupported("adding or deleting Wii U files".into()));
    }
    let trees: Vec<Tree> = discs.iter().map(|disc| disc.tree.clone()).collect();
    let edited = trees[0]
        .clone()
        .apply(recipe, &trees, |file, source| match source {
            Some(data) => {
                crate::delta::apply(&mut views, &data.layout(), file, progress).map(Data::Patched)
            }
            None => Ok(Data::Payload {
                file: file.to_owned(),
                len: views.payload_len(file)?,
            }),
        })?;
    let base = &discs[0];
    if edited.files.keys().ne(base.tree.files.keys()) || edited.dirs != base.tree.dirs {
        return Err(Error::Unsupported(
            "a Wii U take must target existing paths".into(),
        ));
    }

    let mut changed = BTreeMap::<u16, Vec<(&String, usize, &Data)>>::new();
    for (path, data) in &edited.files {
        if *data != base.tree.files[path] {
            let entry = base.entries[path];
            let cluster = base.fst.extent(entry).0;
            changed
                .entry(cluster)
                .or_default()
                .push((path, entry, data));
        }
    }
    let original = |offset, len| Extent::Input {
        input: 0,
        offset,
        len,
    };
    if changed.is_empty() {
        let mut layout = Layout::default();
        layout.push(original(0, lens[0]));
        return Ok(layout);
    }

    let raw = &raws[0];
    let mut scratch = Scratch::new(context.options.scratch_file()?, lens.len());
    let table = base.cluster(0).expect("checked as the disc was opened");
    let mut fst_header = [0; 12];
    views.read_input(0, table.view, &mut fst_header)?;
    let unit = word(&fst_header, 4);
    let entries_at = 0x20 + 0x20 * word(&fst_header, 8);
    if unit == 0 {
        return Err(corrupt("no offset unit"));
    }
    let mut fst_writes = BTreeMap::new();
    let mut write_fst = |at: u64, words: [u64; 2]| -> Result<()> {
        let mut bytes = Vec::new();
        for word in words {
            let word = u32::try_from(word)
                .map_err(|_| Error::Unsupported("Wii U file or cluster too large".into()))?;
            bytes.extend_from_slice(&word.to_be_bytes());
        }
        let extents = vec![Extent::Bytes(bytes)];
        fst_writes.insert(at, Layout { extents });
        Ok(())
    };

    let mut header = base.header.clone();
    let mut free = Space::new(
        base.clusters
            .iter()
            .map(|c| (c.at, (c.at + c.len).next_multiple_of(SECTOR)))
            .collect(),
        base.range.start + header.len() as u64,
        base.range.end,
    );
    let mut pieces = Vec::new();
    for (index, files) in changed {
        let cluster = base
            .cluster(index)
            .filter(|_| index != 0)
            .ok_or_else(|| corrupt("file without a cluster"))?;
        let moved: BTreeSet<usize> = files.iter().map(|file| file.1).collect();
        // Entries hidden from the tree still hold their bytes.
        let used: Vec<_> = (0..base.fst.entries.len())
            .filter(|entry| !base.fst.entries[*entry].is_dir() && !moved.contains(entry))
            .map(|entry| base.fst.extent(entry))
            .filter(|&(other, _, len)| other == index && len > 0)
            .map(|(_, offset, len)| (offset, offset + len))
            .collect();
        let mut end = used.iter().map(|range| range.1).max().unwrap_or(0);
        let mut space = Space::new(used, 0, limit(cluster));
        let mut writes = BTreeMap::new();
        let mut pending = Vec::new();
        for file in files {
            let (_, entry, data) = file;
            let offset = base.fst.extent(entry).1;
            if data.is_empty() || space.take(offset, data.len()) {
                write_fst(
                    entries_at + 0x10 * entry as u64 + 4,
                    [offset / unit, data.len()],
                )?;
                if !data.is_empty() {
                    end = end.max(offset + data.len());
                    writes.insert(offset, data.layout());
                }
            } else {
                pending.push(file);
            }
        }
        // Largest first, smallest fitting hole first.
        pending.sort_by_key(|(_, _, data)| std::cmp::Reverse(data.len()));
        for (path, entry, data) in pending {
            let offset = space
                .fit(data.len(), unit)
                .ok_or_else(|| Error::Unsupported(format!("no space for {path} in its content")))?;
            write_fst(
                entries_at + 0x10 * entry as u64 + 4,
                [offset / unit, data.len()],
            )?;
            end = end.max(offset + data.len());
            writes.insert(offset, data.layout());
        }

        let (mut at, mut len) = (cluster.at, cluster.len);
        if end > cluster.data_len() {
            // The FST counts a cluster's data, not its hashes.
            let sectors = end.div_ceil(SECTOR);
            len = match cluster.hashed {
                true => (sectors * SECTOR).div_ceil(DATA) * BLOCK,
                false => sectors * SECTOR,
            };
            let old_end = (cluster.at + cluster.len).next_multiple_of(SECTOR);
            let new_end = (cluster.at + len).next_multiple_of(SECTOR);
            if !free.take(old_end, new_end - old_end) {
                at = free
                    .fit(len.next_multiple_of(SECTOR), SECTOR)
                    .ok_or_else(|| {
                        Error::Unsupported(format!(
                            "no space for content {index}, {len} bytes, in the partition"
                        ))
                    })?;
            }
            write_fst(
                0x20 + 0x20 * u64::from(index),
                [(at - base.range.start) / SECTOR, sectors],
            )?;
        }
        let edit = Edit::new(cluster, len, writes);
        let encoded = edit.encode(
            raw,
            &base.key,
            &mut views,
            &mut scratch,
            &mut header,
            progress,
        )?;
        pieces.push((at, encoded));
    }
    let edit = Edit::new(table, table.len, fst_writes);
    let encoded = edit.encode(
        raw,
        &base.key,
        &mut views,
        &mut scratch,
        &mut header,
        progress,
    )?;
    pieces.push((table.at, encoded));
    if header != base.header {
        let extents = vec![Extent::Bytes(header)];
        pieces.push((base.range.start, Layout { extents }));
    }

    pieces.sort_unstable_by_key(|piece| piece.0);
    let mut layout = Layout::default();
    let mut at = 0;
    for (offset, piece) in pieces {
        layout.push(original(at, offset - at));
        at = offset + piece.len();
        layout.append(piece);
    }
    layout.push(original(at, lens[0] - at));
    context.scratch = Some(scratch.file);
    Ok(layout)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `blocks` hashed blocks of `data`, written from nothing.
    fn cluster(data: &[u8], blocks: u64) -> (Vec<u8>, Vec<u8>) {
        let empty = Cluster {
            index: 1,
            hashed: true,
            at: 0,
            len: 0,
            view: 0,
        };
        let extents = vec![Extent::Bytes(data.to_vec())];
        let writes = BTreeMap::from([(0, Layout { extents })]);
        let header = Sha1::digest([0; LEVEL]).to_vec();
        encode(&empty, blocks * BLOCK, writes, &[], &[], header)
    }

    fn encode(
        cluster: &Cluster,
        len: u64,
        writes: BTreeMap<u64, Layout>,
        old: &[u8],
        plain: &[u8],
        mut header: Vec<u8>,
    ) -> (Vec<u8>, Vec<u8>) {
        let mut reader = io::Cursor::new(old);
        let raw = Raw(RefCell::new(&mut reader));
        let mut views = Sources {
            inputs: vec![Box::new(io::Cursor::new(plain))],
            payload: None,
        };
        let mut scratch = Scratch::new(tempfile::tempfile().unwrap(), 1);
        let layout = Edit::new(cluster, len, writes)
            .encode(
                &raw,
                &[7; 16],
                &mut views,
                &mut scratch,
                &mut header,
                &mut |_| {},
            )
            .unwrap();
        let mut sources = Sources {
            inputs: vec![Box::new(io::Cursor::new(old)), Box::new(scratch.file)],
            payload: None,
        };
        let mut bytes = Vec::new();
        let write = |b: &[u8]| {
            bytes.extend_from_slice(b);
            Ok(())
        };
        sources.stream(&layout.extents, write).unwrap();
        (bytes, header)
    }

    #[test]
    fn an_edit_across_hash_runs_gives_the_cluster_written_whole() {
        // More than 256 blocks, so that each hash level has several runs.
        let mut data: Vec<u8> = (0..300 * DATA as u32)
            .map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8)
            .collect();
        let (old, header) = cluster(&data, 300);
        let base = Cluster {
            index: 1,
            hashed: true,
            at: 0,
            len: 300 * BLOCK,
            view: 0,
        };
        // Two blocks of a run, one of another, and growth past the last.
        let mut writes = BTreeMap::new();
        let mut wanted = data.clone();
        wanted.resize(303 * DATA as usize, 0);
        for (at, len) in [(5 * DATA - 9, 20), (280 * DATA, 1), (300 * DATA - 3, 50)] {
            let bytes = vec![0xA5; len];
            wanted[at as usize..at as usize + len].copy_from_slice(&bytes);
            let extents = vec![Extent::Bytes(bytes)];
            writes.insert(at, Layout { extents });
        }
        let edited = encode(&base, 303 * BLOCK, writes, &old, &data, header);
        data = wanted;
        let whole = cluster(&data, 303);
        assert!(edited == whole);
    }
}
