// SPDX-License-Identifier: MIT OR Apache-2.0
//! A 3DS game card cut by its file systems, plaintext as No-Intro's
//! decrypted DAT lists it: chunks for each ExeFS and RomFS file, and
//! for each stretch between them and around each partition's headers and
//! hash levels, so that a file's first chunk starts with the file, as it
//! does in the game's other copies. A RomFS's level 2, the SHA-256 of each
//! 4 KiB of its level 3, is recomputed on read, a `sha256-blocks` area,
//! when the card's hashes are right. An encrypted partition is stored
//! decrypted, an `ncch` area, when the keys it takes were given and its
//! hashes check out. Its files are indexed in the stored plaintext and its
//! verified level 2 is regenerated under the RomFS counter.

use sha2::{Digest, Sha256};

use super::*;
use crate::wiiu_crypt::Layers;

/// A media unit, which the NCSD and NCCH headers count in.
const UNIT: u64 = 0x200;

/// What a RomFS's file metadata may take, past which its files are not cut.
pub(super) const MAX_META: u64 = 64 << 20;

pub(super) fn le32(bytes: &[u8], at: usize) -> u64 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()).into()
}

pub(super) fn le64(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

/// File boundaries and the areas that need a transform on read.
struct Layout<'a> {
    cuts: &'a mut FileCuts,
    game: bool,
    areas: Vec<Plan>,
}

/// The layers of an encrypted partition, `len` bytes of the card at
/// `start`, when the keys it takes were given and open it.
pub(super) type Decrypt<'a> = dyn FnMut(&mut dyn Source, u64, u64) -> Result<Option<Wiiu>> + 'a;

/// A card whose encrypted partition at `start`, `len` long, reads as its
/// plaintext under `layers`: for reading its file systems.
struct Plain<'a> {
    iso: &'a mut dyn Source,
    start: u64,
    len: u64,
    layers: Layers,
}

impl Source for Plain<'_> {
    fn size(&self) -> u64 {
        self.iso.size()
    }

    fn read_at(&mut self, offset: u64, buf: &mut [u8]) -> Result<()> {
        let end = offset + buf.len() as u64;
        if offset < self.start || end > self.start + self.len {
            return Err(Error::Corrupt("a read across an NCCH partition".into()));
        }
        let span = self
            .layers
            .span(self.len, offset - self.start, end - self.start);
        let mut raw = vec![0; (span.hi - span.lo) as usize];
        self.iso.read_at(self.start + span.lo, &mut raw)?;
        self.layers.decrypt(&span, &[0; 16], &mut raw);
        let at = (offset - self.start - span.lo) as usize;
        buf.copy_from_slice(&raw[at..at + buf.len()]);
        Ok(())
    }
}

/// `len` bytes of the card at `at`, none when they lie past its end.
fn read(iso: &mut dyn Source, at: u64, len: u64) -> Result<Option<Vec<u8>>> {
    if at.checked_add(len).is_none_or(|end| end > iso.size()) {
        return Ok(None);
    }
    let mut buf = vec![0; len as usize];
    iso.read_at(at, &mut buf)?;
    Ok(Some(buf))
}

/// Tile the card with stored partitions and regenerated hash levels.
pub(super) fn plans(
    iso: &mut dyn Source,
    size: u64,
    cuts: &mut FileCuts,
    decrypt: &mut Decrypt,
) -> Result<Vec<Plan>> {
    let mut layout = Layout {
        cuts,
        game: false,
        areas: Vec::new(),
    };
    let Some(header) = read(iso, 0, UNIT)? else {
        return Ok(vec![raw(0, size)]);
    };
    for i in 0..8 {
        let start = le32(&header, 0x120 + 8 * i) * UNIT;
        let len = le32(&header, 0x124 + 8 * i) * UNIT;
        // a trimmed card ends with its last partition
        if len > 0 && start + len <= size {
            layout.cuts.extent(start, len);
            // Alloys address the game partition, not the manual or update.
            layout.game = i == 0;
            partition(iso, start, len, &mut layout, decrypt)?;
        }
    }
    let transformed = !layout.areas.is_empty();
    let transforms = layout
        .areas
        .into_iter()
        .map(|plan| (plan.start, plan.len, plan))
        .collect();
    let tiled = file_cuts::tile(size, transforms);
    // An overlap makes tile fall back to raw. Never point a plaintext
    // listing into a partition that is now stored encrypted.
    if tiled.len() == 1 && tiled[0].2.is_none() && transformed {
        layout.cuts.listing.discard();
    }
    Ok(tiled
        .into_iter()
        .map(|(start, len, plan)| plan.unwrap_or_else(|| raw(start, len)))
        .collect())
}

/// Split the last piece (RomFS) at level 2. Keep the table's own layers
/// for verification and for storing it verbatim if a digest differs.
fn encrypted(layout: &mut Layout, start: u64, len: u64, mut layers: Wiiu, hashes: Option<Plan>) {
    let area = |start, len, layers| Plan {
        kind: AreaKind::Ncch,
        ncch: Some(layers),
        ..raw(start, len)
    };
    let Some(mut table) = hashes else {
        layout.areas.push(area(start, len, layers));
        return;
    };
    let l2 = table.start;
    let rom = layers
        .pieces
        .last_mut()
        .expect("a decrypted RomFS has a CTR piece");
    let base = start + rom.offset;
    let end = base + rom.len;
    let part = |at, len| {
        let mut piece = rom.clone();
        piece.len = len;
        piece.offset = 0;
        piece.layer.iv = Some(
            rom.counter_at(at - base)
                .expect("checked NCCH counter")
                .to_vec(),
        );
        Wiiu {
            outer: None,
            pieces: vec![piece],
        }
    };
    table.ncch = Some(part(l2, table.len));
    table.kind = AreaKind::Sha256Ctr;
    let tail = l2 + table.len;
    if tail < end {
        layout
            .areas
            .push(area(tail, end - tail, part(tail, end - tail)));
    }
    rom.len = l2 - base;
    layout.areas.push(area(start, l2 - start, layers));
    layout.areas.push(table);
}

/// The NCCH partition at `start`, `len` long: its ExeFS and RomFS, when it
/// is plaintext or `decrypt` opens it.
fn partition(
    iso: &mut dyn Source,
    start: u64,
    len: u64,
    layout: &mut Layout,
    decrypt: &mut Decrypt,
) -> Result<()> {
    let Some(ncch) = read(iso, start, UNIT)? else {
        return Ok(());
    };
    if ncch[0x100..0x104] != *b"NCCH" {
        return Ok(());
    }
    // not NoCrypto: an encrypted partition, cut as its plaintext, which is
    // what is stored, or taken as it is
    if ncch[0x18F] & 4 == 0 {
        let Some(layers) = decrypt(iso, start, len)? else {
            return Ok(());
        };
        let mut plain = Plain {
            iso,
            start,
            len,
            layers: Layers::ncch(&layers, len)?,
        };
        let hashes = regions(&mut plain, &ncch, start, len, layout)?;
        encrypted(layout, start, len, layers, hashes);
        return Ok(());
    }
    if let Some(table) = regions(iso, &ncch, start, len, layout)? {
        layout.areas.push(table);
    }
    Ok(())
}

/// The ExeFS and RomFS of the NCCH partition at `start`, `len` long, whose
/// header is `ncch`.
fn regions(
    iso: &mut dyn Source,
    ncch: &[u8],
    start: u64,
    len: u64,
    layout: &mut Layout,
) -> Result<Option<Plan>> {
    let unit = UNIT << ncch[0x18E].min(20);
    let region = |at: usize| {
        let offset = start + le32(ncch, at) * unit;
        let size = le32(ncch, at + 4) * unit;
        (size > 0 && offset + size <= start + len).then_some((offset, size))
    };
    if let Some((at, size)) = region(0x1A0) {
        exefs(iso, at, size, layout)?;
    }
    if let Some((at, size)) = region(0x1B0) {
        return romfs(iso, at, size, layout);
    }
    Ok(None)
}

/// The ExeFS at `start`, `len` long: its header of ten files, then them.
fn exefs(iso: &mut dyn Source, start: u64, len: u64, layout: &mut Layout) -> Result<()> {
    layout.cuts.extent(start, len);
    layout.cuts.bound(start + UNIT);
    let Some(header) = read(iso, start, UNIT)? else {
        return Ok(());
    };
    if layout.game && layout.cuts.listing.dir("exefs").is_none() {
        layout.cuts.listing.discard()
    }
    for entry in header[..0xA0].chunks(16) {
        let at = start + UNIT + le32(entry, 8);
        let size = le32(entry, 12);
        if layout.game && entry[0] != 0 {
            let name = entry[..8].split(|&b| b == 0).next().unwrap_or_default();
            if at + size > start + len
                || std::str::from_utf8(name)
                    .ok()
                    .filter(|s| crate::file_index::component(s))
                    .and_then(|s| layout.cuts.listing.file(format!("exefs/{s}"), at, size))
                    .is_none()
            {
                layout.cuts.listing.discard()
            }
        }
        if size > 0 && at + size <= start + len {
            layout.cuts.extent(at, size);
        }
    }
    Ok(())
}

/// The RomFS at `start`, `len` long: its IVFC header and master hash, its
/// level 3, the files, then levels 1 and 2, each on a 4 KiB block from the
/// RomFS's start.
fn romfs(iso: &mut dyn Source, start: u64, len: u64, layout: &mut Layout) -> Result<Option<Plan>> {
    layout.cuts.extent(start, len);
    let Some(ivfc) = read(iso, start, 0x60)? else {
        return Ok(None);
    };
    if ivfc[..4] != *b"IVFC" || le32(&ivfc, 4) != 0x10000 {
        return Ok(None);
    }
    let master = le32(&ivfc, 8);
    let levels: [(u64, u64); 3] =
        std::array::from_fn(|k| (le64(&ivfc, 0x14 + 0x18 * k), le32(&ivfc, 0x1C + 0x18 * k)));
    // every card's blocks are of 4 KiB; sizes past the RomFS's are garbage
    if master > len || levels.iter().any(|&(size, log)| log != 12 || size > len) {
        return Ok(None);
    }
    let level3 = (le32(&ivfc, 0x54) + master).next_multiple_of(SHA256_BLOCK);
    let level1 = (level3 + levels[2].0).next_multiple_of(SHA256_BLOCK);
    let level2 = (level1 + levels[0].0).next_multiple_of(SHA256_BLOCK);
    if level2 + levels[1].0 > len {
        return Ok(None);
    }
    let (l3, l3_len) = (start + level3, levels[2].0);
    let (l2, l2_len) = (start + level2, levels[1].0);
    layout.cuts.extent(l3, l3_len);
    layout.cuts.bound(start + level1);
    layout.cuts.extent(l2, l2_len);
    if !layout.cuts.over {
        files(iso, l3, l3_len, layout)?;
    }
    // a hash for each block of level 3, which all end before level 2
    // checked as the encoder reads level 3, by `Verify`
    if l2_len > 0 && l2_len == l3_len.div_ceil(SHA256_BLOCK) * 32 {
        return Ok(Some(Plan {
            kind: AreaKind::Sha256Blocks,
            period: Some(l2 - l3),
            ..raw(l2, l2_len)
        }));
    }
    Ok(None)
}

/// The files of the RomFS level 3 at `l3`, `len` long, from its file
/// metadata, each entry 0x20 bytes then its name, on 4 bytes.
fn files(iso: &mut dyn Source, l3: u64, len: u64, layout: &mut Layout) -> Result<()> {
    let Some(header) = read(iso, l3, 0x28)? else {
        return Ok(());
    };
    let (meta, meta_len, data) = (
        le32(&header, 0x1C),
        le32(&header, 0x20),
        le32(&header, 0x24),
    );
    if meta_len > MAX_META || meta + meta_len > len {
        return Ok(());
    }
    let Some(meta) = read(iso, l3 + meta, meta_len)? else {
        return Ok(());
    };
    if layout.game {
        let (dir, bytes) = (le32(&header, 0xc), le32(&header, 0x10));
        let dirs = if dir + bytes <= len && bytes <= MAX_META && data <= len {
            read(iso, l3 + dir, bytes)?
        } else {
            None
        };
        if dirs
            .and_then(|dirs| {
                layout
                    .cuts
                    .listing
                    .romfs("romfs", &dirs, &meta, l3 + data, len - data, true)
            })
            .is_none()
        {
            layout.cuts.listing.discard()
        }
    }
    let mut at = 0;
    while at + 0x20 <= meta.len() && !layout.cuts.over {
        let offset = le64(&meta, at + 8);
        let size = le64(&meta, at + 0x10);
        if let Some(end) = data
            .checked_add(offset)
            .and_then(|start| start.checked_add(size))
            .filter(|&end| size > 0 && end <= len)
        {
            layout.cuts.extent(l3 + end - size, size);
        }
        let name = le32(&meta, at + 0x1C) as usize;
        if name > meta.len() - at - 0x20 {
            break;
        }
        at += 0x20 + name.next_multiple_of(4);
    }
    Ok(())
}

/// Each level 2 to be recomputed, checked against its level 3 as the
/// encoder reads the card, in order, so that the card is read once: a
/// level 2 whose hashes are wrong is stored as it is.
pub(super) struct Verify {
    levels: Vec<Level>,
}

struct Level {
    /// Where level 3 starts, and level 2.
    source: u64,
    l2: u64,
    blocks: u64,
    layers: Option<Layers>,
    /// The blocks checked so far, every one right.
    checked: u64,
    right: bool,
    /// What has been read of the block being read.
    pending: Vec<u8>,
    /// Level 2's hashes, read ahead from block `from`.
    expected: Vec<u8>,
    from: u64,
}

/// Level 2's hashes read ahead at a time, at least: those of 4 MiB of
/// level 3.
const AHEAD: u64 = 1024;

impl Verify {
    pub(super) fn new(plans: &[Plan]) -> Result<Self> {
        let levels = plans
            .iter()
            .filter(|plan| matches!(plan.kind, AreaKind::Sha256Blocks | AreaKind::Sha256Ctr))
            .map(|plan| {
                Ok(Level {
                    source: plan.start - plan.period.expect("a recomputed level has its period"),
                    l2: plan.start,
                    blocks: plan.len / 32,
                    layers: plan
                        .ncch
                        .as_ref()
                        .map(|n| Layers::ncch(n, plan.len))
                        .transpose()?,
                    checked: 0,
                    right: true,
                    pending: Vec::new(),
                    expected: Vec::new(),
                    from: 0,
                })
            })
            .collect::<Result<_>>()?;
        Ok(Self { levels })
    }

    /// Take `buf`, the card's bytes at `at`, the card read in order.
    pub(super) fn feed(&mut self, iso: &mut dyn Source, at: u64, buf: &[u8]) -> Result<()> {
        for level in &mut self.levels {
            level.feed(iso, at, buf)?;
        }
        Ok(())
    }

    /// Whether the level 2 at `start` holds the hashes of its level 3.
    pub(super) fn right(&self, start: u64) -> bool {
        self.levels
            .iter()
            .any(|level| level.l2 == start && level.right && level.checked == level.blocks)
    }
}

impl Level {
    fn feed(&mut self, iso: &mut dyn Source, at: u64, buf: &[u8]) -> Result<()> {
        let end = self.source + self.blocks * SHA256_BLOCK;
        let next = self.source + self.checked * SHA256_BLOCK + self.pending.len() as u64;
        let until = at + buf.len() as u64;
        if !self.right || next >= end || until <= next {
            return Ok(());
        }
        if at > next {
            // bytes of level 3 went by unread: nothing vouches for them
            self.right = false;
            return Ok(());
        }
        let mut bytes = &buf[(next - at) as usize..(until.min(end) - at) as usize];
        if !self.pending.is_empty() {
            let n = bytes.len().min(SHA256_BLOCK as usize - self.pending.len());
            self.pending.extend_from_slice(&bytes[..n]);
            bytes = &bytes[n..];
            if self.pending.len() < SHA256_BLOCK as usize {
                return Ok(());
            }
            let block = std::mem::take(&mut self.pending);
            self.check(iso, &block)?;
        }
        let whole = bytes.len() / SHA256_BLOCK as usize * SHA256_BLOCK as usize;
        if whole > 0 {
            self.check(iso, &bytes[..whole])?;
        }
        self.pending.extend_from_slice(&bytes[whole..]);
        Ok(())
    }

    /// Check `blocks`, whole blocks from the next to check.
    fn check(&mut self, iso: &mut dyn Source, blocks: &[u8]) -> Result<()> {
        let first = self.checked;
        let count = blocks.len() as u64 / SHA256_BLOCK;
        let loaded = self.expected.len() as u64 / 32;
        if first < self.from || first + count > self.from + loaded {
            let len = count.max(AHEAD).min(self.blocks - first);
            self.expected.resize((len * 32) as usize, 0);
            iso.read_at(self.l2 + first * 32, &mut self.expected)?;
            if let Some(layers) = &self.layers {
                let span = layers.span(self.blocks * 32, first * 32, (first + len) * 32);
                layers.decrypt(&span, &[0; 16], &mut self.expected);
            }
            self.from = first;
        }
        let at = ((first - self.from) * 32) as usize;
        let expected = &self.expected[at..at + (count * 32) as usize];
        self.right &= blocks
            .par_chunks(SHA256_BLOCK as usize)
            .zip(expected.par_chunks(32))
            .all(|(block, hash)| Sha256::digest(block)[..] == *hash);
        self.checked += count;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use test_support::ctr;

    use super::*;

    /// A card's plans, given no keys.
    fn keyless(iso: &mut dyn Source, size: u64, cuts: &mut FileCuts) -> Result<Vec<Plan>> {
        super::plans(iso, size, cuts, &mut |_, _, _| Ok(None))
    }

    #[test]
    fn the_card_is_cut_at_its_files_and_its_level_2_recomputed() {
        let card = ctr::card(
            &[(".code", vec![1; 0x900]), ("icon", vec![2; 0x36C0])],
            &[("a.bin", vec![3; 0x2345]), ("b.bin", vec![4; 0x10001])],
        );
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("card.3ds");
        std::fs::write(&path, &card.img).unwrap();
        let size = card.img.len() as u64;
        let mut cuts = FileCuts::default();
        let plans = keyless(&mut Iso::open(&path).unwrap(), size, &mut cuts).unwrap();
        cuts.sort();
        // tiling the card
        let mut at = 0;
        for plan in &plans {
            assert_eq!(plan.start, at);
            at += plan.len;
        }
        assert_eq!(at, size);
        // each file has both cuts within the raw area
        let ends = cuts.inside(0, size);
        let starts = |start: usize, len: usize| {
            ends.contains(&(start as u64)) && ends.contains(&((start + len) as u64))
        };
        for &(_, start, len) in &card.files {
            assert!(starts(start, len), "a RomFS file at {start:#x}");
        }
        let exefs = ctr::PARTITION + 2 * ctr::UNIT;
        assert!(starts(exefs, 0x900) && starts(exefs + 0xA00, 0x36C0));
        // the level 2 hashes recomputed, from level 3's start
        let hashed: Vec<_> = plans
            .iter()
            .filter(|plan| matches!(plan.kind, AreaKind::Sha256Blocks | AreaKind::Sha256Ctr))
            .collect();
        assert_eq!(hashed.len(), 1);
        assert_eq!(
            (hashed[0].start, hashed[0].len),
            (card.level2.0 as u64, card.level2.1 as u64)
        );
        assert!(hashed[0].start - hashed[0].period.unwrap() < card.files[0].1 as u64);

        // NoCrypto clear: only the partition boundaries remain
        let mut img = card.img.clone();
        img[ctr::PARTITION + 0x18F] = 0;
        std::fs::write(&path, &img).unwrap();
        let mut cuts = FileCuts::default();
        let plans = keyless(&mut Iso::open(&path).unwrap(), size, &mut cuts).unwrap();
        assert_eq!(plans.len(), 1);
        cuts.sort();
        let end = ctr::PARTITION as u64 + le32(&img, 0x124) * UNIT;
        assert_eq!(cuts.inside(0, size), [ctr::PARTITION as u64, end]);
    }

    #[test]
    fn level_2_is_checked_across_reads_of_any_size() {
        let card = ctr::card(&[(".code", vec![1; 0x900])], &[("a.bin", vec![3; 0x12345])]);
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("card.3ds");
        let (l2, _) = card.level2;
        for (piece, wrong) in [(1000, false), (4096, false), (1 << 20, false), (1000, true)] {
            let mut img = card.img.clone();
            if wrong {
                img[l2 + 33] ^= 1;
            }
            std::fs::write(&path, &img).unwrap();
            let mut iso = Iso::open(&path).unwrap();
            let size = img.len() as u64;
            let plans = keyless(&mut iso, size, &mut FileCuts::default()).unwrap();
            let mut verify = Verify::new(&plans).unwrap();
            for (i, bytes) in img.chunks(piece).enumerate() {
                verify.feed(&mut iso, (i * piece) as u64, bytes).unwrap();
            }
            assert_eq!(verify.right(l2 as u64), !wrong, "{piece} {wrong}");
        }
        // a read skipped: not vouched for
        std::fs::write(&path, &card.img).unwrap();
        let mut iso = Iso::open(&path).unwrap();
        let plans = keyless(&mut iso, card.img.len() as u64, &mut FileCuts::default()).unwrap();
        let mut verify = Verify::new(&plans).unwrap();
        let (head, tail) = card.img.split_at(card.files[0].1 + 1);
        verify.feed(&mut iso, 0, &head[..head.len() - 1]).unwrap();
        verify.feed(&mut iso, head.len() as u64, tail).unwrap();
        assert!(!verify.right(l2 as u64));
    }

    #[test]
    fn a_level_2_is_recomputed_only_when_its_hashes_are_right() {
        let card = ctr::card(
            &[(".code", vec![1; 0x900])],
            &[("a.bin", vec![3; 0x2345]), ("b.bin", vec![4; 0x10001])],
        );
        let dir = tempfile::TempDir::new().unwrap();
        let (l2, len) = card.level2;
        // right, then a hash wrong, first, within, and the last, which
        // hashes level 3's short tail
        for wrong in [None, Some(0), Some(40), Some(len - 1)] {
            let mut img = card.img.clone();
            if let Some(at) = wrong {
                img[l2 + at] ^= 1;
            }
            let input = dir.path().join("card.3ds");
            std::fs::write(&input, &img).unwrap();
            let ore = dir.path().join("card.ore");
            crate::compress(&input, &ore, &Default::default(), &[], &mut |_| {}).unwrap();
            let mut reader = crate::Reader::open(&ore).unwrap();
            assert_eq!(
                reader.has_area_kind(AreaKind::Sha256Blocks),
                wrong.is_none(),
                "{wrong:?}"
            );
            let mut back = vec![0; img.len()];
            reader.read_at(0, &mut back).unwrap();
            assert!(back == img, "{wrong:?}");
        }
    }

    #[test]
    fn encrypted_level_2_is_regenerated_only_after_verification() {
        use test_support::ctr_title;
        let card = ctr::card(&[], &[("data", vec![3; (5 << 20) + 77])]);
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("card.3ds");
        let ore = dir.path().join("card.ore");
        let options = Options {
            ctr_keys: Some(Arc::new(CtrKeys::parse(ctr_title::KEYS).unwrap())),
            ..Default::default()
        };
        let (l2, len) = card.level2;
        for bad in [false, true] {
            let (mut plain, mut img) = ctr_title::card_pair(&card.img);
            if bad {
                img[l2 + len - 1] ^= 1;
                plain[l2 + len - 1] ^= 1;
            }
            std::fs::write(&input, &img).unwrap();
            crate::compress(&input, &ore, &options, &[], &mut |_| {}).unwrap();
            let mut reader = Reader::open(&ore).unwrap();
            assert!(reader.has_area_kind(AreaKind::Ncch));
            assert_eq!(reader.has_area_kind(AreaKind::Sha256Ctr), !bad);
            // Cold, unaligned reads across the table and both edges.
            for at in [l2 - 7, l2 + 19, l2 + len - 3] {
                let mut buf = [0; 97];
                reader.read_at(at as u64, &mut buf).unwrap();
                assert_eq!(buf, img[at..at + 97]);
            }
            let mut back = vec![0; img.len()];
            reader.read_at(0, &mut back).unwrap();
            assert!(back == img);
            // Stored table and alignment fragments have no NCCH header.
            reader.set_decrypted(true);
            reader.read_at(0, &mut back).unwrap();
            assert!(back == plain);
        }
    }

    #[test]
    fn a_partition_without_a_romfs_is_decrypted_only_if_its_keyed_files_check_out() {
        use test_support::ctr_title;
        let card = ctr::card(&[(".code", vec![1; 0x900]), ("icon", vec![2; 0x400])], &[]);
        // no RomFS: only the ExeFS's .code is under the secondary key
        let mut img = card.img.clone();
        img[ctr::PARTITION + 0x1B0..ctr::PARTITION + 0x1C0].fill(0);
        let encrypted = ctr_title::encrypt_card(&img);
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("card.3ds");
        std::fs::write(&path, &encrypted).unwrap();
        let wrong = ctr_title::KEYS.replace(
            "slot0x25KeyX=25252525252525252525252525252525",
            "slot0x25KeyX=52525252525252525252525252525252",
        );
        for (keys, decrypted) in [(ctr_title::KEYS, true), (&*wrong, false)] {
            let keys = CtrKeys::parse(keys).unwrap();
            let mut decrypt = |iso: &mut dyn Source, start, len| {
                super::super::ctr_title::card_partition(iso, start, len, &keys)
            };
            let plans = plans(
                &mut Iso::open(&path).unwrap(),
                encrypted.len() as u64,
                &mut FileCuts::default(),
                &mut decrypt,
            )
            .unwrap();
            let ncch = plans.iter().any(|plan| plan.kind == AreaKind::Ncch);
            assert_eq!(ncch, decrypted);
        }
    }
}
