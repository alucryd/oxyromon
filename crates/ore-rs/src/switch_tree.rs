// SPDX-License-Identifier: MIT OR Apache-2.0
//! Native Switch tree, independent of the optional index and writer.
//! Layouts: https://switchbrew.org/wiki/NCA_Format and
//! https://switchbrew.org/wiki/Gamecard_Format

use crate::error::{Error, Result};
use crate::file_index::{MAX_BYTES, MAX_ENTRIES, MAX_PATH, component};
use crate::format::{AreaKind, MEDIA_GAMECARD};
use crate::wiiu_tree::{At, TreeEntry};
use crate::{Reader, xts};
use std::borrow::Cow;
use std::collections::{BTreeMap, btree_map::Entry};

fn bad() -> Error {
    Error::Corrupt("invalid Switch file system".into())
}

/// Count names before checking keys so the writer and native walk agree
/// even if only one of a card's copies has a readable header.
#[derive(Default)]
pub(crate) struct CardNames<'a> {
    // Last partition seen in root HFS0 order, and whether the name repeats.
    names: BTreeMap<&'a str, (usize, bool)>,
}

impl<'a> CardNames<'a> {
    pub(crate) fn collect(entries: impl Iterator<Item = (usize, &'a str)>) -> Result<Self> {
        let mut card = Self::default();
        for (i, (partition, name)) in entries.enumerate() {
            if i >= MAX_ENTRIES || name.len() > MAX_PATH {
                return Err(bad());
            }
            if !name.ends_with(".nca") {
                continue;
            }
            match card.names.entry(name) {
                Entry::Vacant(slot) => {
                    slot.insert((partition, false));
                }
                Entry::Occupied(mut slot) => {
                    if slot.get().0 >= partition {
                        return Err(bad());
                    }
                    slot.insert((partition, true));
                }
            }
        }
        Ok(card)
    }

    pub(crate) fn root<'b>(&self, partition: usize, name: &'b str) -> Cow<'b, str> {
        // A qualified root ends in a digit. Literal NCA roots end in .nca.
        if matches!(self.names.get(name), Some((_, true))) {
            format!("{name}@{partition}").into()
        } else {
            name.into()
        }
    }
}

// Fixed offsets within a header or complete table entry.
fn word(bytes: &[u8], at: usize) -> u64 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()).into()
}
fn wide(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

#[derive(Clone, Copy)]
struct Span {
    start: u64,
    len: u64,
}

impl Span {
    // All spans descend from the image, so start + len always fits.
    fn part(self, offset: u64, len: u64) -> Result<Self> {
        if offset > self.len || len > self.len - offset {
            return Err(bad());
        }
        Ok(Self {
            start: self.start + offset,
            len,
        })
    }
    fn tail(self, offset: u64) -> Result<Self> {
        self.part(offset, self.len.saturating_sub(offset))
    }
    fn region(self, bytes: &[u8], at: usize) -> Result<Self> {
        self.part(wide(bytes, at), wide(bytes, at + 8))
    }
}

struct Walk<'a> {
    reader: &'a mut Reader,
    headers: BTreeMap<u64, usize>,
    sections: crate::file_index::Ranges,
    // Charge repeated references too. A small string table can name the
    // same long string many times, as can a deeply nested directory.
    bytes: usize,
    entries: usize,
    tree: BTreeMap<String, At>,
}

fn name(bytes: &[u8]) -> Result<&str> {
    let s = std::str::from_utf8(bytes).map_err(|_| bad())?;
    if !component(s) {
        return Err(bad());
    }
    Ok(s)
}

impl<'a> Walk<'a> {
    fn new(reader: &'a mut Reader) -> Self {
        let media = &reader.meta.media;
        Self {
            headers: media
                .areas
                .iter()
                .enumerate()
                .filter(|(_, a)| a.kind == AreaKind::Xts)
                .map(|(i, a)| (a.start, i))
                .collect(),
            sections: crate::file_index::Ranges::new(media),
            bytes: MAX_BYTES,
            entries: MAX_ENTRIES,
            tree: BTreeMap::new(),
            reader,
        }
    }

    fn charge(&mut self, n: usize) -> Result<()> {
        self.bytes = self.bytes.checked_sub(n).ok_or_else(bad)?;
        Ok(())
    }

    fn read(&mut self, span: Span) -> Result<Vec<u8>> {
        let n = usize::try_from(span.len).map_err(|_| bad())?;
        self.charge(n)?;
        let mut buf = vec![0; n];
        self.reader.read_tree_range(span.start, &mut buf)?;
        Ok(buf)
    }

    fn add(&mut self, path: String, file: Option<Span>) -> Result<()> {
        if path.len() > MAX_PATH || self.tree.len() >= MAX_ENTRIES {
            return Err(bad());
        }
        self.charge(path.len())?;
        let at = match file {
            None => At::Dir,
            Some(span) => At::Extents {
                valid: span.len,
                extents: if span.len == 0 {
                    vec![]
                } else {
                    vec![(span.start, span.len)]
                },
                digest: None,
            },
        };
        if self.tree.insert(path, at).is_some() {
            return Err(bad());
        }
        Ok(())
    }

    // PFS0 and HFS0 offsets are relative to the end of the string table.
    fn members(&mut self, span: Span, hashed: bool) -> Result<Vec<(String, Span)>> {
        let head = self.read(span.part(0, 16)?)?;
        let (magic, width) = if hashed { (b"HFS0", 64) } else { (b"PFS0", 24) };
        if &head[..4] != magic {
            return Err(bad());
        }
        let count = word(&head, 4) as usize;
        self.entries = self.entries.checked_sub(count).ok_or_else(bad)?;
        let table_len = count * width;
        let size = table_len as u64 + word(&head, 8);
        let table = self.read(span.part(16, size)?)?;
        let (entries, names) = table.split_at(table_len);
        let data = span.tail(16 + size)?;
        let mut members = Vec::new();
        for entry in entries.chunks_exact(width) {
            let text = names.get(word(entry, 16) as usize..).ok_or_else(bad)?;
            let n = text
                .iter()
                .take(MAX_PATH + 1)
                .position(|b| *b == 0)
                .ok_or_else(bad)?;
            self.charge(n)?;
            members.push((name(&text[..n])?.to_owned(), data.region(entry, 0)?));
        }
        Ok(members)
    }

    fn card(&mut self, image: Span) -> Result<()> {
        for offset in [0, 0x1000] {
            let card = image.tail(offset)?;
            let head = self.read(card.part(0x100, 0x38)?)?;
            if &head[..4] != b"HEAD" {
                continue;
            }
            let root = card.tail(wide(&head, 0x30))?;
            let mut entries = Vec::new();
            for (id, (_, partition)) in self.members(root, true)?.into_iter().enumerate() {
                entries.extend(
                    self.members(partition, true)?
                        .into_iter()
                        .map(|(name, span)| (id, name, span)),
                );
            }
            let names =
                CardNames::collect(entries.iter().map(|(id, name, _)| (*id, name.as_str())))?;
            for (id, name, span) in &entries {
                if name.ends_with(".nca") {
                    self.archive(&names.root(*id, name), *span)?;
                }
            }
            return Ok(());
        }
        Err(bad())
    }

    fn archive(&mut self, nca: &str, member: Span) -> Result<()> {
        let Some(&index) = self.headers.get(&member.start) else {
            return Ok(());
        };
        member.part(0, xts::HEADER as u64)?;
        self.charge(xts::HEADER)?;
        let mut h = [0; xts::HEADER];
        self.reader.read_area(index, 0, &mut h)?;
        self.nca(nca, member, &h)
    }

    fn nca(&mut self, nca: &str, member: Span, h: &[u8; xts::HEADER]) -> Result<()> {
        if !matches!(&h[0x200..0x204], b"NCA2" | b"NCA3") {
            return Err(bad());
        }
        let mut listed = false;
        for (i, fs) in h[0x400..].as_chunks::<512>().0.iter().enumerate() {
            // Only ordinary CTR. In particular a BKTR view needs a base.
            if fs[4] != 3 {
                continue;
            }
            let at = 0x240 + 16 * i;
            let start = word(h, at) * 512;
            let end = word(h, at + 4) * 512;
            if end <= start || start < xts::HEADER as u64 {
                continue;
            }
            let section = member.part(start, end - start)?;
            let level = match fs[3] {
                2 => match word(fs, 0x2c) {
                    n @ 1..=5 => 0x30 + 16 * (n as usize - 1),
                    _ => continue,
                },
                3 if &fs[8..12] == b"IVFC" => match word(fs, 0x14) {
                    n @ 2..=7 => 0x18 + 24 * (n as usize - 2),
                    _ => continue,
                },
                _ => continue,
            };
            let folder = match (fs[2], h[0x205], i) {
                (0, _, _) => "romfs",
                (1, 0, 0) => "exefs",
                (1, 0, 2) => "logo",
                (1, _, _) => "pfs0",
                _ => continue,
            };
            // A computed table can precede the stored file system.
            let data = section.region(fs, level)?;
            if !self.sections.contains(data.start, data.len) {
                continue;
            }
            if !listed {
                self.add(nca.to_owned(), None)?;
                listed = true;
            }
            let root = format!("{nca}/{folder}");
            self.add(root.clone(), None)?;
            if fs[2] == 0 {
                self.romfs(data, &root)?;
            } else {
                for (file, extent) in self.members(data, false)? {
                    self.add(format!("{root}/{file}"), Some(extent))?;
                }
            }
        }
        Ok(())
    }

    fn romfs(&mut self, fs: Span, root: &str) -> Result<()> {
        let head = self.read(fs.part(0, 0x50)?)?;
        if wide(&head, 0) != 0x50 {
            return Err(bad());
        }
        let dirs = self.read(fs.region(&head, 0x18)?)?;
        let files = self.read(fs.region(&head, 0x38)?)?;
        let data = fs.tail(wide(&head, 0x48))?;
        self.romfs_entries(root, &dirs, &files, data)
    }

    fn romfs_entries(&mut self, root: &str, dirs: &[u8], files: &[u8], data: Span) -> Result<()> {
        // Directory IDs are byte offsets. Resolve parents iteratively,
        // consuming each directory once and rejecting cycles.
        let mut paths = BTreeMap::from([(0, root.to_owned())]);
        let mut pending = BTreeMap::new();
        for entry in records(dirs, 24) {
            let (id, record, label) = entry?;
            self.entries = self.entries.checked_sub(1).ok_or_else(bad)?;
            if id == 0 {
                if !label.is_empty() {
                    return Err(bad());
                }
            } else {
                pending.insert(id, (word(record, 0), name(label)?));
            }
        }
        while let Some(&id) = pending.keys().next() {
            let mut next = id;
            let mut chain = Vec::new();
            while !paths.contains_key(&next) {
                let (parent, part) = pending.remove(&next).ok_or_else(bad)?;
                chain.push((next, part));
                next = parent;
            }
            for (child, part) in chain.into_iter().rev() {
                let path = format!("{}/{part}", paths[&next]);
                self.add(path.clone(), None)?;
                paths.insert(child, path);
                next = child;
            }
        }
        for entry in records(files, 32) {
            let (_, record, label) = entry?;
            let parent = paths.get(&word(record, 0)).ok_or_else(bad)?;
            self.add(
                format!("{parent}/{}", name(label)?),
                Some(data.region(record, 8)?),
            )?;
        }
        Ok(())
    }
}

// RomFS records have a 24-byte (directory) or 32-byte (file) prefix.
// Its last word counts UTF-8 bytes, excluding alignment padding.
fn records(bytes: &[u8], fixed: usize) -> impl Iterator<Item = Result<(u64, &[u8], &[u8])>> {
    let mut at = 0;
    std::iter::from_fn(move || {
        if at == bytes.len() {
            return None;
        }
        let id = at;
        let Some(record) = bytes.get(at..at + fixed) else {
            at = bytes.len();
            return Some(Err(bad()));
        };
        let n = word(record, fixed - 4) as usize;
        at += fixed;
        if n > MAX_PATH || n.next_multiple_of(4) > bytes.len() - at {
            at = bytes.len();
            return Some(Err(bad()));
        }
        let label = &bytes[at..at + n];
        at += n.next_multiple_of(4);
        Some(Ok((id as u64, record, label)))
    })
}

impl Reader {
    /// Walk a Switch image's native filesystems without the optional index.
    /// NCAs without stored plaintext headers and patched sections are omitted.
    pub fn switch_tree(&mut self) -> Result<Vec<TreeEntry>> {
        if self.platform() != "switch" || !self.has_area_kind(AreaKind::Xts) {
            return Ok(Vec::new());
        }
        let media = &self.meta.media;
        let image = Span {
            start: 0,
            len: media.size,
        };
        let card = media.class == MEDIA_GAMECARD;
        let mut walk = Walk::new(self);
        if card {
            walk.card(image)?
        } else {
            for (name, member) in walk.members(image, false)? {
                if name.ends_with(".nca") {
                    walk.archive(&name, member)?;
                }
            }
        }
        Ok(walk
            .tree
            .into_iter()
            .map(|(path, at)| TreeEntry {
                path,
                size: match &at {
                    At::Extents { valid, .. } => *valid,
                    _ => 0,
                },
                dir: matches!(at, At::Dir),
                at,
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn vector() -> Reader {
        Reader::open(&Path::new(env!("CARGO_MANIFEST_DIR")).join("spec/vectors/switch.ore"))
            .unwrap()
    }

    #[test]
    fn card_names_count_all_partitions_before_opening_any_nca() {
        let names = CardNames::collect(
            [(0, "a.nca"), (1, "a.nca"), (2, "a.nca"), (2, "a.nca@0.nca")].into_iter(),
        )
        .unwrap();
        assert_eq!(names.root(0, "a.nca"), "a.nca@0");
        assert_eq!(names.root(2, "a.nca"), "a.nca@2");
        assert_eq!(names.root(2, "a.nca@0.nca"), "a.nca@0.nca");
        assert!(
            CardNames::collect([(0, "a.nca"), (1, "a.nca"), (1, "a.nca")].into_iter()).is_err()
        );
    }

    #[test]
    fn patched_sections_are_omitted_and_bad_offsets_fail_tree_access() {
        let mut reader = vector();
        assert!(!reader.has_file_index());
        assert_eq!(reader.tree().unwrap().len(), 5);
        let mut walk = Walk::new(&mut reader);
        let (&start, &index) = walk.headers.first_key_value().unwrap();
        let member = Span {
            start,
            len: walk.reader.size() - start,
        };
        let mut header = [0; xts::HEADER];
        walk.reader.read_area(index, 0, &mut header).unwrap();
        header[0x604] = 4;
        walk.nca("a.nca", member, &header).unwrap();
        assert!(walk.tree.contains_key("a.nca/exefs/main"));
        assert!(!walk.tree.contains_key("a.nca/romfs"));
        header[0x440..0x448].fill(0xff);
        assert!(walk.nca("b.nca", member, &header).is_err());
        assert!(member.part(u64::MAX, 1).is_err());
        assert!(member.part(1, u64::MAX).is_err());
        walk.bytes = 15;
        assert!(walk.members(member, false).is_err());
    }

    #[test]
    fn romfs_rejects_cycles_truncation_and_oversized_names() {
        let mut reader = vector();
        let mut walk = Walk::new(&mut reader);
        let data = Span { start: 0, len: 10 };
        let mut dirs = [0; 52];
        dirs[24] = 24; // parent is itself
        dirs[44] = 1;
        dirs[48] = b'a';
        assert!(walk.romfs_entries("root", &dirs, &[], data).is_err());
        assert!(walk.romfs_entries("root", &[], &[0; 31], data).is_err());
        let mut file = [0; 36];
        file[28..32].fill(0xff);
        assert!(walk.romfs_entries("root", &[], &file, data).is_err());
        file[28..32].copy_from_slice(&1u32.to_le_bytes());
        file[32] = b'a';
        file[16] = 11;
        assert!(walk.romfs_entries("root", &[], &file, data).is_err());
    }
}
