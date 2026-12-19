// SPDX-License-Identifier: MIT OR Apache-2.0
//! A 3DS game card cut by its file systems, plaintext as No-Intro's
//! decrypted DAT lists it: chunks for each ExeFS and RomFS file, and
//! for each stretch between them and around each partition's headers and
//! hash levels, so that a file's first chunk starts with the file, as it
//! does in the game's other copies. A RomFS's level 2, the SHA-256 of each
//! 4 KiB of its level 3, is recomputed on read, a `sha256-blocks` area,
//! when the card's hashes are right. An encrypted partition, or what does
//! not parse, is cut no further.

use sha2::{Digest, Sha256};

use super::*;

/// A media unit, which the NCSD and NCCH headers count in.
const UNIT: u64 = 0x200;

/// What a RomFS's file metadata may take, past which its files are not cut.
pub(super) const MAX_META: u64 = 64 << 20;

/// The bytes of level 3 checked against their hashes at a time.
const CHECK_WINDOW: u64 = 4 << 20;

pub(super) fn le32(bytes: &[u8], at: usize) -> u64 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()).into()
}

pub(super) fn le64(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

/// File cuts and checked level 2 hashes as (start, length, period).
struct Layout<'a> {
    cuts: &'a mut FileCuts,
    game: bool,
    hashes: Vec<(u64, u64, u64)>,
}

/// `len` bytes of the card at `at`, none when they lie past its end.
fn read(iso: &mut Iso, at: u64, len: u64) -> Result<Option<Vec<u8>>> {
    if at.checked_add(len).is_none_or(|end| end > iso.size()) {
        return Ok(None);
    }
    let mut buf = vec![0; len as usize];
    iso.read_at(at, &mut buf)?;
    Ok(Some(buf))
}

/// The only separate areas a card needs are its regenerated hash levels.
pub(super) fn plans(iso: &mut Iso, size: u64, cuts: &mut FileCuts) -> Result<Vec<Plan>> {
    let mut layout = Layout {
        cuts,
        game: false,
        hashes: Vec::new(),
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
            partition(iso, start, len, &mut layout)?;
        }
    }
    Ok(file_cuts::tile(size, layout.hashes)
        .into_iter()
        .map(|(start, len, period)| match period {
            Some(period) => Plan {
                kind: AreaKind::Sha256Blocks,
                period: Some(period),
                ..raw(start, len)
            },
            None => raw(start, len),
        })
        .collect())
}

/// The NCCH partition at `start`, `len` long: its ExeFS and RomFS, when it
/// is plaintext.
fn partition(iso: &mut Iso, start: u64, len: u64, layout: &mut Layout) -> Result<()> {
    let Some(ncch) = read(iso, start, UNIT)? else {
        return Ok(());
    };
    // NoCrypto: an encrypted partition is taken as it is
    if ncch[0x100..0x104] != *b"NCCH" || ncch[0x18F] & 4 == 0 {
        return Ok(());
    }
    let region = |at: usize| {
        let offset = start + le32(&ncch, at) * UNIT;
        let size = le32(&ncch, at + 4) * UNIT;
        (size > 0 && offset + size <= start + len).then_some((offset, size))
    };
    if let Some((at, size)) = region(0x1A0) {
        exefs(iso, at, size, layout)?;
    }
    if let Some((at, size)) = region(0x1B0) {
        romfs(iso, at, size, layout)?;
    }
    Ok(())
}

/// The ExeFS at `start`, `len` long: its header of ten files, then them.
fn exefs(iso: &mut Iso, start: u64, len: u64, layout: &mut Layout) -> Result<()> {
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
fn romfs(iso: &mut Iso, start: u64, len: u64, layout: &mut Layout) -> Result<()> {
    layout.cuts.extent(start, len);
    let Some(ivfc) = read(iso, start, 0x60)? else {
        return Ok(());
    };
    if ivfc[..4] != *b"IVFC" || le32(&ivfc, 4) != 0x10000 {
        return Ok(());
    }
    let master = le32(&ivfc, 8);
    let levels: [(u64, u64); 3] =
        std::array::from_fn(|k| (le64(&ivfc, 0x14 + 0x18 * k), le32(&ivfc, 0x1C + 0x18 * k)));
    // every card's blocks are of 4 KiB; sizes past the RomFS's are garbage
    if master > len || levels.iter().any(|&(size, log)| log != 12 || size > len) {
        return Ok(());
    }
    let level3 = (le32(&ivfc, 0x54) + master).next_multiple_of(SHA256_BLOCK);
    let level1 = (level3 + levels[2].0).next_multiple_of(SHA256_BLOCK);
    let level2 = (level1 + levels[0].0).next_multiple_of(SHA256_BLOCK);
    if level2 + levels[1].0 > len {
        return Ok(());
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
    if l2_len > 0 && l2_len == l3_len.div_ceil(SHA256_BLOCK) * 32 && check(iso, l3, l2, l2_len)? {
        layout.hashes.push((l2, l2_len, l2 - l3));
    }
    Ok(())
}

/// The files of the RomFS level 3 at `l3`, `len` long, from its file
/// metadata, each entry 0x20 bytes then its name, on 4 bytes.
fn files(iso: &mut Iso, l3: u64, len: u64, layout: &mut Layout) -> Result<()> {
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

/// Whether the level 2 hashes at `l2`, `len` long, are the SHA-256 of
/// each 4 KiB block of the level 3 at `l3`.
fn check(iso: &mut Iso, l3: u64, l2: u64, len: u64) -> Result<bool> {
    let Some(hashes) = read(iso, l2, len)? else {
        return Ok(false);
    };
    let mut buf = vec![0; CHECK_WINDOW as usize];
    let per_window = (CHECK_WINDOW / SHA256_BLOCK * 32) as usize;
    for (i, expected) in hashes.chunks(per_window).enumerate() {
        let buf = &mut buf[..expected.len() / 32 * SHA256_BLOCK as usize];
        iso.read_at(l3 + i as u64 * CHECK_WINDOW, buf)?;
        if !buf
            .par_chunks(SHA256_BLOCK as usize)
            .zip(expected.par_chunks(32))
            .all(|(block, hash)| Sha256::digest(block)[..] == *hash)
        {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use test_support::ctr;

    use super::*;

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
        let plans = plans(&mut Iso::open(&path).unwrap(), size, &mut cuts).unwrap();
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
            .filter(|plan| plan.kind == AreaKind::Sha256Blocks)
            .collect();
        assert_eq!(hashed.len(), 1);
        assert_eq!(
            (hashed[0].start, hashed[0].len),
            (card.level2.0 as u64, card.level2.1 as u64)
        );
        assert!(hashed[0].start - hashed[0].period.unwrap() < card.files[0].1 as u64);

        // a hash wrong: level 2 taken as it is
        let mut img = card.img.clone();
        img[card.level2.0 + 40] ^= 1;
        std::fs::write(&path, &img).unwrap();
        let plans = super::plans(
            &mut Iso::open(&path).unwrap(),
            size,
            &mut FileCuts::default(),
        )
        .unwrap();
        assert!(plans.iter().all(|plan| plan.kind == AreaKind::Raw));

        // NoCrypto clear: only the partition boundaries remain
        let mut img = card.img.clone();
        img[ctr::PARTITION + 0x18F] = 0;
        std::fs::write(&path, &img).unwrap();
        let mut cuts = FileCuts::default();
        let plans = super::plans(&mut Iso::open(&path).unwrap(), size, &mut cuts).unwrap();
        assert_eq!(plans.len(), 1);
        cuts.sort();
        let end = ctr::PARTITION as u64 + le32(&img, 0x124) * UNIT;
        assert_eq!(cuts.inside(0, size), [ctr::PARTITION as u64, end]);
    }
}
