// SPDX-License-Identifier: MIT OR Apache-2.0
//! Optional file tree (SPEC §6.3). Only tree access reads this region.

use crate::Reader;
use crate::error::{Error, Result};
use crate::format::{AreaKind, Cursor, Media};
use crate::source::read_exact_at;
use crate::wiiu_tree::{At, TreeEntry};

pub(crate) const FLAG: u32 = 1;
pub(crate) const PAGE: usize = 65536;
pub(crate) const MAX_BYTES: usize = 64 << 20;
pub(crate) const MAX_ENTRIES: usize = 1 << 19;
pub(crate) const MAX_PATH: usize = 4096;
pub(crate) const MAGIC: &[u8; 4] = b"OFT1";

fn bad() -> Error {
    Error::Corrupt("invalid ORE file index".into())
}

pub(crate) fn component(name: &str) -> bool {
    !matches!(name, "" | "." | "..") && !name.contains(['/', '\\', ':', '\0'])
}

pub(crate) fn safe(path: &str) -> bool {
    path.len() <= MAX_PATH && path.split('/').all(component)
}

/// Merge adjacent byte-addressable areas once. Even a hostile collection of
/// repeated extents costs only a binary search per extent.
pub(crate) struct Ranges(Vec<(u64, u64)>);

impl Ranges {
    pub(crate) fn new(media: &Media) -> Self {
        let mut spans: Vec<_> = media
            .areas
            .iter()
            .filter(|area| {
                matches!(
                    (media.platform.as_str(), area.kind),
                    ("nds" | "dsi" | "3ds", AreaKind::Raw)
                        | ("3ds", AreaKind::Ncch)
                        | ("switch", AreaKind::Ctr)
                        | ("vita", AreaKind::Raw | AreaKind::VitaPfs)
                )
            })
            .map(|a| (a.start, a.start + a.len))
            .collect();
        spans.sort_unstable();
        let mut ranges: Vec<(u64, u64)> = Vec::new();
        for (start, end) in spans {
            if let Some(last) = ranges.last_mut()
                && last.1 == start
            {
                last.1 = end;
            } else {
                ranges.push((start, end));
            }
        }
        Self(ranges)
    }

    pub(crate) fn contains(&self, start: u64, len: u64) -> bool {
        let i = self.0.partition_point(|&(_, end)| end <= start);
        self.0
            .get(i)
            .is_some_and(|&(from, end)| from <= start && len > 0 && len <= end - start)
    }
}

impl Reader {
    pub(crate) fn index_bytes(&self) -> Result<Option<Vec<u8>>> {
        let h = &self.header;
        if h.flags_optional & FLAG == 0 {
            return Ok(None);
        }
        let start = h.index_offset.checked_add(h.index_len).ok_or_else(bad)?;
        let len = h.meta_offset.checked_sub(start).ok_or_else(bad)?;
        if !(12..=(12 + MAX_BYTES + 4 * (MAX_BYTES / PAGE)) as u64).contains(&len) {
            return Err(bad());
        }
        let mut bytes = vec![0; len as usize];
        read_exact_at(&*self.file, &mut bytes, start)?;
        Ok(Some(bytes))
    }

    /// Whether this ORE advertises a file index. No bytes are read here.
    pub fn has_file_index(&self) -> bool {
        self.header.flags_optional & FLAG != 0
    }

    /// Read just the optional file index. A malformed index is an error
    /// here but does not prevent reads of the original image.
    pub fn indexed_tree(&self) -> Result<Option<Vec<TreeEntry>>> {
        let Some(bytes) = self.index_bytes()? else {
            return Ok(None);
        };
        let raw = unpack(&bytes)?;
        parse(&raw, &Ranges::new(&self.meta.media), self.size()).map(Some)
    }
}

fn unpack(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut input = Cursor::new(bytes);
    if input.take(4)? != MAGIC {
        return Err(bad());
    }
    let len = u32::from_be_bytes(input.be()?) as usize;
    let crc = u32::from_be_bytes(input.be()?);
    if !(1..=MAX_BYTES).contains(&len) {
        return Err(bad());
    }
    let mut out = Vec::new();
    let mut decoder = zstd::bulk::Decompressor::new()?;
    decoder.set_parameter(zstd::zstd_safe::DParameter::WindowLogMax(16))?;
    while out.len() < len {
        let n = u32::from_be_bytes(input.be()?) as usize;
        let size = PAGE.min(len - out.len());
        if n == 0 || n > size {
            return Err(bad());
        }
        let page = input.take(n)?;
        if n == size {
            out.extend_from_slice(page);
        } else {
            if zstd::zstd_safe::find_frame_compressed_size(page).ok() != Some(n) {
                return Err(bad());
            }
            let start = out.len();
            out.resize(start + size, 0);
            if decoder
                .decompress_to_buffer(page, &mut out[start..])
                .map_err(|_| bad())?
                != size
            {
                return Err(bad());
            }
        }
    }
    if !input.is_empty() || crc32c::crc32c(&out) != crc {
        return Err(bad());
    }
    Ok(out)
}

fn parse(bytes: &[u8], ranges: &Ranges, logical_size: u64) -> Result<Vec<TreeEntry>> {
    let mut input = Cursor::new(bytes);
    let mut entries: Vec<TreeEntry> = Vec::new();
    let mut last_parent = None;
    while !input.is_empty() {
        let n = u16::from_be_bytes(input.be()?) as usize;
        let flags = input.u8()?;
        let path = std::str::from_utf8(input.take(n)?).map_err(|_| bad())?;
        if entries.len() >= MAX_ENTRIES
            || !safe(path)
            || entries
                .last()
                .is_some_and(|prev| prev.path.as_str() >= path)
            || flags > 2
        {
            return Err(bad());
        }
        // Strict ordering keeps a validated directory unique. Siblings
        // can share its check without searching the growing tree again.
        if let Some((parent, _)) = path.rsplit_once('/')
            && last_parent != Some(parent)
        {
            let i = entries
                .binary_search_by(|e| e.path.as_str().cmp(parent))
                .map_err(|_| bad())?;
            if !entries[i].dir {
                return Err(bad());
            }
            last_parent = Some(parent);
        }
        let (size, at) = if flags == 1 {
            (0, At::Dir)
        } else {
            let size = u64::from_be_bytes(input.be()?);
            let valid = u64::from_be_bytes(input.be()?);
            let count = u32::from_be_bytes(input.be()?) as usize;
            if valid > size || size > logical_size || count > (bytes.len() - input.at) / 16 {
                return Err(bad());
            }
            let mut left = valid;
            // Most files have just one extent. Cap the initial allocation
            // even for counts that fit in the remaining input.
            let mut extents = Vec::with_capacity(count.min(4));
            for _ in 0..count {
                let start = u64::from_be_bytes(input.be()?);
                let len = u64::from_be_bytes(input.be()?);
                if !ranges.contains(start, len) {
                    return Err(bad());
                }
                left = left.checked_sub(len).ok_or_else(bad)?;
                extents.push((start, len));
            }
            if left != 0 {
                return Err(bad());
            }
            let digest = if flags == 2 { Some(input.be()?) } else { None };
            (
                size,
                At::Extents {
                    extents,
                    valid,
                    digest,
                },
            )
        };
        entries.push(TreeEntry {
            path: path.into(),
            size,
            dir: flags == 1,
            at,
        });
    }
    if entries.is_empty() {
        return Err(bad());
    }
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn vector(name: &str) -> Reader {
        Reader::open(
            &Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("spec/vectors")
                .join(name),
        )
        .unwrap()
    }

    #[test]
    fn only_tree_access_depends_on_the_listing() {
        let good = vector("files.ore");
        let mut bad = vector("files-bad-crc.ore");
        assert_eq!(good.header.logical_hash, bad.header.logical_hash);
        assert!(bad.tree().is_err());
        let mut image = vec![0; bad.size() as usize];
        bad.read_at(0, &mut image).unwrap();
        assert_eq!(blake3::hash(&image).as_bytes(), &bad.header.logical_hash);
        let mut legacy = vector("vita.ore");
        legacy.header.flags_optional = 0;
        assert_eq!(legacy.tree().unwrap(), legacy.vita_tree().unwrap());
        let mut legacy = good;
        legacy.header.flags_optional = 0;
        assert!(legacy.tree().unwrap().is_empty());
    }

    #[test]
    fn rejects_damaged_pages_and_excessive_lengths() {
        let bytes = vector("files.ore").index_bytes().unwrap().unwrap();
        let raw = unpack(&bytes).unwrap();
        for at in [0, 4, 8, 12, 16, bytes.len() - 1] {
            let mut damaged = bytes.clone();
            damaged[at] ^= 0xff;
            assert!(unpack(&damaged).is_err());
        }
        let mut plain = MAGIC.to_vec();
        let n = (raw.len() as u32).to_be_bytes();
        plain.extend_from_slice(&n);
        plain.extend_from_slice(&crc32c::crc32c(&raw).to_be_bytes());
        plain.extend_from_slice(&n);
        plain.extend_from_slice(&raw);
        assert_eq!(unpack(&plain).unwrap(), raw);
        plain.push(0);
        assert!(unpack(&plain).is_err());
    }

    fn file(name: &str, extents: &[(u64, u64)], size: u64) -> Vec<u8> {
        let mut data = (name.len() as u16).to_be_bytes().to_vec();
        data.push(0);
        data.extend_from_slice(name.as_bytes());
        data.extend_from_slice(&size.to_be_bytes());
        data.extend_from_slice(&extents.iter().map(|e| e.1).sum::<u64>().to_be_bytes());
        data.extend_from_slice(&(extents.len() as u32).to_be_bytes());
        for &(start, len) in extents {
            data.extend_from_slice(&start.to_be_bytes());
            data.extend_from_slice(&len.to_be_bytes());
        }
        data
    }

    #[test]
    fn paths_counts_and_extents_are_checked_before_use() {
        let ranges = Ranges(vec![(0, 10), (20, 30)]);
        let invalid = |raw: &[u8]| assert!(parse(raw, &ranges, 30).is_err());
        for path in [
            "",
            ".",
            "..",
            "a/../b",
            "/a",
            "C:x",
            "a\\b",
            "a\0b",
            "a//b",
            "missing/parent",
        ] {
            invalid(&file(path, &[], 0));
        }
        for extent in [(9, 2), (10, 1), (u64::MAX, 2), (0, 0)] {
            invalid(&file("a", &[extent], 2))
        }
        let a = file("a", &[], 0);
        for b in ["a", "a/b", "A"] {
            invalid(&[a.clone(), file(b, &[], 0)].concat())
        }
        let mut huge = a;
        huge[20..24].fill(0xff);
        invalid(&huge);
        invalid(&file("a", &[(0, 2)], 1));
        let mut short = file("a", &[(0, 2)], 3);
        short[19] = 3;
        invalid(&short);
    }

    #[test]
    fn siblings_reuse_only_their_own_directory() {
        let dir = |path: &str| {
            let mut data = (path.len() as u16).to_be_bytes().to_vec();
            data.push(1);
            data.extend_from_slice(path.as_bytes());
            data
        };
        let ranges = Ranges(vec![(0, 10)]);
        let mut data = dir("a");
        data.extend(file("a/empty", &[], 0));
        data.extend(file("a/parts", &[(2, 1), (0, 2)], 3));
        data.extend(dir("a/sub"));
        data.extend(file("a/sub/item", &[(0, 1)], 1));
        data.extend(file("a/z", &[], 0));
        let entries = parse(&data, &ranges, 10).unwrap();
        assert_eq!(entries.len(), 6);
        assert_eq!(entries[2].size, 3);
        assert_eq!(entries[4].path, "a/sub/item");

        for path in ["a/z/child", "aa/missing"] {
            let mut invalid = data.clone();
            invalid.extend(file(path, &[], 0));
            assert!(parse(&invalid, &ranges, 10).is_err());
        }
        data.extend(dir("aa"));
        data.extend(file("aa/child", &[], 0));
        assert_eq!(parse(&data, &ranges, 10).unwrap().len(), 8);
    }

    #[test]
    fn fragmented_files_zero_tail_and_digest_claims() {
        let mut reader = vector("files.ore");
        let mut data = file("x", &[(16, 3), (0, 4)], 9);
        let mut expected = [0; 9];
        reader.read_at(16, &mut expected[..3]).unwrap();
        reader.read_at(0, &mut expected[3..7]).unwrap();
        data[2] = 2;
        data.extend_from_slice(blake3::hash(&expected).as_bytes());
        let ranges = Ranges::new(&reader.meta.media);
        let entry = &parse(&data, &ranges, reader.size()).unwrap()[0];
        let mut part = [0; 6];
        reader.read_tree(entry, 2, &mut part).unwrap();
        assert_eq!(part, expected[2..8]);
        let mut all = [0; 9];
        reader.read_tree(entry, 0, &mut all).unwrap();
        assert_eq!(all, expected);
        *data.last_mut().unwrap() ^= 1;
        let wrong = &parse(&data, &ranges, reader.size()).unwrap()[0];
        assert!(reader.read_tree(wrong, 0, &mut all).is_err());
    }
}
