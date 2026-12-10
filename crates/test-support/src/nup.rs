//! Synthetic NUP containers, laid out as the NUP 1.0 draft specifies and as
//! the reference packer writes them: the table of contents after the
//! superblock, the extents after it, 16-byte aligned, identical files sharing
//! one extent, and the meta blocks last.

use std::collections::{BTreeMap, HashMap};

use sha2::{Digest, Sha256};

pub const BASE: u8 = 0;
pub const UPDATE: u8 = 1;
pub const ADDON: u8 = 2;
pub const STANDALONE_UPDATE: u8 = 0x01;

/// Where the table of contents starts, and the first package record in it.
pub const TOC: usize = 0x80;
pub const PACKAGES: usize = TOC + 0x30;

/// One package to write.
pub struct Package {
    pub title_id: u64,
    pub version: u32,
    pub kind: u8,
    pub flags: u8,
    /// TLV records, by type.
    pub meta: Vec<(u16, Vec<u8>)>,
    /// Files by `/`-separated path from the package root; a path ending in
    /// `/` is an empty directory.
    pub files: Vec<(String, Vec<u8>)>,
}

impl Package {
    pub fn new(kind: u8, title_id: u64, version: u32) -> Package {
        Package {
            title_id,
            version,
            kind,
            flags: 0,
            meta: vec![],
            files: vec![],
        }
    }

    pub fn file(mut self, path: &str, content: impl Into<Vec<u8>>) -> Package {
        self.files.push((path.to_string(), content.into()));
        self
    }

    pub fn meta(mut self, kind: u16, payload: impl Into<Vec<u8>>) -> Package {
        self.meta.push((kind, payload.into()));
        self
    }
}

/// A localized records payload (TLV 0x0009 and 0x000A).
pub fn localized(records: &[(&str, &[u8])]) -> Vec<u8> {
    let mut payload = vec![];
    for (tag, data) in records {
        payload.push(tag.len() as u8);
        payload.extend_from_slice(tag.as_bytes());
        payload.extend_from_slice(&(data.len() as u32).to_le_bytes());
        payload.extend_from_slice(data);
    }
    payload
}

/// A meta block, its records in the order given.
fn meta_block(records: &[(u16, Vec<u8>)]) -> Vec<u8> {
    let mut block = vec![];
    for (kind, payload) in records {
        block.extend_from_slice(&kind.to_le_bytes());
        block.extend_from_slice(&[0, 0]);
        block.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        block.extend_from_slice(payload);
    }
    block
}

#[derive(Default)]
struct Tree {
    dirs: BTreeMap<String, Tree>,
    files: BTreeMap<String, Vec<u8>>,
}

impl Tree {
    fn insert(&mut self, path: &str, content: &[u8]) {
        match path.split_once('/') {
            Some((dir, rest)) => {
                let dir = self.dirs.entry(dir.to_string()).or_default();
                if !rest.is_empty() {
                    dir.insert(rest, content);
                }
            }
            None => {
                self.files.insert(path.to_string(), content.to_vec());
            }
        }
    }
}

struct Writer {
    pool: Vec<u8>,
    names: HashMap<String, u32>,
    /// name, first child, child count
    dirs: Vec<(u32, u32, u32, u32)>,
    /// name offset and length, content
    files: Vec<(u32, u32, Vec<u8>)>,
    children: Vec<Vec<(String, u32, bool)>>,
}

impl Writer {
    fn name(&mut self, name: &str) -> (u32, u32) {
        let offset = *self.names.entry(name.to_string()).or_insert_with(|| {
            let offset = self.pool.len() as u32;
            self.pool.extend_from_slice(name.as_bytes());
            offset
        });
        (offset, name.len() as u32)
    }

    /// Add `tree` as a directory named `name`, returning its index.
    fn dir(&mut self, name: &str, tree: &Tree) -> u32 {
        let (offset, length) = self.name(name);
        let index = self.dirs.len() as u32;
        self.dirs.push((offset, length, 0, 0));
        self.children.push(vec![]);
        let mut children = vec![];
        for (child, subtree) in &tree.dirs {
            children.push((child.clone(), self.dir(child, subtree), true));
        }
        for (child, content) in &tree.files {
            let (offset, length) = self.name(child);
            children.push((child.clone(), self.files.len() as u32, false));
            self.files.push((offset, length, content.clone()));
        }
        children.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
        self.children[index as usize] = children;
        index
    }
}

fn align(n: usize) -> usize {
    n.div_ceil(16) * 16
}

/// The container holding `packages`, each file stored with zstd when `zstd`
/// is set and that makes it smaller, raw otherwise.
pub fn build(packages: &[Package], zstd: bool) -> Vec<u8> {
    let mut writer = Writer {
        pool: vec![],
        names: HashMap::new(),
        dirs: vec![],
        files: vec![],
        children: vec![],
    };
    let mut roots = vec![];
    for package in packages {
        let mut tree = Tree::default();
        for (path, content) in &package.files {
            tree.insert(path, content);
        }
        let root = writer.dir("", &tree);
        let find = |name: &str| {
            writer.children[root as usize]
                .iter()
                .find(|(child, _, dir)| *dir && child == name)
                .map_or(u32::MAX, |(_, index, _)| *index)
        };
        roots.push((root, find("exefs"), find("romfs")));
    }
    let dir_count = writer.dirs.len() as u32;
    let mut slots = vec![];
    for (index, children) in writer.children.iter().enumerate() {
        writer.dirs[index].2 = slots.len() as u32;
        writer.dirs[index].3 = children.len() as u32;
        for (_, node, dir) in children {
            slots.push(if *dir { *node } else { dir_count + node });
        }
    }

    let records =
        0x30 + packages.len() * 0x40 + writer.dirs.len() * 0x18 + writer.files.len() * 0x50;
    let pool_offset = records + slots.len() * 4;
    let toc_size = pool_offset + writer.pool.len();
    let blob_offset = align(TOC + toc_size);

    // the extents, one per distinct content
    let mut blob = vec![];
    let mut extents: HashMap<[u8; 32], (u64, u64, u8)> = HashMap::new();
    let mut file_records = vec![];
    for (offset, length, content) in &writer.files {
        let sha256: [u8; 32] = Sha256::digest(content).into();
        let (extent_offset, extent_size, codec) = if content.is_empty() {
            (0, 0, 0)
        } else {
            *extents.entry(sha256).or_insert_with(|| {
                let compressed = zstd::bulk::compress(content, 3).unwrap();
                let (stored, codec) = if zstd && compressed.len() < content.len() {
                    (compressed, 1)
                } else {
                    (content.clone(), 0)
                };
                let at = blob_offset + blob.len();
                blob.extend_from_slice(&stored);
                blob.resize(align(blob.len()), 0);
                (at as u64, stored.len() as u64, codec)
            })
        };
        let mut record = vec![];
        record.extend_from_slice(&offset.to_le_bytes());
        record.extend_from_slice(&length.to_le_bytes());
        record.extend_from_slice(&(content.len() as u64).to_le_bytes());
        record.extend_from_slice(&extent_offset.to_le_bytes());
        record.extend_from_slice(&extent_size.to_le_bytes());
        record.extend_from_slice(&sha256);
        record.extend_from_slice(&[codec, 0, 0, 0]);
        record.extend_from_slice(&[0; 12]);
        file_records.push(record);
    }

    // the meta blocks, after the extents
    let mut meta = vec![];
    let mut meta_at = vec![];
    for package in packages {
        let block = meta_block(&package.meta);
        let at = blob_offset + blob.len() + meta.len();
        meta_at.push(if block.is_empty() {
            (0, 0)
        } else {
            (at as u64, block.len() as u32)
        });
        meta.extend_from_slice(&block);
    }

    let mut toc = vec![];
    toc.extend_from_slice(b"TOC\x01");
    toc.extend_from_slice(&(packages.len() as u32).to_le_bytes());
    toc.extend_from_slice(&(writer.dirs.len() as u64).to_le_bytes());
    toc.extend_from_slice(&(writer.files.len() as u64).to_le_bytes());
    toc.extend_from_slice(&(pool_offset as u64).to_le_bytes());
    toc.extend_from_slice(&(writer.pool.len() as u64).to_le_bytes());
    toc.extend_from_slice(&[0; 8]);
    for (package, ((root, exefs, romfs), (meta_offset, meta_size))) in
        packages.iter().zip(roots.iter().zip(&meta_at))
    {
        toc.extend_from_slice(&package.title_id.to_le_bytes());
        toc.extend_from_slice(&root.to_le_bytes());
        toc.extend_from_slice(&exefs.to_le_bytes());
        toc.extend_from_slice(&romfs.to_le_bytes());
        toc.extend_from_slice(&package.version.to_le_bytes());
        toc.extend_from_slice(&[package.kind, package.flags, 0, 0, 0, 0, 0, 0]);
        toc.extend_from_slice(&meta_offset.to_le_bytes());
        toc.extend_from_slice(&meta_size.to_le_bytes());
        toc.extend_from_slice(&[0; 20]);
    }
    for (name, length, first, count) in &writer.dirs {
        for field in [name, length, first, count] {
            toc.extend_from_slice(&field.to_le_bytes());
        }
        toc.extend_from_slice(&[0; 8]);
    }
    for record in file_records {
        toc.extend_from_slice(&record);
    }
    for slot in slots {
        toc.extend_from_slice(&slot.to_le_bytes());
    }
    toc.extend_from_slice(&writer.pool);
    assert_eq!(toc.len(), toc_size);

    let file_size = blob_offset + blob.len() + meta.len();
    let mut uuid = Sha256::new();
    for package in packages {
        uuid.update(package.title_id.to_le_bytes());
        uuid.update(package.version.to_le_bytes());
        uuid.update([package.kind]);
    }
    let mut nup = vec![];
    nup.extend_from_slice(b"NUP\x01");
    nup.extend_from_slice(&0x80u16.to_le_bytes());
    nup.extend_from_slice(&1u16.to_le_bytes());
    nup.extend_from_slice(&(TOC as u64).to_le_bytes());
    nup.extend_from_slice(&(toc_size as u64).to_le_bytes());
    nup.extend_from_slice(&Sha256::digest(&toc));
    nup.extend_from_slice(&(blob_offset as u64).to_le_bytes());
    nup.extend_from_slice(&(file_size as u64).to_le_bytes());
    nup.extend_from_slice(&(packages.len() as u32).to_le_bytes());
    nup.extend_from_slice(&0u32.to_le_bytes());
    nup.extend_from_slice(&uuid.finalize()[..16]);
    nup.extend_from_slice(&[0; 32]);
    nup.extend_from_slice(&toc);
    nup.resize(blob_offset, 0);
    nup.extend_from_slice(&blob);
    nup.extend_from_slice(&meta);
    nup
}

/// Write the SHA-256 of the table of contents back, after editing it.
pub fn rehash(nup: &mut [u8]) {
    let size = u64::from_le_bytes(nup[0x10..0x18].try_into().unwrap()) as usize;
    let sha256 = Sha256::digest(&nup[TOC..TOC + size]);
    nup[0x18..0x38].copy_from_slice(&sha256);
}

/// A game, its update and a DLC, with every registered TLV type: the
/// fixture most tests start from. Its files repeat, compress, and one is
/// empty.
pub fn game(zstd: bool) -> Vec<u8> {
    let repeated = b"oxyromon ".repeat(512);
    build(
        &[
            Package::new(BASE, 0x0400_A3A0_1EE4_C000, 0)
                .file("exefs/main", b"NSO0 main".to_vec())
                .file("exefs/main.npdm", b"META npdm".to_vec())
                .file("romfs/data/level.bin", repeated.clone())
                .file("romfs/data/empty.bin", vec![])
                .file("romfs/empty/", vec![])
                .file("romfs/same.bin", repeated.clone())
                .meta(0x0001, b"META npdm".to_vec())
                .meta(0x0002, vec![0; 16])
                .meta(0x0003, b"\xFF\xD8 icon".to_vec())
                .meta(0x0004, b"1.0.0".to_vec())
                .meta(0x0005, b"Synthetic Game".to_vec())
                .meta(0x0006, b"oxyromon".to_vec())
                .meta(0x0007, vec![0xAB; 32])
                .meta(0x0008, b"dump".to_vec())
                .meta(
                    0x0009,
                    localized(&[
                        ("ja", "合成ゲーム".as_bytes()),
                        ("en-us", b"Synthetic Game"),
                    ]),
                )
                .meta(0x000A, localized(&[("ja", b"\x89PNG icon")]))
                .meta(0x8000, b"private".to_vec()),
            Package::new(UPDATE, 0x0400_A3A0_1EE4_C800, 0x20000)
                .file("exefs/main", b"NSO0 main v2".to_vec())
                .file("romfs/data/level.bin", repeated)
                .meta(0x0004, b"1.2.0".to_vec()),
            Package::new(ADDON, 0x0400_A3A0_1EE4_D001, 0).file("romfs/dlc.bin", b"dlc".to_vec()),
        ],
        zstd,
    )
}
