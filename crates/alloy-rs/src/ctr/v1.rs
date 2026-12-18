//! The 3DS card builder, version 1. Frozen from the first oxyROMon release
//! that ships it: from then, a change to what it writes is a version 2
//! beside it, never an edit here. Until then it may still change, and the
//! recipes pinned to it with it.
//!
//! It rebuilds the game partition's RomFS and, only when changed, its ExeFS.
//! ExeFS files go in name order, each on 512 bytes, with the original code
//! compression flag. Their bytes come straight from the recipe's sources.
//!
//! - **Level 3**: its header, the folder hash table, the folders, the file
//!   hash table, the files, then their data from a 16-byte boundary. Taking
//!   the folders depth first, each one's subfolders' entries go together,
//!   and its files' and their data, each folder's subfolders and files by
//!   name, their
//!   UTF-16 units compared with ASCII letters upper-cased, then as they are:
//!   Nintendo's order. Each file's data starts on 16 bytes, zeros between,
//!   and level 3 ends with the last's. A hash table has as many buckets as
//!   3dstool gives it, each a chain of the entries in it, the latest first.
//! - **IVFC**: its header, the master hash at 0x60, then levels 3, 1 and 2, each on
//!   a 4 KiB block from the RomFS's start, the RomFS ending on one, zeros
//!   between. Level 1 is at 0 of the logical space, levels 2 and 3 each on
//!   the next 4 KiB after the one before.
//! - **Headers**: the NCCH's sizes and file system hashes, and its copy at 0x1100 of
//!   the card when it is one, are written again; its signature is not.
//!   The partitions after the game's move by as much as it grew or shrank,
//!   and the card's filled size with them. The card keeps its size, padded
//!   with 0xFF, unless the base was trimmed, when it ends with its last
//!   partition.

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

use super::{
    BLOCK, BlockHasher, Card, EXEFS_FILES, EXEFS_HEADER, exefs_name, hashes, le32, read_card,
};
use crate::layout::{Extent, Layout, Sources};
use crate::recipe::Recipe;
use crate::tree::{Data, Tree};
use crate::{Error, Result};

pub const VERSION: u32 = 1;

/// An empty slot in a RomFS's metadata.
const NONE: u32 = u32::MAX;

fn put32(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes());
}

fn put64(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

fn utf16(name: &str) -> Vec<u8> {
    name.encode_utf16().flat_map(u16::to_le_bytes).collect()
}

/// What a folder's entries sort by: the name's UTF-16 units, ASCII letters
/// upper-cased, so that `_` comes after them, as in Nintendo's RomFSes.
fn order_key(name: &str) -> (Vec<u16>, Vec<u16>) {
    let units: Vec<u16> = name.encode_utf16().collect();
    let upper = units
        .iter()
        .map(|&unit| match unit {
            0x61..=0x7A => unit - 0x20,
            _ => unit,
        })
        .collect();
    (upper, units)
}

/// A RomFS entry's hash, of its parent's offset and its name.
fn hash(parent: u32, name: &str) -> u32 {
    name.encode_utf16().fold(parent ^ 123456789, |hash, unit| {
        hash.rotate_right(5) ^ u32::from(unit)
    })
}

/// The buckets of a hash table of `count` entries, as 3dstool counts them.
fn buckets(count: usize) -> usize {
    match count {
        0..3 => 3,
        3..19 => count | 1,
        _ => {
            let mut count = count;
            while [2, 3, 5, 7, 11, 13, 17]
                .iter()
                .any(|p| count.is_multiple_of(*p))
            {
                count += 1;
            }
            count
        }
    }
}

struct Dir {
    name: String,
    parent: usize,
    dirs: Vec<usize>,
    files: Vec<(String, Data)>,
    offset: u32,
}

/// Level 3 of `tree`'s RomFS: its metadata, then its files' data.
fn level3(tree: &Tree) -> Result<Layout> {
    // the folders, each one's subfolders and files
    let mut index = BTreeMap::from([("romfs", 0)]);
    let mut dirs = vec![Dir {
        name: String::new(),
        parent: 0,
        dirs: Vec::new(),
        files: Vec::new(),
        offset: 0,
    }];
    for path in &tree.dirs {
        if path == "romfs" {
            continue;
        }
        let (parent, name) = path.rsplit_once('/').expect("under romfs");
        let parent = index[parent];
        let new = dirs.len();
        index.insert(path, new);
        dirs[parent].dirs.push(new);
        dirs.push(Dir {
            name: name.into(),
            parent,
            dirs: Vec::new(),
            files: Vec::new(),
            offset: 0,
        });
    }
    for (path, data) in &tree.files {
        let (parent, name) = path.rsplit_once('/').expect("under romfs");
        dirs[index[parent]].files.push((name.into(), data.clone()));
    }
    for d in 0..dirs.len() {
        let mut children = std::mem::take(&mut dirs[d].dirs);
        children.sort_by_cached_key(|&c| order_key(&dirs[c].name));
        dirs[d].dirs = children;
        dirs[d]
            .files
            .sort_by_cached_key(|(name, _)| order_key(name));
    }
    let mut order = Vec::new();
    let mut stack = vec![0];
    while let Some(dir) = stack.pop() {
        order.push(dir);
        stack.extend(dirs[dir].dirs.iter().rev());
    }

    // the folders' entries as Nintendo's go: each folder's subfolders
    // together, the folders taken depth first
    let mut entries = vec![0];
    for &dir in &order {
        entries.extend(dirs[dir].dirs.iter().copied());
    }
    let mut offset = 0;
    for &dir in &entries {
        dirs[dir].offset = offset;
        offset += 0x18 + utf16(&dirs[dir].name).len().next_multiple_of(4) as u32;
    }
    let dir_meta_len = offset as usize;

    // the files, folder after folder, their data on 16 bytes
    let mut files = Vec::new();
    let (mut offset, mut data_len) = (0u32, 0u64);
    for &dir in &order {
        for (name, data) in &dirs[dir].files {
            files.push((dir, name.as_str(), data, offset, data_len));
            offset += 0x20 + utf16(name).len().next_multiple_of(4) as u32;
            data_len += data.len().next_multiple_of(16);
        }
    }
    let file_meta_len = offset as usize;

    let dir_buckets = buckets(order.len());
    let file_buckets = buckets(files.len());
    let mut dir_table = vec![NONE; dir_buckets];
    let mut file_table = vec![NONE; file_buckets];

    let mut dir_meta = vec![0; dir_meta_len];
    for &d in &entries {
        let dir = &dirs[d];
        let at = dir.offset as usize;
        let parent = dirs[dir.parent].offset;
        let siblings = &dirs[dir.parent].dirs;
        let sibling = match siblings.iter().position(|&s| s == d) {
            Some(i) if d != 0 => siblings.get(i + 1).map_or(NONE, |&s| dirs[s].offset),
            _ => NONE,
        };
        let child = dir.dirs.first().map_or(NONE, |&c| dirs[c].offset);
        let file = files.iter().find(|f| f.0 == d).map_or(NONE, |f| f.3);
        let bucket = hash(parent, &dir.name) as usize % dir_buckets;
        let name = utf16(&dir.name);
        put32(&mut dir_meta, at, parent.into());
        put32(&mut dir_meta, at + 4, sibling.into());
        put32(&mut dir_meta, at + 8, child.into());
        put32(&mut dir_meta, at + 0xC, file.into());
        put32(&mut dir_meta, at + 0x10, dir_table[bucket].into());
        put32(&mut dir_meta, at + 0x14, name.len() as u64);
        dir_meta[at + 0x18..at + 0x18 + name.len()].copy_from_slice(&name);
        dir_table[bucket] = dir.offset;
    }

    let mut file_meta = vec![0; file_meta_len];
    for (i, &(dir, name, data, offset, data_offset)) in files.iter().enumerate() {
        let at = offset as usize;
        let parent = dirs[dir].offset;
        let sibling = files
            .get(i + 1)
            .filter(|next| next.0 == dir)
            .map_or(NONE, |next| next.3);
        let bucket = hash(parent, name) as usize % file_buckets;
        let name = utf16(name);
        put32(&mut file_meta, at, parent.into());
        put32(&mut file_meta, at + 4, sibling.into());
        put64(&mut file_meta, at + 8, data_offset);
        put64(&mut file_meta, at + 0x10, data.len());
        put32(&mut file_meta, at + 0x18, file_table[bucket].into());
        put32(&mut file_meta, at + 0x1C, name.len() as u64);
        file_meta[at + 0x20..at + 0x20 + name.len()].copy_from_slice(&name);
        file_table[bucket] = offset;
    }

    let table = |table: &[u32]| -> Vec<u8> { table.iter().flat_map(|b| b.to_le_bytes()).collect() };
    let mut head = vec![0; 0x28];
    let mut meta = Vec::new();
    let mut sections = [
        (4, table(&dir_table)),
        (0xC, dir_meta),
        (0x14, table(&file_table)),
        (0x1C, file_meta),
    ];
    for (at, bytes) in &mut sections {
        put32(&mut head, *at, 0x28 + meta.len() as u64);
        put32(&mut head, *at + 4, bytes.len() as u64);
        meta.extend_from_slice(bytes);
    }
    put32(&mut head, 0, 0x28);
    let data_at = (0x28 + meta.len()).next_multiple_of(16);
    put32(&mut head, 0x24, data_at as u64);
    head.extend_from_slice(&meta);
    head.resize(data_at, 0);

    let mut layout = Layout::default();
    layout.push(Extent::Bytes(head));
    // where each file's data starts, counted, not summed again each time
    let mut end = 0;
    for (_, _, data, _, data_offset) in files {
        // padding between files: level 3 ends with the last's data
        layout.push(Extent::Fill {
            byte: 0,
            len: data_offset - end,
        });
        end = data_offset + data.len();
        layout.push(file_extent(data));
    }
    Ok(layout)
}

fn file_extent(data: &Data) -> Extent {
    match data {
        Data::Input { input, offset, len } => Extent::Input {
            input: *input,
            offset: *offset,
            len: *len,
        },
        Data::Payload { file, len } => Extent::Payload {
            file: file.clone(),
            offset: 0,
            len: *len,
        },
    }
}

/// Zeros from the current length to its next multiple of `to`.
fn pad(layout: &mut Layout, to: u64) {
    let len = layout.len();
    layout.push(Extent::Fill {
        byte: 0,
        len: len.next_multiple_of(to) - len,
    });
}

/// The RomFS of `tree`, its level 2 hashed from the sources, `progress`
/// called with the bytes of level 3 hashed; and its IVFC header and master
/// hash, which the NCCH hashes.
fn romfs(
    tree: &Tree,
    sources: &mut Sources,
    progress: &mut dyn FnMut(u64),
) -> Result<(Layout, Vec<u8>)> {
    let l3 = level3(tree)?;
    let l3_len = l3.len();
    let mut blocks = BlockHasher::default();
    sources.stream(&l3.extents, |bytes| {
        blocks.update(bytes);
        progress(bytes.len() as u64);
        Ok(())
    })?;
    let l2 = blocks.finish();
    let l1 = hashes(&l2);
    let master = hashes(&l1);

    let mut ivfc = vec![0; 0x5C];
    ivfc[..4].copy_from_slice(b"IVFC");
    put32(&mut ivfc, 4, 0x10000);
    put32(&mut ivfc, 8, master.len() as u64);
    let l2_at = (l1.len() as u64).next_multiple_of(BLOCK);
    let l3_at = (l2_at + l2.len() as u64).next_multiple_of(BLOCK);
    for (k, (at, len)) in [
        (0, l1.len() as u64),
        (l2_at, l2.len() as u64),
        (l3_at, l3_len),
    ]
    .into_iter()
    .enumerate()
    {
        put64(&mut ivfc, 0xC + 0x18 * k, at);
        put64(&mut ivfc, 0x14 + 0x18 * k, len);
        put32(&mut ivfc, 0x1C + 0x18 * k, 12);
    }
    put32(&mut ivfc, 0x54, 0x5C);
    // the master hash on 16 bytes past the header
    ivfc.resize(0x60, 0);
    ivfc.extend_from_slice(&master);

    let mut layout = Layout::default();
    layout.push(Extent::Bytes(ivfc.clone()));
    pad(&mut layout, BLOCK);
    layout.append(l3);
    pad(&mut layout, BLOCK);
    layout.push(Extent::Bytes(l1));
    pad(&mut layout, BLOCK);
    layout.push(Extent::Bytes(l2));
    pad(&mut layout, BLOCK);
    Ok((layout, ivfc))
}

/// The ExeFS header and file data, in name order. Each digest covers
/// only the file bytes, before padding to the next sector.
fn exefs(
    files: &BTreeMap<String, Data>,
    unit: u64,
    sources: &mut Sources,
    progress: &mut dyn FnMut(u64),
) -> Result<(Vec<u8>, Layout)> {
    if files.len() > EXEFS_FILES {
        return Err(Error::Unsupported("more than ten ExeFS files".into()));
    }
    // The NCCH hashes the first media unit. The ExeFS header records
    // offsets from byte 0x200 and holds the file hashes in reverse order.
    let mut header = vec![0; unit as usize];
    let mut body = Layout::default();
    for (i, (path, data)) in files.iter().enumerate() {
        let name = &path["exefs/".len()..];
        if !exefs_name(name) {
            return Err(Error::Unsupported(format!("invalid ExeFS file {path:?}")));
        }
        let offset = unit - EXEFS_HEADER + body.len();
        if offset > u32::MAX as u64 || data.len() > u32::MAX as u64 {
            return Err(Error::Unsupported(format!(
                "{path:?} exceeds the ExeFS fields"
            )));
        }
        let entry = i * 16;
        header[entry..entry + name.len()].copy_from_slice(name.as_bytes());
        put32(&mut header, entry + 8, offset);
        put32(&mut header, entry + 12, data.len());
        let extent = file_extent(data);
        let mut hash = Sha256::new();
        sources.stream(std::slice::from_ref(&extent), |bytes| {
            hash.update(bytes);
            progress(bytes.len() as u64);
            Ok(())
        })?;
        let end = EXEFS_HEADER as usize - i * 32;
        header[end - 32..end].copy_from_slice(&hash.finalize());
        body.push(extent);
        pad(&mut body, EXEFS_HEADER);
    }
    pad(&mut body, unit);
    Ok((header, body))
}

/// The NCCH bytes between its header and RomFS. Copy even the original
/// padding unless the ExeFS files have changed.
fn before_romfs(
    base: &Card,
    tree: &mut Tree,
    ncch: &mut [u8],
    sources: &mut Sources,
    progress: &mut dyn FnMut(u64),
) -> Result<Layout> {
    let start = base.partitions[0].0;
    let unit = base.ncch_unit;
    let old_romfs = base.romfs - start;
    let mut layout = Layout::default();
    let prefix = |end| Extent::Input {
        input: 0,
        offset: start + 0x200,
        len: end - 0x200,
    };
    tree.dirs.remove("exefs");
    let files: BTreeMap<_, _> = tree
        .files
        .extract_if(.., |path, _| path.starts_with("exefs/"))
        .collect();
    let original = base
        .tree
        .files
        .iter()
        .filter(|(path, _)| path.starts_with("exefs/"));
    if files.iter().eq(original) {
        layout.push(prefix(old_romfs));
        return Ok(layout);
    }
    let at = if le32(ncch, 0x1A4) == 0 {
        old_romfs
    } else {
        le32(ncch, 0x1A0) * unit
    };
    layout.push(prefix(at));
    let (header, body) = exefs(&files, unit, sources, progress)?;
    let len = unit + body.len();
    put32(ncch, 0x1A0, at / unit);
    put32(ncch, 0x1A4, len / unit);
    put32(ncch, 0x1A8, 1);
    ncch[0x1C0..0x1E0].copy_from_slice(&Sha256::digest(&header));
    layout.push(Extent::Bytes(header));
    layout.append(body);
    // Retail cards either align the RomFS to 4 KiB or follow the ExeFS
    // immediately. The gap belongs to neither file system.
    if old_romfs.is_multiple_of(BLOCK) {
        let end = at + len;
        layout.push(Extent::Fill {
            byte: 0,
            len: end.next_multiple_of(BLOCK) - end,
        });
    }
    Ok(layout)
}

/// The card `recipe` makes from `sources`, whose images are `lens` long,
/// `progress` called with the bytes hashed for the file systems.
pub fn layout(
    recipe: &Recipe,
    sources: &mut Sources,
    lens: &[u64],
    progress: &mut dyn FnMut(u64),
) -> Result<Layout> {
    let cards: Vec<Card> = (0..recipe.inputs.len())
        .map(|i| read_card(sources, i, lens[i]))
        .collect::<Result<_>>()?;
    let trees: Vec<Tree> = cards.iter().map(|card| card.tree.clone()).collect();
    let mut tree = trees[0]
        .clone()
        .apply(recipe, &trees, |file| sources.payload_len(file))?;
    let base = &cards[0];
    let mut ncch = base.ncch.clone();
    let prefix = before_romfs(base, &mut tree, &mut ncch, sources, progress)?;
    // Only the RomFS may remain.
    let outside = |path: &&String| !path.starts_with("romfs/");
    if let Some(path) = (tree.files.keys().find(outside))
        .or_else(|| tree.dirs.iter().filter(|dir| *dir != "romfs").find(outside))
    {
        return Err(Error::Unsupported(format!(
            "\"{path}\": expected a RomFS or ExeFS path"
        )));
    }
    let (romfs, superblock) = romfs(&tree, sources, progress)?;

    // The RomFS follows the rebuilt or copied prefix.
    let (start, old_len) = base.partitions[0];
    let unit = base.ncch_unit;
    let romfs_at = 0x200 + prefix.len();
    let new_len = romfs_at + romfs.len();
    if !new_len.is_multiple_of(base.unit) {
        return Err(Error::Unsupported(
            "a game partition off the card's media unit".into(),
        ));
    }
    // the IVFC header and master hash, as the NCCH hashes them
    let hash_region = (superblock.len() as u64).next_multiple_of(unit);
    let mut superblock = superblock;
    superblock.resize(hash_region as usize, 0);
    put32(&mut ncch, 0x104, new_len / unit);
    put32(&mut ncch, 0x1B0, romfs_at / unit);
    put32(&mut ncch, 0x1B4, romfs.len() / unit);
    put32(&mut ncch, 0x1B8, hash_region / unit);
    ncch[0x1E0..0x200].copy_from_slice(&Sha256::digest(&superblock));

    // the partitions after it move with its end
    let shift = new_len as i128 - old_len as i128;
    let moved = |at: u64| (at as i128 + shift) as u64;
    let mut header = base.header.clone();
    put32(&mut header, 0x124, new_len / base.unit);
    let old_end = base
        .partitions
        .iter()
        .map(|&(at, len)| at + len)
        .max()
        .unwrap();
    for i in 1..8 {
        let (at, len) = base.partitions[i];
        if len > 0 {
            put32(&mut header, 0x120 + 8 * i, moved(at) / base.unit);
        }
    }
    let end = moved(old_end);
    // the card's filled size, when it says where its partitions end, in
    // bytes on 32 bits
    if header.len() >= 0x304 && le32(&header, 0x300) == old_end {
        if end > u32::MAX.into() {
            return Err(Error::Unsupported(format!(
                "{end} bytes, past what the card's filled size holds"
            )));
        }
        put32(&mut header, 0x300, end);
    }
    // the card's copy of the game's NCCH header
    if header.len() >= 0x1200 && header[0x1100..0x1200] == base.ncch[0x100..0x200] {
        header[0x1100..0x1200].copy_from_slice(&ncch[0x100..0x200]);
    }
    let card_size = le32(&base.header, 0x104) * base.unit;
    if end > card_size {
        return Err(Error::Unsupported(format!(
            "{end} bytes, past the card's {card_size}"
        )));
    }

    let mut layout = Layout::default();
    layout.push(Extent::Bytes(header));
    layout.push(Extent::Bytes(ncch));
    layout.append(prefix);
    layout.append(romfs);
    layout.push(Extent::Input {
        input: 0,
        offset: start + old_len,
        len: old_end - start - old_len,
    });
    if base.len >= card_size {
        layout.push(Extent::Fill {
            byte: 0xFF,
            len: card_size - end,
        });
    }
    Ok(layout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_sort_as_nintendo_s_with_letters_before_underscores() {
        let mut names = [
            "ami_alp01a",
            "amiibo_0001",
            "Amiibocourse",
            "amiibocourse",
            "b",
        ];
        names.sort_by_cached_key(|name| order_key(name));
        assert_eq!(
            names,
            [
                "Amiibocourse",
                "amiibocourse",
                "amiibo_0001",
                "ami_alp01a",
                "b"
            ]
        );
    }

    #[test]
    fn level_3_ends_with_the_last_file_s_data() {
        let mut tree = Tree::default();
        for (path, len) in [("romfs/a", 3), ("romfs/b", 5)] {
            let data = Data::Payload {
                file: path.into(),
                len,
            };
            tree.insert(path.into(), data).unwrap();
        }
        let layout = level3(&tree).unwrap();
        let Extent::Bytes(head) = &layout.extents[0] else {
            unreachable!()
        };
        // a's 3 bytes and 13 of padding, then b's 5, unpadded
        assert_eq!(layout.len(), head.len() as u64 + 16 + 5);
    }

    #[test]
    fn a_folder_s_subfolders_go_together_the_folders_taken_depth_first() {
        let mut tree = Tree::default();
        for path in ["romfs/b/y", "romfs/a/x/deep", "romfs/a/z"] {
            tree.dirs.insert(path.into());
            tree.insert(
                format!("{path}/f"),
                Data::Payload {
                    file: "f".into(),
                    len: 1,
                },
            )
            .unwrap();
        }
        let layout = level3(&tree).unwrap();
        let Extent::Bytes(head) = &layout.extents[0] else {
            unreachable!()
        };
        let (at, len) = (le32(head, 0xC) as usize, le32(head, 0x10) as usize);
        let meta = &head[at..at + len];
        let mut names = Vec::new();
        let mut i = 0;
        while i < meta.len() {
            let n = le32(meta, i + 0x14) as usize;
            let units: Vec<u16> = meta[i + 0x18..i + 0x18 + n]
                .chunks(2)
                .map(|u| u16::from_le_bytes([u[0], u[1]]))
                .collect();
            names.push(String::from_utf16(&units).unwrap());
            i += 0x18 + n.next_multiple_of(4);
        }
        // a's subfolders x and z together, then x's, before b's
        assert_eq!(names, ["", "a", "b", "x", "z", "deep", "y"]);
    }

    #[test]
    fn buckets_are_counted_as_3dstool_counts_them() {
        assert_eq!(
            [0, 2, 3, 8, 18, 19, 20, 200].map(buckets),
            [3, 3, 3, 9, 19, 19, 23, 211]
        );
    }
}
