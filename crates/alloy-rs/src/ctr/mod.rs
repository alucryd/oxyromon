//! 3DS game cards, plaintext as No-Intro's decrypted DAT lists them: an
//! NCSD header, then NCCH partitions, the first the game's, whose RomFS
//! holds its files under its IVFC hash levels.

pub mod v1;

use std::collections::BTreeMap;

use sha2::{Digest, Sha256};

use crate::layout::Sources;
use crate::tree::{Data, Tree};
use crate::{Error, Result};

/// An IVFC level's block, each hashed by the level above it.
pub const BLOCK: u64 = 0x1000;

/// Past this, a RomFS's metadata is taken as garbage.
const MAX_META: u64 = 64 << 20;

pub(crate) fn le32(bytes: &[u8], at: usize) -> u64 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()).into()
}

pub(crate) fn le64(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

fn corrupt(message: impl Into<String>) -> Error {
    Error::Corrupt(message.into())
}

/// A card, as much of it as a builder needs.
#[derive(Debug, Clone)]
pub struct Card {
    /// The image's length, the card's size or less when it is trimmed.
    pub len: u64,
    /// The NCSD's media unit, in which its partition table counts.
    pub unit: u64,
    /// Everything before the first partition: the NCSD header and the
    /// card's info.
    pub header: Vec<u8>,
    /// Each partition's start and length, in bytes, zero when absent.
    pub partitions: [(u64, u64); 8],
    /// The first partition's NCCH header.
    pub ncch: Vec<u8>,
    /// Its media unit: 512 times a power of two, which is what makes
    /// the builder's divisions in it exact and reconciles them with
    /// its other boundary, 4 KiB.
    pub ncch_unit: u64,
    /// Where its RomFS starts, in the image.
    pub romfs: u64,
    /// The game partition's files, under `exefs/` and `romfs/`.
    pub tree: Tree,
}

/// The SHA-256 of each `BLOCK` of `bytes`, the last padded with zeros.
pub(crate) fn hashes(bytes: &[u8]) -> Vec<u8> {
    let mut blocks = BlockHasher::default();
    blocks.update(bytes);
    blocks.finish()
}

/// SHA-256 of each `BLOCK` of a stream, as a level of IVFC holds them.
#[derive(Default)]
pub(crate) struct BlockHasher {
    block: Vec<u8>,
    hashes: Vec<u8>,
}

impl BlockHasher {
    pub(crate) fn update(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let n = (BLOCK as usize - self.block.len()).min(bytes.len());
            self.block.extend_from_slice(&bytes[..n]);
            bytes = &bytes[n..];
            if self.block.len() == BLOCK as usize {
                self.hashes.extend_from_slice(&Sha256::digest(&self.block));
                self.block.clear();
            }
        }
    }

    pub(crate) fn finish(mut self) -> Vec<u8> {
        if !self.block.is_empty() {
            self.block.resize(BLOCK as usize, 0);
            self.hashes.extend_from_slice(&Sha256::digest(&self.block));
        }
        self.hashes
    }
}

fn read(sources: &mut Sources, input: usize, at: u64, len: u64) -> Result<Vec<u8>> {
    let mut buf = vec![0; len as usize];
    sources.read_input(input, at, &mut buf)?;
    Ok(buf)
}

/// A RomFS entry's name: UTF-16LE, a name of a path.
fn name(bytes: &[u8]) -> Result<String> {
    let units: Vec<u16> = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&unit| u16::from_le_bytes(unit))
        .collect();
    let name = String::from_utf16(&units).map_err(|_| corrupt("a RomFS name is not UTF-16"))?;
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\']) {
        return Err(corrupt(format!("RomFS name \"{name}\"")));
    }
    Ok(name)
}

const EXEFS_FILES: usize = 10;
const EXEFS_HEADER: u64 = 0x200;

fn exefs_name(name: &str) -> bool {
    (1..=8).contains(&name.len())
        && name != "."
        && name != ".."
        && name.bytes().all(|b| (0x20..=0x7e).contains(&b))
        && !name.contains(['/', '\\', ':'])
}

/// ExeFS offsets count from the end of its fixed-size header. Use the
/// names on the card, including the leading dot of `.code`.
fn read_exefs(
    sources: &mut Sources,
    input: usize,
    start: u64,
    len: u64,
    tree: &mut Tree,
) -> Result<()> {
    let header = read(sources, input, start, EXEFS_HEADER)?;
    tree.dirs.insert("exefs".into());
    for entry in header.as_chunks::<16>().0.iter().take(EXEFS_FILES) {
        if *entry == [0; 16] {
            continue;
        }
        let name = std::str::from_utf8(&entry[..8])
            .map_err(|_| corrupt("an ExeFS name is not ASCII"))?
            .trim_end_matches('\0');
        if !exefs_name(name) {
            return Err(corrupt(format!("invalid ExeFS name {name:?}")));
        }
        let offset = EXEFS_HEADER + le32(entry, 8);
        let size = le32(entry, 12);
        if offset + size > len {
            return Err(corrupt(format!("{name:?} past the ExeFS")));
        }
        let data = Data::Input {
            input,
            offset: start + offset,
            len: size,
        };
        if tree.files.insert(format!("exefs/{name}"), data).is_some() {
            return Err(corrupt(format!("duplicate ExeFS name {name:?}")));
        }
    }
    Ok(())
}

/// The RomFS's folders and files, from its level 3, the hashes of the levels
/// above it left to the builder.
fn read_romfs(
    sources: &mut Sources,
    input: usize,
    romfs: u64,
    romfs_len: u64,
    tree: &mut Tree,
) -> Result<()> {
    let ivfc = read(sources, input, romfs, 0x60)?;
    if ivfc[..4] != *b"IVFC" || le32(&ivfc, 4) != 0x10000 {
        return Err(corrupt("no IVFC header"));
    }
    let (master, info) = (le32(&ivfc, 8), le32(&ivfc, 0x54));
    if (0..3).any(|k| le32(&ivfc, 0x1C + 0x18 * k) != 12) {
        return Err(Error::Unsupported("IVFC blocks other than 4 KiB".into()));
    }
    // the master hash on 16 bytes past the header
    let l3 = romfs + (info.next_multiple_of(16) + master).next_multiple_of(BLOCK);
    let l3_len = le64(&ivfc, 0x44);
    if l3
        .checked_add(l3_len)
        .is_none_or(|end| end > romfs + romfs_len)
    {
        return Err(corrupt("level 3 past the RomFS"));
    }

    let head = read(sources, input, l3, 0x28)?;
    let (dir_meta, dir_len) = (le32(&head, 0xC), le32(&head, 0x10));
    let (file_meta, file_len) = (le32(&head, 0x1C), le32(&head, 0x20));
    let data = le32(&head, 0x24);
    // the root folder's entry at least
    if le32(&head, 0) != 0x28
        || !(0x18..=MAX_META).contains(&dir_len)
        || file_len > MAX_META
        || dir_meta + dir_len > l3_len
        || file_meta + file_len > l3_len
    {
        return Err(corrupt("RomFS metadata"));
    }

    tree.dirs.insert("romfs".into());
    let dir_bytes = read(sources, input, l3 + dir_meta, dir_len)?;
    let mut dirs = BTreeMap::from([(0, "romfs".to_string())]);
    let mut at = 0x18 + (le32(&dir_bytes, 0x14) as usize).next_multiple_of(4);
    while at + 0x18 <= dir_bytes.len() {
        let len = le32(&dir_bytes, at + 0x14) as usize;
        let bytes = dir_bytes
            .get(at + 0x18..at + 0x18 + len)
            .ok_or_else(|| corrupt("a RomFS folder's name"))?;
        // a parent comes before its children
        let parent = dirs
            .get(&le32(&dir_bytes, at))
            .filter(|_| le32(&dir_bytes, at) < at as u64)
            .ok_or_else(|| corrupt("a RomFS folder's parent"))?;
        let path = format!("{parent}/{}", name(bytes)?);
        if !tree.dirs.insert(path.clone()) {
            return Err(corrupt(format!("\"{path}\" twice")));
        }
        dirs.insert(at as u64, path);
        at += 0x18 + len.next_multiple_of(4);
    }

    let file_bytes = read(sources, input, l3 + file_meta, file_len)?;
    let mut at = 0;
    while at + 0x20 <= file_bytes.len() {
        let len = le32(&file_bytes, at + 0x1C) as usize;
        let bytes = file_bytes
            .get(at + 0x20..at + 0x20 + len)
            .ok_or_else(|| corrupt("a RomFS file's name"))?;
        let parent = dirs
            .get(&le32(&file_bytes, at))
            .ok_or_else(|| corrupt("a RomFS file's folder"))?;
        let path = format!("{parent}/{}", name(bytes)?);
        let (offset, size) = (le64(&file_bytes, at + 8), le64(&file_bytes, at + 0x10));
        if data
            .checked_add(offset)
            .and_then(|start| start.checked_add(size))
            .is_none_or(|end| end > l3_len)
        {
            return Err(corrupt(format!("\"{path}\" past level 3")));
        }
        if tree.dirs.contains(&path) || tree.files.contains_key(&path) {
            return Err(corrupt(format!("\"{path}\" twice")));
        }
        let data = Data::Input {
            input,
            offset: l3 + data + offset,
            len: size,
        };
        tree.files.insert(path, data);
        at += 0x20 + len.next_multiple_of(4);
    }
    Ok(())
}

/// Input `input`'s card, `len` bytes long.
pub fn read_card(sources: &mut Sources, input: usize, len: u64) -> Result<Card> {
    let ncsd = read(sources, input, 0, 0x200)?;
    if ncsd[0x100..0x104] != *b"NCSD" {
        return Err(Error::BadMagic {
            expected: "NCSD".into(),
            found: String::from_utf8_lossy(&ncsd[0x100..0x104]).into(),
        });
    }
    let unit = 0x200 << ncsd[0x18E].min(16);
    let partitions: [(u64, u64); 8] = std::array::from_fn(|i| {
        (
            le32(&ncsd, 0x120 + 8 * i) * unit,
            le32(&ncsd, 0x124 + 8 * i) * unit,
        )
    });
    let (start, size) = partitions[0];
    if start < 0x200 || size == 0 || start + size > len {
        return Err(corrupt("no game partition"));
    }
    for &(other, other_size) in &partitions[1..] {
        if other_size > 0 && (other < start + size || other + other_size > len) {
            return Err(Error::Unsupported(
                "a partition before the game's, or past the image".into(),
            ));
        }
    }
    let header = read(sources, input, 0, start)?;

    let ncch = read(sources, input, start, 0x200)?;
    if ncch[0x100..0x104] != *b"NCCH" {
        return Err(Error::BadMagic {
            expected: "NCCH".into(),
            found: String::from_utf8_lossy(&ncch[0x100..0x104]).into(),
        });
    }
    // NoCrypto
    if ncch[0x18F] & 4 == 0 {
        return Err(Error::Unsupported(
            "an encrypted NCCH: decrypt the card first".into(),
        ));
    }
    let ncch_unit = 0x200 << ncch[0x18E].min(16);
    let romfs = start + le32(&ncch, 0x1B0) * ncch_unit;
    let romfs_len = le32(&ncch, 0x1B4) * ncch_unit;
    if romfs_len == 0 || romfs + romfs_len != start + le32(&ncch, 0x104) * ncch_unit {
        return Err(Error::Unsupported(
            "a game partition whose RomFS is not last".into(),
        ));
    }

    if romfs < start + 0x200 || romfs + romfs_len > start + size {
        return Err(corrupt("RomFS outside the game partition"));
    }
    let mut tree = Tree::default();
    let exefs = start + le32(&ncch, 0x1A0) * ncch_unit;
    let exefs_len = le32(&ncch, 0x1A4) * ncch_unit;
    if exefs_len != 0 {
        if exefs < start + 0x200 || exefs + exefs_len > romfs {
            return Err(corrupt(
                "ExeFS outside the game partition or overlapping the RomFS",
            ));
        }
        read_exefs(sources, input, exefs, exefs_len, &mut tree)?;
    }

    read_romfs(sources, input, romfs, romfs_len, &mut tree)?;

    Ok(Card {
        len,
        unit,
        header,
        partitions,
        ncch,
        ncch_unit,
        romfs,
        tree,
    })
}

#[cfg(test)]
mod tests;
