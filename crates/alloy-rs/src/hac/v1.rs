//! Switch v1 edits the files of the NCAs in an NSP or in an XCI's secure
//! partition. It rebuilds the hashes above a change up to the NCA's name and
//! its entry in the CNMT, and leaves the NCAs' RSA signatures as they are.
//!
//! A RomFS file stays in its place when it fits, as most do, for the bytes
//! around it to stay the base's: sections are encrypted by position. An
//! ExeFS is small, and written again whole. A section that outgrows its room
//! moves to the end of the NCA, all but the largest, which the others make
//! way for.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::{self, Read, Seek, SeekFrom};
use std::ops::Range;
use std::rc::Rc;

use sha2::{Digest, Sha256};

use crate::ctr::v1::buckets;
use crate::layout::{ReadSeek, Scratch, hex};
use crate::space::Space;
use crate::switch::crypto::{ctr, xtsn};
use crate::switch::keys::Keys;
use crate::switch::nca::{self, HEADER_ENCRYPTED_SIZE, MEDIA_SIZE, NcaHeader};
use crate::switch::pfs0::{self, Pfs0Entry, Pfs0Reader};
use crate::switch::{ticket, xci};
use crate::tree::{Data, Tree};
use crate::{Context, Error, Extent, Image, Layout, Recipe, Result, Sources, WithTrees};

pub const VERSION: u32 = 1;

/// The hash tables of an IVFC cover blocks of this many bytes, and every
/// section starts on a multiple of it but the first.
const BLOCK: u64 = 0x4000;
const HASH: u64 = 32;
/// The hash levels above a RomFS.
const LEVELS: usize = 5;
/// More than any title's tables, and the bytes all its paths can take.
const MAX_TABLE: u64 = 256 << 20;
const MAX_MEMBERS: usize = 1 << 16;
const NONE: u32 = u32::MAX;
/// A CNMT's content entry: hash, id, size on 5 bytes, attributes, type.
const CONTENT: usize = 0x38;
/// The usable bytes of a card per gigabyte its header says it has.
const CARD_GIGABYTE: u64 = 0x3B80_0000;

fn corrupt(message: &str) -> Error {
    Error::Corrupt(format!("Switch image: {message}"))
}

fn word(bytes: &[u8], at: usize) -> u64 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()).into()
}

fn wide(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

fn put(bytes: &mut [u8], at: usize, value: &[u8]) {
    bytes[at..at + value.len()].copy_from_slice(value);
}

/// `value` on the 32 bits its field has.
fn narrow(value: u64) -> Result<[u8; 4]> {
    u32::try_from(value)
        .map(u32::to_le_bytes)
        .map_err(|_| Error::Unsupported("Switch file system too large".into()))
}

fn bytes(bytes: Vec<u8>) -> Layout {
    Layout {
        extents: vec![Extent::Bytes(bytes)],
    }
}

/// `len` bytes at `offset`, all within `outer`.
fn within(outer: &Range<u64>, offset: u64, len: u64) -> Result<Range<u64>> {
    let start = outer.start.checked_add(offset);
    let end = start.and_then(|start| start.checked_add(len));
    match (start, end) {
        (Some(start), Some(end)) if end <= outer.end => Ok(start..end),
        _ => Err(corrupt("range out of bounds")),
    }
}

/// The key of a stretch of the image, and what its counter starts with.
#[derive(Clone)]
struct Cipher {
    /// The NCA's start, which counters count from.
    base: u64,
    key: [u8; 16],
    nonce: [u8; 16],
}

impl Cipher {
    /// Encrypt or decrypt `buf`, at `offset` of the image.
    fn apply(&self, offset: u64, buf: &mut [u8]) {
        ctr::keystream_xor(&self.key, &self.nonce, offset - self.base, buf);
    }
}

/// Each decrypted section's start, with its end and cipher.
type Ciphers = Rc<RefCell<BTreeMap<u64, (u64, Cipher)>>>;

/// An input with its editable sections decrypted, at the offsets the
/// encrypted ones have.
struct View<'a> {
    raw: Rc<RefCell<&'a mut dyn ReadSeek>>,
    ciphers: Ciphers,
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
        let ciphers = self.ciphers.borrow();
        let cipher = (ciphers.range(..=self.pos).next_back())
            .filter(|(_, (end, _))| self.pos < *end)
            .map(|(_, (end, cipher))| (*end, cipher));
        let end = match cipher {
            Some((end, _)) => Some(end),
            None => (ciphers.range(self.pos + 1..).next()).map(|(start, _)| *start),
        };
        let len = end.map_or(buf.len() as u64, |end| {
            (end - self.pos).min(buf.len() as u64)
        });
        let buf = &mut buf[..len as usize];
        let mut raw = self.raw.borrow_mut();
        raw.seek(SeekFrom::Start(self.pos))?;
        let n = raw.read(buf)?;
        if let Some((_, cipher)) = cipher {
            cipher.apply(self.pos, &mut buf[..n]);
        }
        self.pos += n as u64;
        Ok(n)
    }
}

/// A PFS0 behind a table of its blocks' hashes.
struct Pfs {
    block: u64,
    /// The table and the PFS0, from the section's start.
    table: Range<u64>,
    data: Range<u64>,
    /// Its files' names in order, and the size of its string table.
    names: Vec<String>,
    strings: usize,
}

/// A RomFS behind six levels, each the hashes of the next one's blocks.
struct Rom {
    /// The levels, the last the RomFS, from the section's start.
    levels: [Range<u64>; LEVELS + 1],
    header: Vec<u8>,
    file_meta: Vec<u8>,
    /// Folders and files as the tables list them, each with its path from
    /// the RomFS and the offset of its entry.
    dirs: Vec<(String, usize)>,
    files: Vec<(String, usize)>,
}

enum Fs {
    Pfs(Pfs),
    Rom(Box<Rom>),
}

struct Section {
    /// Where it is in the NCA.
    range: Range<u64>,
    /// Its folder and file system, or none when it is kept as it is.
    fs: Option<(String, Fs)>,
    cipher: Cipher,
}

struct Nca {
    /// Its container's entry.
    member: usize,
    header: Vec<u8>,
    sections: [Option<Section>; 4],
}

/// Where a container is, with its members' offsets on the image.
struct Container {
    start: u64,
    /// The end of its header, as members' offsets count from.
    data: u64,
    entries: Vec<Pfs0Entry>,
}

struct Title {
    /// An XCI's card header and root, a NSP having neither.
    card: Option<(u64, Container)>,
    container: Container,
    ncas: Vec<Nca>,
    tree: Tree,
}

fn read(sources: &mut Sources, input: usize, range: Range<u64>) -> Result<Vec<u8>> {
    let len = range.end - range.start;
    if len > MAX_TABLE {
        return Err(corrupt("table too large"));
    }
    let mut buf = vec![0; len as usize];
    sources.read_input(input, range.start, &mut buf)?;
    Ok(buf)
}

/// A header-sized count, read before its table is allocated.
fn check_count(sources: &mut Sources, input: usize, at: u64) -> Result<()> {
    let head = read(sources, input, at..at + 16)?;
    if word(&head, 4) > MAX_MEMBERS as u64 || word(&head, 8) > MAX_TABLE {
        return Err(corrupt("too many members"));
    }
    Ok(())
}

fn container(sources: &mut Sources, input: usize, start: u64, hashed: bool) -> Result<Container> {
    check_count(sources, input, start)?;
    let reader = &mut sources.inputs[input];
    let (data, entries) = if hashed {
        let entries = xci::read_hfs0(reader, start)?;
        reader.seek(SeekFrom::Start(start + 8))?;
        let mut strings = [0; 4];
        reader.read_exact(&mut strings)?;
        let header = 16 + 0x40 * entries.len() as u64 + u64::from(u32::from_le_bytes(strings));
        (start + header, entries)
    } else {
        reader.seek(SeekFrom::Start(start))?;
        let mut pfs = Pfs0Reader::new(reader)?;
        for entry in &mut pfs.entries {
            entry.offset = (entry.offset.checked_add(start))
                .filter(|offset| offset.checked_add(entry.size).is_some())
                .ok_or_else(|| corrupt("member out of bounds"))?;
        }
        (start + pfs.header_size, pfs.entries)
    };
    let mut ranges: Vec<_> = (entries.iter())
        .map(|entry| (entry.offset, entry.offset + entry.size))
        .collect();
    ranges.sort_unstable();
    if ranges.windows(2).any(|pair| pair[0].1 > pair[1].0) {
        return Err(corrupt("overlapping members"));
    }
    Ok(Container {
        start,
        data,
        entries,
    })
}

/// An input's NCAs and files. `sources` reads it decrypted as soon as a
/// section's cipher is in `ciphers`.
fn open(
    sources: &mut Sources,
    input: usize,
    len: u64,
    keys: Option<&Keys>,
    ciphers: &Ciphers,
) -> Result<Title> {
    let keys = keys.ok_or_else(|| Error::WrongSource("missing key: prod.keys".into()))?;
    let header_key = keys.header_key()?;
    let mut magic = [0; 4];
    sources.read_input(input, 0, &mut magic)?;
    let (card, container) = if &magic == pfs0::PFS0_MAGIC {
        (None, container(sources, input, 0, false)?)
    } else {
        let card = xci::card_offset(&mut sources.inputs[input])?;
        let root = xci::root_offset(&mut sources.inputs[input], card)?;
        let root = container(sources, input, root, true)?;
        let secure = (root.entries.iter())
            .find(|entry| entry.name == "secure")
            .ok_or_else(|| corrupt("no secure partition"))?
            .offset;
        let secure = container(sources, input, secure, true)?;
        (Some((card, root)), secure)
    };
    if end(&container) > len {
        return Err(corrupt("truncated members"));
    }

    let mut title_keys = BTreeMap::new();
    for entry in &container.entries {
        if entry.name.ends_with(".tik") {
            let range = entry.offset..entry.offset + entry.size;
            title_keys.extend(ticket::parse_ticket(&read(sources, input, range)?));
        }
    }

    let mut title = Title {
        card,
        container,
        ncas: Vec::new(),
        tree: Tree::default(),
    };
    for (member, entry) in title.container.entries.iter().enumerate() {
        if !entry.name.ends_with(".nca") || entry.size < HEADER_ENCRYPTED_SIZE as u64 {
            continue;
        }
        let whole = entry.offset..entry.offset + entry.size;
        let head = whole.start..whole.start + HEADER_ENCRYPTED_SIZE as u64;
        let mut header = read(sources, input, head)?;
        nca::decrypt_header_bytes(&header_key, &mut header);
        let rights: [u8; 16] = header[0x230..0x240].try_into().unwrap();
        let title_key =
            (title_keys.get(&rights).copied()).or_else(|| keys.title_key_by_rights(&hex(&rights)));
        let parsed = NcaHeader::parse(&header, keys, title_key.as_ref())?;
        // The console's own titles have key areas of their own.
        let known =
            parsed.magic == *b"NCA3" && (parsed.key_index == 0 || parsed.has_title_rights());
        let mut nca = Nca {
            member,
            sections: Default::default(),
            header,
        };
        for (i, table) in parsed.section_tables.iter().enumerate() {
            if table.end_offset <= table.offset {
                continue;
            }
            let range = table.offset..table.end_offset;
            if range.start < HEADER_ENCRYPTED_SIZE as u64 || range.end > entry.size {
                return Err(corrupt("section outside its NCA"));
            }
            let cipher = Cipher {
                base: entry.offset,
                key: parsed.title_key_dec,
                nonce: nca::section_counter(&nca.header, i),
            };
            let fs = &nca.header[nca::fs_header_offset(i)..][..0x200];
            // Patches, sparse and compressed sections and hashes of other
            // kinds need more than their own bytes to read.
            let plain = known
                && fs[4] == 3
                && fs[5] == 0
                && fs[0x100..0x140].iter().all(|&b| b == 0)
                && fs[0x148..0x1A0].iter().all(|&b| b == 0);
            let on_image = whole.start + range.start..whole.start + range.end;
            let name = match (fs[2], fs[3], nca.header[0x205], i) {
                (0, 3, ..) => "romfs",
                (1, 2, nca::CONTENT_PROGRAM, 0) => "exefs",
                (1, 2, ..) => "pfs0",
                _ => "",
            };
            let mut listed = None;
            if plain && !name.is_empty() {
                (ciphers.borrow_mut()).insert(on_image.start, (on_image.end, cipher.clone()));
                let root = format!("{}/{name}", entry.name);
                if title.tree.dirs.contains(&root) {
                    return Err(Error::Unsupported("NCA with two sections alike".into()));
                }
                listed = section(sources, input, &on_image, fs, &root, &mut title.tree)?
                    .map(|fs| (root, fs));
            }
            nca.sections[i] = Some(Section {
                range,
                fs: listed,
                cipher,
            });
        }
        let mut ranges: Vec<_> = (nca.sections.iter().flatten())
            .map(|s| (s.range.start, s.range.end))
            .collect();
        ranges.sort_unstable();
        if ranges.windows(2).any(|pair| pair[0].1 > pair[1].0) {
            return Err(corrupt("overlapping sections"));
        }
        title.ncas.push(nca);
    }
    Ok(title)
}

/// The file system of the section at `on`, its files added to `tree` under
/// `root`. None when its hashes are not laid out as expected, or its top
/// ones do not match, as under a wrong title key.
fn section(
    sources: &mut Sources,
    input: usize,
    on: &Range<u64>,
    fs: &[u8],
    root: &str,
    tree: &mut Tree,
) -> Result<Option<Fs>> {
    if fs[2] == 1 {
        let block = word(fs, 0x28);
        if word(fs, 0x2C) != 2 || block == 0 || block > MAX_TABLE {
            return Ok(None);
        }
        let table = within(on, wide(fs, 0x30), wide(fs, 0x38))?;
        let data = within(on, wide(fs, 0x40), wide(fs, 0x48))?;
        let top = read(sources, input, table.clone())?;
        if Sha256::digest(&top)[..] != fs[8..0x28] || table.end > data.start {
            return Ok(None);
        }
        let pfs = container(sources, input, data.start, false)?;
        add_root(tree, root);
        let mut names = Vec::new();
        for entry in pfs.entries {
            let at = entry.offset - data.start;
            let range = within(&data, at, entry.size)?;
            add(tree, input, format!("{root}/{}", entry.name), range)?;
            names.push(entry.name);
        }
        return Ok(Some(Fs::Pfs(Pfs {
            block,
            strings: (pfs.data - data.start) as usize - 16 - 0x18 * names.len(),
            names,
            table: table.start - on.start..table.end - on.start,
            data: data.start - on.start..data.end - on.start,
        })));
    }

    if &fs[8..12] != b"IVFC" || word(fs, 0x14) != LEVELS as u64 + 2 {
        return Ok(None);
    }
    let mut levels: [Range<u64>; LEVELS + 1] = Default::default();
    for (i, level) in levels.iter_mut().enumerate() {
        let at = 0x18 + 24 * i;
        if 1 << word(fs, at + 16).min(63) != BLOCK {
            return Ok(None);
        }
        let range = within(on, wide(fs, at), wide(fs, at + 8))?;
        *level = range.start - on.start..range.end - on.start;
    }
    // Each hash level covers the next, anywhere: an edit moves those that
    // outgrow their room past the data.
    let covered = levels.windows(2).all(|pair| {
        let blocks = (pair[1].end - pair[1].start).div_ceil(BLOCK);
        blocks * HASH <= pair[0].end - pair[0].start
    });
    let mut apart: Vec<_> = levels.iter().map(|l| (l.start, l.end)).collect();
    apart.sort_unstable();
    let expected = covered && apart.windows(2).all(|pair| pair[0].1 <= pair[1].0);
    let on_image = |range: &Range<u64>| on.start + range.start..on.start + range.end;
    if !expected
        || Sha256::digest(read(sources, input, on_image(&levels[0]))?)[..] != fs[0xC8..0xE8]
    {
        return Ok(None);
    }
    let data = on_image(&levels[LEVELS]);
    let header = read(sources, input, within(&data, 0, 0x50)?)?;
    let mut table = |at: usize| -> Result<Vec<u8>> {
        let range = within(&data, wide(&header, at), wide(&header, at + 8))?;
        read(sources, input, range)
    };
    let (dir_meta, file_meta) = (table(0x18)?, table(0x38)?);
    // The builder replaces the hash tables, or leaves them where they are.
    for at in [8, 0x28] {
        within(&data, wide(&header, at), wide(&header, at + 8))?;
    }
    let bodies = within(&data, wide(&header, 0x48), 0)?.start..data.end;

    add_root(tree, root);
    let mut paths = BTreeMap::from([(0, String::new())]);
    let mut dirs = vec![(String::new(), 0)];
    let mut path_bytes = 0;
    for entry in entries(&dir_meta, 0x18) {
        let (at, name) = entry?;
        if at == 0 {
            continue;
        }
        // The builder's own tables, as Nintendo's, list a folder after its
        // parent.
        let parent = paths
            .get(&(word(&dir_meta, at) as usize))
            .ok_or_else(|| corrupt("folder before its parent"))?;
        let path = format!("{parent}/{name}");
        path_bytes += path.len() as u64;
        if path_bytes > MAX_TABLE || !tree.dirs.insert(format!("{root}{path}")) {
            return Err(corrupt("duplicate folder"));
        }
        paths.insert(at, path.clone());
        dirs.push((path, at));
    }
    let mut files = Vec::new();
    for entry in entries(&file_meta, 0x20) {
        let (at, name) = entry?;
        let parent = paths
            .get(&(word(&file_meta, at) as usize))
            .ok_or_else(|| corrupt("file without a folder"))?;
        let path = format!("{parent}/{name}");
        path_bytes += path.len() as u64;
        if path_bytes > MAX_TABLE {
            return Err(corrupt("too many paths"));
        }
        let (offset, len) = (wide(&file_meta, at + 8), wide(&file_meta, at + 0x10));
        add(
            tree,
            input,
            format!("{root}{path}"),
            within(&bodies, offset, len)?,
        )?;
        files.push((path, at));
    }
    Ok(Some(Fs::Rom(Box::new(Rom {
        levels,
        header,
        file_meta,
        dirs,
        files,
    }))))
}

fn add_root(tree: &mut Tree, root: &str) {
    if let Some((nca, _)) = root.split_once('/') {
        tree.dirs.insert(nca.into());
    }
    tree.dirs.insert(root.into());
}

fn add(tree: &mut Tree, input: usize, path: String, on: Range<u64>) -> Result<()> {
    let name = path.rsplit('/').next().unwrap_or_default();
    if matches!(name, "" | "." | "..") || name.contains('\\') || tree.files.contains_key(&path) {
        return Err(corrupt("invalid or duplicate file name"));
    }
    let data = Data::Input {
        input,
        offset: on.start,
        len: on.end - on.start,
    };
    tree.insert(path, data)
}

/// Each entry of a RomFS table, its offset and name: `fixed` bytes, the last
/// four the name's length, then the name on 4 bytes.
fn entries(table: &[u8], fixed: usize) -> impl Iterator<Item = Result<(usize, &str)>> {
    let mut at = 0;
    std::iter::from_fn(move || {
        if at >= table.len() {
            return None;
        }
        let start = at;
        let entry = (|| {
            let name = start + fixed;
            let len = word(table.get(name - 4..name)?, 0) as usize;
            let bytes = table.get(name..name.checked_add(len)?)?;
            at = name + len.next_multiple_of(4);
            let text = std::str::from_utf8(bytes).ok()?;
            let root = fixed == 0x18 && start == 0;
            (root || !matches!(text, "" | "." | "..") && !text.contains(['/', '\\']))
                .then_some(text)
        })();
        match entry {
            Some(name) => Some(Ok((start, name))),
            None => {
                at = table.len();
                Some(Err(corrupt("invalid name")))
            }
        }
    })
}

/// A section to write: its bytes decrypted, and its header.
struct Built {
    plain: Layout,
    fs: Vec<u8>,
}

/// How long a section `len` bytes long is, once its data ends at `end`.
fn grown(len: u64, end: u64) -> u64 {
    match end <= len {
        true => len,
        false => end.next_multiple_of(BLOCK),
    }
}

/// The SHA-256 of each block of `len` bytes at `indexes`, zeros after the
/// data's end when `padded`.
fn hash_blocks(
    data: &Layout,
    block: u64,
    padded: bool,
    indexes: impl Iterator<Item = u64>,
    views: &mut Sources,
    progress: &mut dyn FnMut(u64),
) -> Result<Vec<(u64, [u8; 32])>> {
    let len = data.len();
    let mut image = Image::new(data, views.reborrow());
    let mut buf = vec![0; block as usize];
    let mut hashes = Vec::new();
    for index in indexes {
        let n = (len - index * block).min(block) as usize;
        image.read_at(index * block, &mut buf[..n])?;
        buf[n..].fill(0);
        let end = if padded { buf.len() } else { n };
        hashes.push((index, Sha256::digest(&buf[..end]).into()));
        progress(n as u64);
    }
    Ok(hashes)
}

/// The PFS0 holding `files`, its base's in their order then new ones, and the
/// table of its hashes.
fn build_pfs(
    pfs: &Pfs,
    base: u64,
    len: u64,
    mut fs: Vec<u8>,
    mut files: BTreeMap<&str, &Data>,
    views: &mut Sources,
    progress: &mut dyn FnMut(u64),
) -> Result<Built> {
    let mut order: Vec<(&str, &Data)> = Vec::new();
    for name in &pfs.names {
        order.extend(files.remove_entry(name.as_str()));
    }
    let same = order.len() == pfs.names.len() && files.is_empty();
    order.extend(files);
    let names: Vec<&str> = order.iter().map(|file| file.0).collect();
    let strings = match same {
        true => pfs.strings,
        false => pfs0::padded_string_table_size(&names),
    };
    let mut at = (16 + 0x18 * order.len() + strings) as u64;
    let mut listed = Vec::new();
    let mut data = Layout::default();
    for (name, file) in &order {
        listed.push((name.to_string(), at, file.len()));
        at += file.len();
        data.append(file.layout());
    }
    let mut whole = bytes(pfs0::build_header(&listed, strings));
    whole.append(data);

    let blocks = 0..whole.len().div_ceil(pfs.block);
    let table: Vec<u8> = hash_blocks(&whole, pfs.block, false, blocks, views, progress)?
        .into_iter()
        .flat_map(|(_, hash)| hash)
        .collect();
    let table_end = pfs.table.start + table.len() as u64;
    let data_start = match table_end <= pfs.data.start {
        true => pfs.data.start,
        false => table_end.next_multiple_of(BLOCK),
    };
    put(&mut fs, 8, &Sha256::digest(&table));
    put(&mut fs, 0x38, &(table.len() as u64).to_le_bytes());
    put(&mut fs, 0x40, &data_start.to_le_bytes());
    put(&mut fs, 0x48, &whole.len().to_le_bytes());
    let end = data_start + whole.len();
    let writes = BTreeMap::from([(pfs.table.start, bytes(table)), (data_start, whole)]);
    Ok(Built {
        plain: Layout::overlay(base, len, grown(len, end), writes),
        fs,
    })
}

/// A RomFS's hash and entry tables, each folder and file by its path from the
/// RomFS, a file with its offset and length. Entries go in the order given.
struct Tables {
    dir_hash: Vec<u8>,
    dir_meta: Vec<u8>,
    file_hash: Vec<u8>,
    file_meta: Vec<u8>,
}

fn tables(dirs: &[&str], files: &[(&str, u64, u64)]) -> Result<Tables> {
    fn hash(parent: u32, name: &str) -> usize {
        (name.bytes()).fold(parent ^ 123456789, |hash, byte| {
            hash.rotate_right(5) ^ u32::from(byte)
        }) as usize
    }
    /// Each entry's offset: `fixed` bytes and its name.
    fn offsets<'a>(
        paths: impl Iterator<Item = &'a str>,
        fixed: usize,
    ) -> Result<(Vec<u32>, usize)> {
        let mut at = 0;
        let mut offsets = Vec::new();
        for path in paths {
            offsets.push(u32::from_le_bytes(narrow(at as u64)?));
            let name = path.rsplit('/').next().unwrap_or_default();
            at += fixed + name.len().next_multiple_of(4);
        }
        Ok((offsets, at))
    }
    let (dir_at, dir_len) = offsets(dirs.iter().copied(), 0x18)?;
    let (file_at, file_len) = offsets(files.iter().map(|file| file.0), 0x20)?;
    let by_path: HashMap<&str, u32> = dirs.iter().copied().zip(dir_at.iter().copied()).collect();
    let split = |path: &'_ str| -> (u32, usize) {
        match path.rfind('/') {
            Some(at) => (by_path[&path[..at]], at + 1),
            // The root is its own parent.
            None => (0, 0),
        }
    };

    let mut dir_hash = vec![NONE; buckets(dirs.len())];
    let mut file_hash = vec![NONE; buckets(files.len())];
    let mut dir_meta = vec![0; dir_len];
    let mut file_meta = vec![0; file_len];
    // Backwards, for each list to link in order.
    let mut first_dir = HashMap::<u32, u32>::new();
    let mut first_file = HashMap::<u32, u32>::new();
    let link =
        |firsts: &mut HashMap<u32, u32>, parent, at| firsts.insert(parent, at).unwrap_or(NONE);
    for (&(path, offset, len), &at) in files.iter().zip(&file_at).rev() {
        let (parent, name) = split(path);
        let entry = &mut file_meta[at as usize..];
        put(entry, 0, &parent.to_le_bytes());
        put(entry, 4, &link(&mut first_file, parent, at).to_le_bytes());
        put(entry, 8, &offset.to_le_bytes());
        put(entry, 0x10, &len.to_le_bytes());
        put(
            entry,
            0x1C,
            &(path.len() as u32 - name as u32).to_le_bytes(),
        );
        put(entry, 0x20, &path.as_bytes()[name..]);
    }
    for (&path, &at) in dirs.iter().zip(&dir_at).rev() {
        let (parent, name) = split(path);
        let sibling = match path {
            "" => NONE,
            _ => link(&mut first_dir, parent, at),
        };
        put(&mut dir_meta[at as usize..], 4, &sibling.to_le_bytes());
        let entry = &mut dir_meta[at as usize..];
        put(entry, 0, &parent.to_le_bytes());
        put(
            entry,
            0x14,
            &(path.len() as u32 - name as u32).to_le_bytes(),
        );
        put(entry, 0x18, &path.as_bytes()[name..]);
    }
    let first = |firsts: &HashMap<u32, u32>, at| firsts.get(&at).copied().unwrap_or(NONE);
    let chain = |table: &mut Vec<u32>, meta: &mut Vec<u8>, field: usize, path: &str, at: u32| {
        let (parent, name) = split(path);
        let bucket = hash(parent, &path[name..]) % table.len();
        put(
            &mut meta[at as usize..],
            field,
            &table[bucket].to_le_bytes(),
        );
        table[bucket] = at;
    };
    for (path, &at) in dirs.iter().zip(&dir_at) {
        put(
            &mut dir_meta[at as usize..],
            8,
            &first(&first_dir, at).to_le_bytes(),
        );
        put(
            &mut dir_meta[at as usize..],
            12,
            &first(&first_file, at).to_le_bytes(),
        );
        chain(&mut dir_hash, &mut dir_meta, 0x10, path, at);
    }
    for (file, &at) in files.iter().zip(&file_at) {
        chain(&mut file_hash, &mut file_meta, 0x18, file.0, at);
    }
    let bytes = |table: Vec<u32>| table.into_iter().flat_map(u32::to_le_bytes).collect();
    Ok(Tables {
        dir_hash: bytes(dir_hash),
        dir_meta,
        file_hash: bytes(file_hash),
        file_meta,
    })
}

/// The files and folders of `tree` in `root`, at any depth.
fn under<'a>(tree: &'a Tree, root: &str) -> (Vec<(&'a String, &'a Data)>, Vec<&'a String>) {
    let prefix = format!("{root}/");
    let files = (tree.files.range(prefix.clone()..))
        .take_while(|(path, _)| path.starts_with(&prefix))
        .collect();
    let dirs = (tree.dirs.range(prefix.clone()..))
        .take_while(|path| path.starts_with(&prefix))
        .collect();
    (files, dirs)
}

/// The RomFS at `at` of the image with `edited`'s files for `base`'s, its
/// folder `root`.
fn romfs(rom: &Rom, at: u64, root: &str, base: &Tree, edited: &Tree) -> Result<Layout> {
    let old = rom.levels[LEVELS].end - rom.levels[LEVELS].start;
    let bodies = wide(&rom.header, 0x48);
    let (files, dirs) = under(edited, root);
    let same = files.len() == rom.files.len()
        && dirs.len() == rom.dirs.len() - 1
        && files.iter().all(|(path, _)| base.files.contains_key(*path))
        && dirs.iter().all(|path| base.dirs.contains(*path));

    let table = |field: usize| {
        let start = wide(&rom.header, field);
        (start, start + wide(&rom.header, field + 8))
    };
    let mut used = Vec::new();
    if same {
        used.extend([8, 0x18, 0x28, 0x38].map(table));
    }
    let offset_of = |data: &Data| match data {
        Data::Input { offset, .. } => offset - at,
        _ => bodies,
    };
    let mut places = BTreeMap::<&str, (u64, u64)>::new();
    let mut changed = Vec::new();
    for (path, data) in files {
        let was = base.files.get(path);
        if was == Some(data) {
            let offset = offset_of(data);
            used.push((offset, offset + data.len()));
            places.insert(&path[root.len()..], (offset, data.len()));
        } else {
            changed.push((path, data, was.map(offset_of)));
        }
    }
    let mut space = Space::new(used, bodies.max(rom.header.len() as u64), u64::MAX / 2);
    let mut writes = BTreeMap::new();
    let mut pending = Vec::new();
    for (path, data, was) in changed {
        match was {
            _ if data.is_empty() => {
                places.insert(&path[root.len()..], (bodies, 0));
            }
            Some(offset) if space.take(offset, data.len()) => {
                writes.insert(offset, data.layout());
                places.insert(&path[root.len()..], (offset, data.len()));
            }
            _ => pending.push((path, data)),
        }
    }
    // Largest first, smallest gap first, the last the end of the RomFS.
    pending.sort_by_key(|(_, data)| std::cmp::Reverse(data.len()));
    let full = || Error::Unsupported("Switch file system too large".into());
    for (path, data) in pending {
        let offset = space.fit(data.len(), 16).ok_or_else(full)?;
        writes.insert(offset, data.layout());
        places.insert(&path[root.len()..], (offset, data.len()));
    }

    if same {
        let mut meta = rom.file_meta.clone();
        for (path, at) in &rom.files {
            let (offset, len) = places[path.as_str()];
            // An empty file's offset, where nothing is, stays the base's.
            if len > 0 || wide(&meta, at + 0x10) > 0 {
                put(&mut meta, at + 8, &(offset - bodies).to_le_bytes());
                put(&mut meta, at + 0x10, &len.to_le_bytes());
            }
        }
        writes.insert(table(0x38).0, bytes(meta));
    } else {
        let mut dir_paths: BTreeSet<&str> = dirs.iter().map(|path| &path[root.len()..]).collect();
        let mut dir_order = vec![""];
        for (path, _) in &rom.dirs[1..] {
            dir_order.extend(dir_paths.take(path.as_str()));
        }
        dir_order.extend(dir_paths);
        let mut file_order = Vec::new();
        for (path, _) in &rom.files {
            file_order.extend(places.remove_entry(path.as_str()));
        }
        file_order.extend(places);
        let files: Vec<_> = (file_order.into_iter())
            .map(|(path, (offset, len))| (path, offset - bodies, len))
            .collect();
        let built = tables(&dir_order, &files)?;
        let parts = [
            built.dir_hash,
            built.dir_meta,
            built.file_hash,
            built.file_meta,
        ];
        let len = parts.iter().map(|part| part.len() as u64).sum();
        let mut at = space.fit(len, 16).ok_or_else(full)?;
        let mut header = rom.header.clone();
        for (field, part) in [8, 0x18, 0x28, 0x38].into_iter().zip(parts) {
            put(&mut header, field, &at.to_le_bytes());
            put(&mut header, field + 8, &(part.len() as u64).to_le_bytes());
            let start = at;
            at += part.len() as u64;
            writes.insert(start, bytes(part));
        }
        writes.insert(0, bytes(header));
    }
    let end = (writes.iter())
        .map(|(offset, write)| offset + write.len())
        .max()
        .unwrap_or(0);
    // No writes over nothing: two empty tables would share an offset.
    writes.retain(|_, write| !write.is_empty());
    Ok(Layout::overlay(at, old, end.max(old), writes))
}

/// The section of a RomFS changed to `data`, `base` its start on the image.
/// Only the blocks that changed are hashed.
fn build_rom(
    rom: &Rom,
    base: u64,
    len: u64,
    mut fs: Vec<u8>,
    data: Layout,
    views: &mut Sources,
    progress: &mut dyn FnMut(u64),
) -> Result<Built> {
    let at = base + rom.levels[LEVELS].start;
    let mut dirty = BTreeSet::new();
    let mut pos = 0;
    for extent in &data.extents {
        let kept = matches!(extent, Extent::Input { input: 0, offset, .. } if *offset == at + pos);
        let end = pos + extent.len();
        if !kept {
            dirty.extend(pos / BLOCK..end.div_ceil(BLOCK));
        }
        pos = end;
    }
    let data_len = pos;
    let mut hashes = hash_blocks(&data, BLOCK, true, dirty.into_iter(), views, progress)?;

    let mut writes = BTreeMap::from([(rom.levels[LEVELS].start, data)]);
    let start_of_data = rom.levels[LEVELS].start;
    let end_of_data = start_of_data + data_len;
    let mut end = (rom.levels.iter().map(|level| level.end)).fold(end_of_data, u64::max);
    let mut blocks = data_len.div_ceil(BLOCK);
    put(&mut fs, 0x18 + 24 * LEVELS + 8, &data_len.to_le_bytes());
    for (k, level) in rom.levels[..LEVELS].iter().enumerate().rev() {
        let on_image = base + level.start..base + level.end;
        let mut table = read(views, 0, on_image)?;
        let old = table.len() as u64;
        let new = old.max((blocks * HASH).next_multiple_of(BLOCK));
        table.resize(new as usize, 0);
        let mut dirty: BTreeSet<u64> = (old / BLOCK..new.div_ceil(BLOCK)).collect();
        for (index, hash) in hashes {
            put(&mut table, (index * HASH) as usize, &hash);
            dirty.insert(index * HASH / BLOCK);
        }
        let clear = level.end <= start_of_data || level.start >= end_of_data;
        let start = match new <= old && clear {
            true => level.start,
            false => end.next_multiple_of(BLOCK),
        };
        end = end.max(start + new);
        blocks = new.div_ceil(BLOCK);
        put(&mut fs, 0x18 + 24 * k, &start.to_le_bytes());
        put(&mut fs, 0x18 + 24 * k + 8, &new.to_le_bytes());
        let table = bytes(table);
        hashes = hash_blocks(&table, BLOCK, true, dirty.into_iter(), views, &mut |_| {})?;
        if k == 0 {
            let Extent::Bytes(top) = &table.extents[0] else {
                unreachable!("bytes made one extent");
            };
            put(&mut fs, 0xC8, &Sha256::digest(top));
        }
        writes.insert(start, table);
    }
    Ok(Built {
        plain: Layout::overlay(base, len, grown(len, end), writes),
        fs,
    })
}

/// `plain` encrypted for `at` on the image, what did not change left as the
/// input has it.
fn seal(
    plain: &Layout,
    cipher: &Cipher,
    at: u64,
    views: &mut Sources,
    scratch: &mut Scratch,
    progress: &mut dyn FnMut(u64),
) -> Result<Layout> {
    let mut sealed = Layout::default();
    let mut pos = at;
    for extent in &plain.extents {
        if matches!(extent, Extent::Input { input: 0, offset, .. } if *offset == pos) {
            sealed.push(extent.clone());
            pos += extent.len();
            continue;
        }
        views.stream(std::slice::from_ref(extent), |bytes| {
            let mut bytes = bytes.to_vec();
            cipher.apply(pos, &mut bytes);
            sealed.push(scratch.push(&bytes)?);
            pos += bytes.len() as u64;
            progress(bytes.len() as u64);
            Ok(())
        })?;
    }
    Ok(sealed)
}

/// `nca`, at `entry` in the base, with `edited`'s files.
#[allow(clippy::too_many_arguments)]
fn build_nca(
    nca: &Nca,
    entry: &Pfs0Entry,
    base: &Tree,
    edited: &Tree,
    header_key: &[u8; 32],
    views: &mut Sources,
    scratch: &mut Scratch,
    progress: &mut dyn FnMut(u64),
) -> Result<Layout> {
    let mut header = nca.header.clone();
    let mut sections = Vec::new();
    for (i, section) in nca.sections.iter().enumerate() {
        let Some(section) = section else { continue };
        let at = entry.offset + section.range.start;
        let len = section.range.end - section.range.start;
        let fs = header[nca::fs_header_offset(i)..][..0x200].to_vec();
        let mut built = None;
        if let Some((root, kind)) = &section.fs {
            let changed = under(edited, root);
            if changed != under(base, root) {
                let (files, dirs) = changed;
                built = Some(match kind {
                    Fs::Pfs(pfs) => {
                        if !dirs.is_empty() {
                            return Err(Error::Unsupported(format!("folder in {root}")));
                        }
                        let files = (files.iter())
                            .map(|(path, data)| (&path[root.len() + 1..], *data))
                            .collect();
                        build_pfs(pfs, at, len, fs.clone(), files, views, progress)?
                    }
                    Fs::Rom(rom) => {
                        let on = at + rom.levels[LEVELS].start;
                        let data = romfs(rom, on, root, base, edited)?;
                        build_rom(rom, at, len, fs.clone(), data, views, progress)?
                    }
                });
            }
        }
        sections.push((i, section, built));
    }

    // The largest section stays; the others do too where they still fit.
    let len = |section: &Section, built: &Option<Built>| match built {
        Some(built) => built.plain.len(),
        None => section.range.end - section.range.start,
    };
    sections.sort_by_key(|(_, section, built)| std::cmp::Reverse(len(section, built)));
    let mut writes = BTreeMap::new();
    let mut taken: Vec<Range<u64>> = Vec::new();
    let mut end = (sections.iter())
        .map(|(_, section, _)| section.range.end)
        .max()
        .unwrap_or(0);
    if let Some((_, section, built)) = sections.first() {
        end = end.max(section.range.start + len(section, built));
    }
    for n in 0..sections.len() {
        let (i, section, built) = &sections[n];
        let len = len(section, built);
        let (mut start, old) = (section.range.start, section.range.clone());
        let clash = |other: &Range<u64>| start < other.end && other.start < start + len;
        let moves = n > 0
            && (taken.iter().any(clash)
                || sections[n + 1..].iter().any(|(_, s, _)| clash(&s.range)));
        if moves {
            start = end.next_multiple_of(BLOCK);
        }
        end = end.max(start + len);
        taken.push(start..start + len);
        if moves || built.is_some() {
            let kept = Layout::overlay(entry.offset + old.start, len, len, BTreeMap::new());
            let plain = built.as_ref().map_or(&kept, |built| &built.plain);
            let encryption = header[nca::fs_header_offset(*i) + 4];
            let sealed = match (&section.fs, encryption) {
                (Some(_), _) => seal(
                    plain,
                    &section.cipher,
                    entry.offset + start,
                    views,
                    scratch,
                    progress,
                )?,
                // A logo, not encrypted, is the same anywhere.
                (None, 1) => kept,
                _ => {
                    return Err(Error::Unsupported(format!(
                        "moving section {i} of {}, which this builder cannot read",
                        entry.name
                    )));
                }
            };
            writes.insert(start, sealed);
        }
        let table = 0x240 + 0x10 * i;
        put(&mut header, table, &narrow(start / MEDIA_SIZE)?);
        put(
            &mut header,
            table + 4,
            &narrow((start + len).div_ceil(MEDIA_SIZE))?,
        );
        if let Some(built) = built {
            put(&mut header, nca::fs_header_offset(*i), &built.fs);
            put(&mut header, 0x280 + 0x20 * i, &Sha256::digest(&built.fs));
        }
    }
    let size = entry.size.max(end);
    put(&mut header, 0x208, &size.to_le_bytes());
    xtsn::crypt_with_32byte_key(header_key, 0x200, 0, &mut header, false);
    writes.insert(0, bytes(header));
    Ok(Layout::overlay(entry.offset, entry.size, size, writes))
}

/// `container` with `replaced`'s members, by index, with their names, as long
/// as the old ones, those after one that grew moved. Its header comes first.
fn repack(
    container: &Container,
    hashed: bool,
    mut replaced: BTreeMap<usize, (Layout, String)>,
    raws: &mut Sources,
) -> Result<(Vec<u8>, Layout)> {
    let mut header = read(raws, 0, container.start..container.data)?;
    let width = if hashed { 0x40 } else { 0x18 };
    let names = 16 + width * container.entries.len();
    let mut order: Vec<usize> = (0..container.entries.len()).collect();
    order.sort_by_key(|&i| container.entries[i].offset);
    let original = |start: u64, end: u64| Extent::Input {
        input: 0,
        offset: start,
        len: end - start,
    };
    let mut body = Layout::default();
    let mut at = container.data;
    for i in order {
        let entry = &container.entries[i];
        body.push(original(at, entry.offset));
        at = entry.offset + entry.size;
        let place = 16 + width * i;
        put(&mut header, place, &body.len().to_le_bytes());
        let Some((layout, name)) = replaced.remove(&i) else {
            body.push(original(entry.offset, at));
            continue;
        };
        put(&mut header, place + 8, &layout.len().to_le_bytes());
        let string = names + word(&header, place + 16) as usize;
        put(&mut header, string, name.as_bytes());
        if hashed {
            let covered = word(&header, place + 0x14);
            if covered > layout.len() || covered > MAX_TABLE {
                return Err(corrupt("invalid member hash"));
            }
            let mut start = vec![0; covered as usize];
            Image::new(&layout, raws.reborrow()).read_at(0, &mut start)?;
            put(&mut header, place + 0x20, &Sha256::digest(&start));
        }
        body.append(layout);
    }
    let mut whole = bytes(header.clone());
    whole.append(body);
    Ok((header, whole))
}

/// The end of a container on the base's image.
fn end(container: &Container) -> u64 {
    (container.entries.iter())
        .map(|entry| entry.offset + entry.size)
        .max()
        .unwrap_or(container.data)
}

/// `sources` decrypted and as they are, and what they hold.
fn titles<'a>(
    sources: &'a mut Sources<'_>,
    lens: &[u64],
    keys: Option<&Keys>,
) -> Result<(Sources<'a>, Sources<'a>, Vec<Title>)> {
    let mut views = Sources {
        inputs: Vec::new(),
        payload: sources.payload.clone(),
    };
    let mut raws = Sources {
        inputs: Vec::new(),
        payload: None,
    };
    let mut ciphers = Vec::new();
    for input in &mut sources.inputs {
        let raw = Rc::new(RefCell::new(input.as_mut() as &mut dyn ReadSeek));
        let decrypted = Ciphers::default();
        ciphers.push(decrypted.clone());
        for (sources, ciphers) in [(&mut views, decrypted), (&mut raws, Ciphers::default())] {
            sources.inputs.push(Box::new(View {
                raw: raw.clone(),
                ciphers,
                pos: 0,
            }));
        }
    }
    let titles = (lens.iter().zip(&ciphers).enumerate())
        .map(|(i, (&len, ciphers))| open(&mut views, i, len, keys, ciphers))
        .collect::<Result<Vec<_>>>()?;
    Ok((views, raws, titles))
}

/// `modded`'s files under the names of `base`'s NCAs, as an NCA's own follows
/// its content: each is the one of its type and title. The CNMT is `base`'s,
/// as the builder writes what changes in it.
fn renamed(base: &Title, modded: &Title) -> Tree {
    let name = |title: &Title, nca: &Nca| title.container.entries[nca.member].name.clone();
    let kind = |nca: &Nca| (nca.header[0x205], nca.header[0x210..0x218].to_vec());
    let mut left: Vec<&Nca> = base.ncas.iter().collect();
    let mut names = BTreeMap::new();
    for nca in &modded.ncas {
        if let Some(i) = left.iter().position(|other| kind(other) == kind(nca)) {
            names.insert(name(modded, nca), name(base, left.remove(i)));
        }
    }
    let rename = |path: &String| {
        let end = path.find('/').unwrap_or(path.len());
        match names.get(&path[..end]) {
            Some(name) => format!("{name}{}", &path[end..]),
            None => path.clone(),
        }
    };
    let is_cnmt = |path: &str| path.contains(".nca/pfs0/") && path.ends_with(".cnmt");
    let files = (modded.tree.files.iter())
        .filter(|(path, _)| !is_cnmt(path))
        .map(|(path, data)| (rename(path), data.clone()));
    let cnmts = (base.tree.files.iter())
        .filter(|(path, _)| is_cnmt(path))
        .map(|(path, data)| (path.clone(), data.clone()));
    Tree {
        files: files.chain(cnmts).collect(),
        dirs: modded.tree.dirs.iter().map(rename).collect(),
    }
}

/// `with` each input's files, and the sources their offsets are in. Input
/// `modded` is a mod of the first, its NCAs under the first's names.
pub(crate) fn trees(
    sources: &mut Sources,
    lens: &[u64],
    keys: Option<&Keys>,
    modded: Option<usize>,
    with: &mut WithTrees,
) -> Result<()> {
    let (mut views, _, titles) = titles(sources, lens, keys)?;
    let mut trees: Vec<Tree> = titles.iter().map(|title| title.tree.clone()).collect();
    if let Some(i) = modded {
        trees[i] = renamed(&titles[0], &titles[i]);
    }
    with(&trees, &mut views)
}

pub(crate) fn layout(
    recipe: &Recipe,
    sources: &mut Sources,
    lens: &[u64],
    progress: &mut dyn FnMut(u64),
    context: &mut Context,
) -> Result<Layout> {
    let keys = context.options.switch_keys;
    let (mut views, mut raws, titles) = titles(sources, lens, keys)?;
    let trees: Vec<Tree> = titles.iter().map(|title| title.tree.clone()).collect();
    let base = &titles[0];
    let mut edited = trees[0]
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
    let depth = |path: &str| path.matches('/').count();
    let roots = |tree: &Tree| -> Vec<String> {
        (tree.dirs.iter())
            .filter(|path| depth(path) < 2)
            .cloned()
            .collect()
    };
    if roots(&edited) != roots(&base.tree) || edited.files.keys().any(|path| depth(path) < 2) {
        return Err(Error::Unsupported(
            "adding or deleting an NCA or one of its sections".into(),
        ));
    }
    let original = |start: u64, end: u64| Extent::Input {
        input: 0,
        offset: start,
        len: end - start,
    };
    let differs = |edited: &Tree, nca: &Nca| {
        let name = &base.container.entries[nca.member].name;
        under(edited, name) != under(&base.tree, name)
    };
    if !base.ncas.iter().any(|nca| differs(&edited, nca)) {
        let mut layout = Layout::default();
        layout.push(original(0, lens[0]));
        return Ok(layout);
    }

    let header_key = keys
        .expect("checked as the inputs were opened")
        .header_key()?;
    let mut scratch = Scratch::new(context.options.scratch_file()?, lens.len());
    raws.inputs.push(Box::new(scratch.file.try_clone()?));
    let mut replaced = BTreeMap::new();
    // What the CNMTs list, by the id each NCA had: its new hash and size.
    let mut listed = BTreeMap::<Vec<u8>, ([u8; 32], u64)>::new();
    let is_meta = |nca: &Nca| nca.header[0x205] == nca::CONTENT_META;
    for metas in [false, true] {
        if metas {
            let mut unlisted: BTreeSet<Vec<u8>> = listed.keys().cloned().collect();
            for nca in base.ncas.iter().filter(|nca| is_meta(nca)) {
                let name = &base.container.entries[nca.member].name;
                let cnmts: Vec<String> = (under(&edited, name).0.into_iter())
                    .filter(|(path, _)| path.ends_with(".cnmt"))
                    .map(|(path, _)| path.clone())
                    .collect();
                for path in cnmts {
                    let data = edited.files[&path].layout();
                    if let Some(cnmt) = update_cnmt(&data, &listed, &mut unlisted, &mut views)? {
                        edited.files.insert(path, Data::Patched(bytes(cnmt)));
                    }
                }
            }
            if !unlisted.is_empty() {
                return Err(Error::Unsupported("an edited NCA no CNMT lists".into()));
            }
        }
        for nca in base.ncas.iter().filter(|nca| is_meta(nca) == metas) {
            if !differs(&edited, nca) {
                continue;
            }
            let entry = &base.container.entries[nca.member];
            let id = (entry.name.get(..32))
                .and_then(|id| hex::decode(id).ok())
                .ok_or_else(|| Error::Unsupported(format!("editing {}", entry.name)))?;
            let built = build_nca(
                nca,
                entry,
                &base.tree,
                &edited,
                &header_key,
                &mut views,
                &mut scratch,
                progress,
            )?;
            let mut hash = Sha256::new();
            raws.stream(&built.extents, |bytes| {
                hash.update(bytes);
                progress(bytes.len() as u64);
                Ok(())
            })?;
            let hash: [u8; 32] = hash.finalize().into();
            listed.insert(id, (hash, built.len()));
            let name = format!("{}{}", hex(&hash[..16]), &entry.name[32..]);
            replaced.insert(nca.member, (built, name));
        }
    }

    let mut layout = Layout::default();
    let old_end = end(&base.container);
    let (header, whole) = repack(&base.container, base.card.is_some(), replaced, &mut raws)?;
    let growth = whole.len() - (old_end - base.container.start);
    let Some((card, root)) = &base.card else {
        layout.append(whole);
        layout.push(original(old_end, lens[0]));
        context.scratch = Some(scratch.file);
        return Ok(layout);
    };

    drop(header);
    let secure = (root.entries.iter())
        .position(|entry| entry.offset == base.container.start)
        .expect("found as the card was opened");
    let entry = &root.entries[secure];
    let mut whole = whole;
    let secure_end = entry.offset + entry.size;
    if secure_end < old_end || end(root) > lens[0] {
        return Err(corrupt("NCAs outside the secure partition"));
    }
    whole.push(original(old_end, secure_end));
    let replaced = BTreeMap::from([(secure, (whole, entry.name.clone()))]);
    let (header, whole) = repack(root, true, replaced, &mut raws)?;
    let old_end = end(root);
    let mut head = read(&mut raws, 0, *card..card + 0x200)?;
    if wide(&head, 0x138) != header.len() as u64 {
        return Err(corrupt("root partition's header size"));
    }
    put(&mut head, 0x140, &Sha256::digest(&header));
    let valid = narrow(word(&head, 0x118) + growth / MEDIA_SIZE)?;
    put(&mut head, 0x118, &valid);
    let gigabytes = match head[0x10D] {
        0xFA => 1,
        0xF8 => 2,
        0xF0 => 4,
        0xE0 => 8,
        0xE1 => 16,
        0xE2 => 32,
        _ => u64::MAX / CARD_GIGABYTE,
    };
    if root.start - card + whole.len() > gigabytes * CARD_GIGABYTE {
        return Err(Error::Unsupported(
            "the game no longer fits its card".into(),
        ));
    }
    layout.push(original(0, *card));
    layout.push(Extent::Bytes(head));
    layout.push(original(card + 0x200, root.start));
    layout.append(whole);
    // The padding an untrimmed card has gives way.
    layout.push(original((old_end + growth).min(lens[0]), lens[0]));
    context.scratch = Some(scratch.file);
    Ok(layout)
}

/// A CNMT with the hashes, ids and sizes of the NCAs in `listed`, by their
/// old ids, each taken from `unlisted`. None when it has none of them.
fn update_cnmt(
    data: &Layout,
    listed: &BTreeMap<Vec<u8>, ([u8; 32], u64)>,
    unlisted: &mut BTreeSet<Vec<u8>>,
    views: &mut Sources,
) -> Result<Option<Vec<u8>>> {
    if data.len() > MAX_TABLE {
        return Err(corrupt("CNMT too large"));
    }
    let mut cnmt = vec![0; data.len() as usize];
    Image::new(data, views.reborrow()).read_at(0, &mut cnmt)?;
    let half = |at: usize| {
        cnmt.get(at..at + 2)
            .map(|b| usize::from(b[0]) | usize::from(b[1]) << 8)
    };
    let (Some(extended), Some(count)) = (half(0xE), half(0x10)) else {
        return Err(corrupt("CNMT too short"));
    };
    let start = 0x20 + extended;
    let entries = cnmt
        .get_mut(start..start + count * CONTENT)
        .ok_or_else(|| corrupt("CNMT too short"))?;
    let mut changed = false;
    for entry in entries.as_chunks_mut::<CONTENT>().0 {
        let Some((hash, size)) = listed.get(&entry[0x20..0x30]) else {
            continue;
        };
        unlisted.remove(&entry[0x20..0x30]);
        put(entry, 0, hash);
        put(entry, 0x20, &hash[..16]);
        put(entry, 0x30, &size.to_le_bytes()[..5]);
        changed = true;
    }
    Ok(changed.then_some(cnmt))
}
