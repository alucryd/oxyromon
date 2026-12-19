// SPDX-License-Identifier: GPL-3.0-or-later
//! Collect names while walking the files for chunk boundaries. A failed
//! listing drops the optional index without affecting reconstruction.

use super::ctr_card::le32;
use super::*;
use crate::file_index::{MAGIC, MAX_BYTES, MAX_ENTRIES, MAX_PATH, PAGE, Ranges, component, safe};
use std::collections::BTreeMap;

struct FileData {
    size: u64,
    valid: u64,
    extents: Vec<(u64, u64)>,
}

#[derive(Default)]
pub(super) struct Listing {
    entries: BTreeMap<String, Option<FileData>>,
    bytes: usize,
    pub(super) disabled: bool,
}

impl Listing {
    pub(super) fn discard(&mut self) {
        self.disabled = true;
        self.entries.clear();
    }

    fn insert(&mut self, path: String, file: Option<FileData>) -> Option<()> {
        // a duplicate is refused before it is charged, or replaces the first
        if self.disabled
            || !safe(&path)
            || self.entries.len() >= MAX_ENTRIES
            || self.entries.contains_key(&path)
        {
            return None;
        }
        let n = 3 + path.len() + file.as_ref().map_or(0, |f| 20 + 16 * f.extents.len());
        let bytes = self
            .bytes
            .checked_add(n)
            .filter(|&bytes| bytes <= MAX_BYTES)?;
        self.bytes = bytes;
        self.entries.insert(path, file);
        Some(())
    }

    pub(super) fn parent(&mut self, path: &str) -> Option<()> {
        match self.entries.get(path) {
            Some(None) => Some(()),
            Some(Some(_)) => None,
            None => self.dir(path),
        }
    }

    pub(super) fn dir(&mut self, path: &str) -> Option<()> {
        self.insert(path.to_owned(), None)
    }

    pub(super) fn file(&mut self, path: String, offset: u64, len: u64) -> Option<()> {
        let extents = if len == 0 {
            Vec::new()
        } else {
            vec![(offset, len)]
        };
        self.insert(
            path,
            Some(FileData {
                size: len,
                valid: len,
                extents,
            }),
        )
    }

    pub(super) fn vita(
        &mut self,
        files: Vec<(u64, crate::vita::exfat::File)>,
        decrypted: bool,
    ) -> Option<()> {
        for (start, f) in files {
            if decrypted && crate::vita_tree::pfs_metadata(&f.path) {
                continue;
            }
            if !safe(&f.path) {
                return None;
            }
            for (at, _) in f.path.match_indices('/') {
                let parent = &f.path[..at];
                self.parent(parent)?;
            }
            let extents = f
                .extents
                .into_iter()
                .map(|(at, len)| (start + at, len))
                .collect();
            self.insert(
                f.path,
                Some(FileData {
                    size: f.size,
                    valid: f.valid,
                    extents,
                }),
            )?;
        }
        Some(())
    }

    /// The two RomFS formats share directory and file entries. Offsets in
    /// the directory table identify parents, with the root at zero.
    pub(super) fn romfs(
        &mut self,
        root: &str,
        dirs: &[u8],
        files: &[u8],
        base: u64,
        len: u64,
        utf16: bool,
    ) -> Option<()> {
        let name = |bytes: &[u8]| {
            if bytes.len() > MAX_PATH * 2 {
                return None;
            }
            let text = if utf16 {
                let (words, tail) = bytes.as_chunks::<2>();
                if !tail.is_empty() {
                    return None;
                }
                String::from_utf16(
                    &words
                        .iter()
                        .copied()
                        .map(u16::from_le_bytes)
                        .collect::<Vec<_>>(),
                )
                .ok()?
            } else {
                std::str::from_utf8(bytes).ok()?.to_owned()
            };
            component(&text).then_some(text)
        };
        self.dir(root)?;
        let mut paths = HashMap::from([(0, root.to_owned())]);
        let mut at = 0;
        while at < dirs.len() {
            let entry = dirs.get(at..at + 0x18)?;
            let n = le32(entry, 0x14) as usize;
            if n > MAX_PATH * 2 {
                return None;
            }
            if at != 0 {
                let parent = paths.get(&le32(entry, 0))?;
                let child = format!("{parent}/{}", name(dirs.get(at + 0x18..at + 0x18 + n)?)?);
                self.dir(&child)?;
                paths.insert(at as u64, child);
            } else if n != 0 {
                return None;
            }
            at += 0x18 + n.next_multiple_of(4);
        }
        let mut at = 0;
        while at < files.len() {
            let entry = files.get(at..at + 0x20)?;
            let parent = paths.get(&le32(entry, 0))?;
            let n = le32(entry, 0x1c) as usize;
            if n > MAX_PATH * 2 {
                return None;
            }
            let file = name(files.get(at + 0x20..at + 0x20 + n)?)?;
            let offset = super::ctr_card::le64(entry, 8);
            let size = super::ctr_card::le64(entry, 16);
            if offset.checked_add(size)? > len {
                return None;
            }
            self.file(format!("{parent}/{file}"), base + offset, size)?;
            at += 0x20 + n.next_multiple_of(4);
        }
        Some(())
    }

    pub(super) fn encode(self, media: &Media) -> Result<Vec<u8>> {
        if self.entries.is_empty() {
            return Ok(Vec::new());
        }
        let ranges = Ranges::new(media);
        let mut bytes = Vec::with_capacity(self.bytes);
        for (path, file) in self.entries {
            bytes.extend_from_slice(&(path.len() as u16).to_be_bytes());
            bytes.push(u8::from(file.is_none()));
            bytes.extend_from_slice(path.as_bytes());
            if let Some(file) = file {
                if file.size > media.size || file.valid > file.size {
                    return Ok(Vec::new());
                }
                bytes.extend_from_slice(&file.size.to_be_bytes());
                bytes.extend_from_slice(&file.valid.to_be_bytes());
                bytes.extend_from_slice(&(file.extents.len() as u32).to_be_bytes());
                let mut left = file.valid;
                for (start, len) in file.extents {
                    if len > left || !ranges.contains(start, len) {
                        return Ok(Vec::new());
                    }
                    left -= len;
                    bytes.extend_from_slice(&start.to_be_bytes());
                    bytes.extend_from_slice(&len.to_be_bytes());
                }
                if left != 0 {
                    return Ok(Vec::new());
                }
            }
        }
        pack(&bytes)
    }
}

pub(super) fn pack(bytes: &[u8]) -> Result<Vec<u8>> {
    let mut out = MAGIC.to_vec();
    out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
    out.extend_from_slice(&crc32c::crc32c(bytes).to_be_bytes());
    let mut encoder = zstd::bulk::Compressor::new(3)?;
    for page in bytes.chunks(PAGE) {
        let compressed = encoder.compress(page)?;
        let data = if compressed.len() < page.len() {
            &compressed[..]
        } else {
            page
        };
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(data);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_duplicate_is_refused_uncharged_and_keeps_the_first() {
        let mut listing = Listing::default();
        listing.file("a.bin".into(), 0x100, 0x10).unwrap();
        let bytes = listing.bytes;
        assert!(listing.file("a.bin".into(), 0x200, 0x20).is_none());
        assert_eq!(listing.bytes, bytes);
        let Some(Some(file)) = listing.entries.get("a.bin") else {
            panic!("a.bin is a file");
        };
        assert_eq!(file.extents, [(0x100, 0x10)]);
    }

    #[test]
    fn nested_romfs_and_invalid_parent() {
        for utf16 in [false, true] {
            let name = |s: &str| {
                if utf16 {
                    s.encode_utf16()
                        .flat_map(u16::to_le_bytes)
                        .collect::<Vec<_>>()
                } else {
                    s.as_bytes().to_vec()
                }
            };
            let mut dirs = vec![0; 0x30];
            let sub = name("声");
            dirs[0x2c..].copy_from_slice(&(sub.len() as u32).to_le_bytes());
            dirs.extend(sub);
            dirs.resize(dirs.len().next_multiple_of(4), 0);
            let mut files = vec![0; 0x20];
            let file = name("test");
            files[0..4].copy_from_slice(&0x18u32.to_le_bytes());
            files[0x1c..].copy_from_slice(&(file.len() as u32).to_le_bytes());
            files.extend(file);
            let mut listing = Listing::default();
            listing
                .romfs("romfs", &dirs, &files, 100, 20, utf16)
                .unwrap();
            assert!(listing.entries.contains_key("romfs/声/test"));
            files[0] = 1;
            assert!(
                Listing::default()
                    .romfs("romfs", &dirs, &files, 100, 20, utf16)
                    .is_none()
            );
        }
    }
}
