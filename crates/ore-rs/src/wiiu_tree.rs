// SPDX-License-Identifier: MIT OR Apache-2.0
//! A Wii U title's files, as the title's own file system holds them: its
//! `code`, `content` and `meta` folders, read from the contents an ORE
//! stores decrypted, so they need no key and no AES.
//!
//! A title's contents are numbered by its TMD, and content 0 is its file
//! system table (FST): a header, one entry per cluster, which is the
//! content of the same number, then one entry per file or directory, then
//! their names. A file lies in one cluster, at an offset counted in the
//! FST's offset unit. A hashed content is made of 64 KiB blocks, each
//! 0x400 bytes of hashes, then 0xFC00 of data, and a file's offset counts
//! the data alone.

use std::collections::HashMap;

use crate::error::{Error, Result};
use crate::format::{AreaKind, LayerMode};
use crate::reader::Reader;

const FST_MAGIC: u32 = 0x4653_5400;
const BLOCK: u64 = 0x10000;
const HASHES: u64 = 0x400;
const DATA: u64 = BLOCK - HASHES;
/// More clusters than a TMD can number contents is no FST.
const MAX_CLUSTERS: usize = 0x1000;

/// An entry of a title's tree: a directory, or a file and where it lies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    /// From the title's root, `/`-separated, as `code/app.xml`.
    pub path: String,
    /// A file's size; 0 for a directory.
    pub size: u64,
    pub dir: bool,
    /// The content's area, the file's offset in its data, and whether the
    /// content is hashed.
    area: usize,
    start: u64,
    hashed: bool,
}

fn corrupt(what: impl std::fmt::Display) -> Error {
    Error::Corrupt(format!("a Wii U title's file system: {what}"))
}

fn u32_at(bytes: &[u8], at: usize) -> Result<u32> {
    bytes
        .get(at..at + 4)
        .map(|b| u32::from_be_bytes(b.try_into().unwrap()))
        .ok_or_else(|| corrupt("cut short"))
}

/// A content's area, by its index: one the ORE stores decrypted by its
/// title key alone, whole.
struct Content {
    area: usize,
    len: u64,
    hashed: bool,
}

impl Content {
    /// Its data's length: a hashed content's without its hashes.
    fn data_len(&self) -> u64 {
        match self.hashed {
            true => self.len / BLOCK * DATA,
            false => self.len,
        }
    }
}

impl Reader {
    /// The contents of the title stored decrypted, by index: those of an
    /// eShop title written with its ticket, or a disc's game partition's.
    /// A disc's partitions under its disc key have an outer layer, and are
    /// left out, as is a content stored as it was.
    fn wiiu_contents(&self) -> Result<HashMap<u16, Content>> {
        let mut contents = HashMap::new();
        for (area, (kind, len, layers)) in self.wiiu_areas().enumerate() {
            let Some(layers) = layers.filter(|_| kind == AreaKind::Wiiu) else {
                continue;
            };
            let [(0, piece, crypt)] = layers.pieces.as_slice() else {
                continue;
            };
            if layers.outer.is_some() || *piece != len {
                continue;
            }
            let content = Content {
                area,
                len,
                hashed: crypt.mode == LayerMode::Hashed,
            };
            if contents.insert(crypt.index, content).is_some() {
                return Err(corrupt(format!("two contents {}", crypt.index)));
            }
        }
        Ok(contents)
    }

    /// The files and directories of the Wii U title the ORE stores
    /// decrypted, a directory before what it holds, in its FST's order:
    /// none for an ORE of anything else, or of a title written without its
    /// ticket. Entries the title hides, as links, are left out.
    pub fn wiiu_tree(&mut self) -> Result<Vec<TreeEntry>> {
        let contents = self.wiiu_contents()?;
        let Some(fst) = contents.get(&0) else {
            return Ok(Vec::new());
        };
        if fst.hashed {
            return Err(corrupt("a hashed FST"));
        }
        let mut bytes = vec![0; fst.len as usize];
        self.read_area(fst.area, 0, &mut bytes)?;
        parse(&bytes, &contents)
    }

    /// Read `buf` from `offset` into `entry`'s file.
    pub fn read_tree(&mut self, entry: &TreeEntry, offset: u64, buf: &mut [u8]) -> Result<()> {
        if entry.dir
            || offset
                .checked_add(buf.len() as u64)
                .is_none_or(|e| e > entry.size)
        {
            return Err(Error::Unsupported(format!(
                "{} bytes at {offset} of {}",
                buf.len(),
                entry.path
            )));
        }
        let mut at = entry.start + offset;
        let mut buf = buf;
        while !buf.is_empty() {
            let (stored, take) = match entry.hashed {
                true => {
                    let within = at % DATA;
                    let take = (DATA - within).min(buf.len() as u64) as usize;
                    (at / DATA * BLOCK + HASHES + within, take)
                }
                false => (at, buf.len()),
            };
            self.read_area(entry.area, stored, &mut buf[..take])?;
            buf = &mut buf[take..];
            at += take as u64;
        }
        Ok(())
    }
}

/// The tree the FST `bytes` describes, its files in `contents`.
fn parse(bytes: &[u8], contents: &HashMap<u16, Content>) -> Result<Vec<TreeEntry>> {
    if u32_at(bytes, 0)? != FST_MAGIC {
        return Err(corrupt("no FST magic"));
    }
    let unit = u64::from(u32_at(bytes, 4)?);
    let clusters = u32_at(bytes, 8)? as usize;
    if clusters > MAX_CLUSTERS {
        return Err(corrupt(format!("{clusters} clusters")));
    }
    let entries_at = 0x20 + clusters * 0x20;
    // The root's size is how many entries there are, itself included
    let count = u32_at(bytes, entries_at + 8)? as usize;
    let names_at = count
        .checked_mul(0x10)
        .and_then(|n| n.checked_add(entries_at))
        .filter(|&n| n <= bytes.len())
        .ok_or_else(|| corrupt(format!("{count} entries")))?;
    let names = &bytes[names_at..];
    let name = |at: usize| -> Result<&str> {
        let rest = names
            .get(at..)
            .ok_or_else(|| corrupt("a name out of bounds"))?;
        let len = rest
            .iter()
            .position(|&b| b == 0)
            .ok_or_else(|| corrupt("an unterminated name"))?;
        std::str::from_utf8(&rest[..len]).map_err(|_| corrupt("a name not UTF-8"))
    };

    let mut tree = Vec::new();
    // The directories open around the entry: where each ends, and its path
    let mut open: Vec<(usize, String)> = vec![(count, String::new())];
    let mut i = 1;
    while i < count {
        while i >= open.last().unwrap().0 {
            open.pop();
        }
        let entry = &bytes[entries_at + i * 0x10..][..0x10];
        let (flags, end_or_size) = (entry[0], u32_at(entry, 8)?);
        let is_dir = flags & 1 != 0;
        // A hidden entry, and all a hidden directory holds, is skipped
        if flags & 0x80 != 0 {
            i = match is_dir {
                true => (end_or_size as usize).max(i + 1),
                false => i + 1,
            };
            continue;
        }
        let parent = &open.last().unwrap().1;
        let path = match parent.is_empty() {
            true => name(u32_at(entry, 0)? as usize & 0xFF_FFFF)?.to_owned(),
            false => format!("{parent}/{}", name(u32_at(entry, 0)? as usize & 0xFF_FFFF)?),
        };
        if is_dir {
            let end = end_or_size as usize;
            if end <= i || end > open.last().unwrap().0 {
                return Err(corrupt(format!("directory {path} out of bounds")));
            }
            tree.push(TreeEntry {
                path: path.clone(),
                size: 0,
                dir: true,
                area: 0,
                start: 0,
                hashed: false,
            });
            open.push((end, path));
        } else {
            let cluster = u16::from_be_bytes([entry[0xE], entry[0xF]]);
            let content = contents.get(&cluster).ok_or_else(|| {
                corrupt(format!("{path} in content {cluster}, not stored decrypted"))
            })?;
            let start = u64::from(u32_at(entry, 4)?) * unit;
            let size = u64::from(end_or_size);
            if start + size > content.data_len() {
                return Err(corrupt(format!("{path} past its content's end")));
            }
            tree.push(TreeEntry {
                path,
                size,
                dir: false,
                area: content.area,
                start,
                hashed: content.hashed,
            });
        }
        i += 1;
    }
    Ok(tree)
}
