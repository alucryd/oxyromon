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
/// The largest FST read: a title's runs to about 1.5 MiB for 30,000 files,
/// and a crafted index may declare gigabytes, which would abort on its
/// allocation rather than fail.
const MAX_FST: u64 = 32 << 20;

/// An entry of a title's tree, or a game card's: a directory, or a file and
/// where it lies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeEntry {
    /// From the tree's root, `/`-separated, as `code/app.xml`.
    pub path: String,
    /// A file's size; 0 for a directory.
    pub size: u64,
    pub dir: bool,
    pub(crate) at: At,
}

/// Where a file of a tree lies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum At {
    /// Nowhere: a directory.
    Dir,
    /// A Wii U content's area, the file's offset in its data, and whether
    /// the content is hashed.
    Content {
        area: usize,
        start: u64,
        hashed: bool,
    },
    /// A game card's file: its extents in the logical stream, as
    /// `(offset, length)`, holding its first `valid` bytes, zeros after.
    Extents {
        extents: Vec<(u64, u64)>,
        valid: u64,
        digest: Option<[u8; 32]>,
    },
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
        if fst.len > MAX_FST {
            return Err(corrupt(format!("an FST of {} bytes", fst.len)));
        }
        let mut bytes = vec![0; fst.len as usize];
        self.read_area(fst.area, 0, &mut bytes)?;
        parse(&bytes, &contents)
    }

    /// The optional indexed tree, falling back to the native Wii U, Switch or
    /// Vita filesystem when absent. Other unindexed images have no tree.
    /// Paths and contents are claims. Verify files before relying on them.
    pub fn tree(&mut self) -> Result<Vec<TreeEntry>> {
        if let Some(entries) = self.indexed_tree()? {
            return Ok(entries);
        }
        if self.platform() == "switch" {
            return self.switch_tree();
        }
        let tree = self.wiiu_tree()?;
        match tree.is_empty() {
            true => self.vita_tree(),
            false => Ok(tree),
        }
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
        let (area, start, hashed) = match &entry.at {
            At::Content {
                area,
                start,
                hashed,
            } => (*area, *start, *hashed),
            At::Extents {
                extents,
                valid,
                digest,
            } => {
                self.read_extents(extents, *valid, offset, buf)?;
                if offset == 0
                    && buf.len() as u64 == entry.size
                    && let Some(expected) = digest
                    && blake3::hash(buf).as_bytes() != expected
                {
                    return Err(Error::Corrupt("indexed file BLAKE3 mismatch".into()));
                }
                return Ok(());
            }
            At::Dir => unreachable!("a directory is refused above"),
        };
        let mut at = start + offset;
        let mut buf = buf;
        while !buf.is_empty() {
            let (stored, take) = match hashed {
                true => {
                    let within = at % DATA;
                    let take = (DATA - within).min(buf.len() as u64) as usize;
                    (at / DATA * BLOCK + HASHES + within, take)
                }
                false => (at, buf.len()),
            };
            self.read_area(area, stored, &mut buf[..take])?;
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
        // A directory ends past itself, within the one holding it: a
        // hidden one too, lest what it holds surface under another
        let end = end_or_size as usize;
        if is_dir && (end <= i || end > open.last().unwrap().0) {
            return Err(corrupt(format!("directory entry {i} out of bounds")));
        }
        // A hidden entry, and all a hidden directory holds, is skipped
        if flags & 0x80 != 0 {
            i = if is_dir { end } else { i + 1 };
            continue;
        }
        let parent = &open.last().unwrap().1;
        let path = match parent.is_empty() {
            true => name(u32_at(entry, 0)? as usize & 0xFF_FFFF)?.to_owned(),
            false => format!("{parent}/{}", name(u32_at(entry, 0)? as usize & 0xFF_FFFF)?),
        };
        if is_dir {
            tree.push(TreeEntry {
                path: path.clone(),
                size: 0,
                dir: true,
                at: At::Dir,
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
                at: At::Content {
                    area: content.area,
                    start,
                    hashed: content.hashed,
                },
            });
        }
        i += 1;
    }
    Ok(tree)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// An FST entry: its flags, name offset, offset or parent, size or end,
    /// and cluster.
    fn entry(flags: u8, name: u32, offset: u32, size: u32, cluster: u16) -> [u8; 16] {
        let mut e = [0; 16];
        e[..4].copy_from_slice(&(name | u32::from(flags) << 24).to_be_bytes());
        e[4..8].copy_from_slice(&offset.to_be_bytes());
        e[8..12].copy_from_slice(&size.to_be_bytes());
        e[14..].copy_from_slice(&cluster.to_be_bytes());
        e
    }

    /// An FST of `clusters` clusters, an offset unit of 1, the root first.
    fn fst(clusters: u32, entries: &[[u8; 16]], names: &[u8]) -> Vec<u8> {
        let mut bytes = vec![0; 0x20 + clusters as usize * 0x20];
        bytes[..4].copy_from_slice(&FST_MAGIC.to_be_bytes());
        bytes[4..8].copy_from_slice(&1u32.to_be_bytes());
        bytes[8..12].copy_from_slice(&clusters.to_be_bytes());
        bytes.extend(entry(1, 0, 0, entries.len() as u32 + 1, 0));
        for e in entries {
            bytes.extend(e);
        }
        bytes.extend(names);
        bytes
    }

    /// Content 1, unhashed, 100 bytes long.
    fn contents() -> HashMap<u16, Content> {
        let content = Content {
            area: 7,
            len: 100,
            hashed: false,
        };
        HashMap::from([(1, content)])
    }

    const NAMES: &[u8] = b"\0code\0app.xml\0";

    fn error(bytes: &[u8]) -> String {
        parse(bytes, &contents()).unwrap_err().to_string()
    }

    #[test]
    fn a_tree_parses() {
        let bytes = fst(2, &[entry(1, 1, 0, 3, 0), entry(0, 6, 10, 20, 1)], NAMES);
        let tree = parse(&bytes, &contents()).unwrap();
        let paths: Vec<_> = tree
            .iter()
            .map(|e| (e.path.as_str(), e.dir, e.size))
            .collect();
        assert_eq!(paths, [("code", true, 0), ("code/app.xml", false, 20)]);
        assert_eq!(
            tree[1].at,
            At::Content {
                area: 7,
                start: 10,
                hashed: false
            }
        );
    }

    #[test]
    fn a_hostile_fst_fails_where_it_is_wrong() {
        let good = [entry(1, 1, 0, 3, 0), entry(0, 6, 10, 20, 1)];
        let mut bytes = fst(2, &good, NAMES);
        bytes[0] = 0;
        assert!(error(&bytes).contains("no FST magic"));

        let mut bytes = fst(2, &good, NAMES);
        bytes[8..12].copy_from_slice(&0x1001u32.to_be_bytes());
        assert!(error(&bytes).contains("4097 clusters"));

        assert!(error(&fst(2, &good, NAMES)[..0x40]).contains("cut short"));

        let mut bytes = fst(2, &good, NAMES);
        let root_size = 0x20 + 2 * 0x20 + 8;
        bytes[root_size..root_size + 4].copy_from_slice(&1000u32.to_be_bytes());
        assert!(error(&bytes).contains("1000 entries"));

        // A directory ending before itself, or past the one holding it,
        // hidden or not
        for flags in [1, 0x81] {
            let bytes = fst(
                2,
                &[entry(flags, 1, 0, 1, 0), entry(0, 6, 10, 20, 1)],
                NAMES,
            );
            assert!(error(&bytes).contains("out of bounds"), "{flags:#x}");
            let bytes = fst(
                2,
                &[entry(flags, 1, 0, 9, 0), entry(0, 6, 10, 20, 1)],
                NAMES,
            );
            assert!(error(&bytes).contains("out of bounds"), "{flags:#x}");
        }

        let bytes = fst(2, &[entry(1, 100, 0, 3, 0), entry(0, 6, 10, 20, 1)], NAMES);
        assert!(error(&bytes).contains("name out of bounds"));
        let bytes = fst(
            2,
            &[entry(1, 1, 0, 3, 0), entry(0, 6, 10, 20, 1)],
            b"\0code\0app",
        );
        assert!(error(&bytes).contains("unterminated"));
        let bytes = fst(
            2,
            &[entry(1, 1, 0, 3, 0), entry(0, 6, 10, 20, 1)],
            b"\0co\xFFe\0app.xml\0",
        );
        assert!(error(&bytes).contains("not UTF-8"));

        let bytes = fst(2, &[entry(1, 1, 0, 3, 0), entry(0, 6, 10, 20, 2)], NAMES);
        assert!(error(&bytes).contains("not stored decrypted"));
        let bytes = fst(2, &[entry(1, 1, 0, 3, 0), entry(0, 6, 90, 20, 1)], NAMES);
        assert!(error(&bytes).contains("past its content's end"));
    }

    #[test]
    fn a_hidden_directory_is_skipped_whole() {
        let names = b"\0code\0app.xml\0link\0x\0";
        let bytes = fst(
            2,
            &[
                entry(0x81, 14, 0, 3, 0),
                entry(0, 19, 0, 5, 1),
                entry(1, 1, 0, 5, 0),
                entry(0, 6, 10, 20, 1),
            ],
            names,
        );
        let tree = parse(&bytes, &contents()).unwrap();
        let paths: Vec<_> = tree.iter().map(|e| e.path.as_str()).collect();
        assert_eq!(paths, ["code", "code/app.xml"]);
    }
}
