// SPDX-License-Identifier: MIT OR Apache-2.0
//! A DS game card cut by its files: an area for each region the header
//! points at, the ARM9 and ARM7 binaries, their overlay tables, the file
//! name and allocation tables and the banner, for each file the allocation
//! table lists, overlays included, and one for each stretch between them,
//! so that a file's first chunk starts with the file, as it does in the
//! game's other copies and in what an alloy builds from it. A DSi-enhanced
//! card's ARM9i and ARM7i binaries get theirs too. What lies past the card's
//! end is cut no further.

use super::vita_card::cuts;
use super::*;

/// What the allocation table may take, past which the files are not cut:
/// 16 MiB, room for every one of the 65,536 IDs an FNT numbers.
const MAX_FAT: u64 = 16 << 20;

fn le32(bytes: &[u8], at: usize) -> u64 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()).into()
}

/// The banner's length by its version, the first two bytes.
fn banner_len(version: u16) -> u64 {
    match version {
        2 => 0x940,
        3 => 0xA40,
        0x103 => 0x23C0,
        _ => 0x840,
    }
}

/// The areas of the DS card `iso`, of `size` bytes, its files not cut
/// apart past `max` areas.
pub(super) fn plans(iso: &mut Iso, size: u64, max: usize) -> Result<Vec<Plan>> {
    if size < 0x1000 {
        return Ok(vec![raw(0, size)]);
    }
    let mut header = [0; 0x1000];
    iso.read_at(0, &mut header)?;
    // what lies within the card, of what the header says is at `at`
    let within = |at: u64, len: u64| {
        at.checked_add(len)
            .is_some_and(|end| len > 0 && end <= size)
    };
    let mut bounds = vec![le32(&header, 0x84).min(size), le32(&header, 0x80).min(size)];
    let mut extents = Vec::new();
    let mut region = |at: u64, len: u64, extents: &mut Vec<(u64, u64)>| {
        if within(at, len) {
            bounds.extend([at, at + len]);
            extents.push((at, len));
        }
    };
    // ARM9, ARM7, FNT, FAT, and the overlay tables
    for entry in [0x20, 0x30] {
        region(
            le32(&header, entry),
            le32(&header, entry + 0xC),
            &mut extents,
        );
    }
    for entry in [0x40, 0x48, 0x50, 0x58] {
        region(le32(&header, entry), le32(&header, entry + 4), &mut extents);
    }
    let banner = le32(&header, 0x68);
    if banner > 0 && within(banner, 2) {
        let mut version = [0; 2];
        iso.read_at(banner, &mut version)?;
        region(
            banner,
            banner_len(u16::from_le_bytes(version)),
            &mut extents,
        );
    }
    // a DSi-enhanced card's ARM9i and ARM7i, and where its DSi area ends
    if header[0x12] & 2 != 0 {
        region(le32(&header, 0x1C0), le32(&header, 0x1CC), &mut extents);
        region(le32(&header, 0x1D0), le32(&header, 0x1DC), &mut extents);
        bounds.push(le32(&header, 0x210).min(size));
    }
    let (fat, fat_len) = (le32(&header, 0x48), le32(&header, 0x4C));
    if within(fat, fat_len) && fat_len <= MAX_FAT {
        let mut table = vec![0; fat_len as usize];
        iso.read_at(fat, &mut table)?;
        for entry in table.as_chunks::<8>().0 {
            let (start, end) = (le32(entry, 0), le32(entry, 4));
            if end > start && end <= size {
                extents.push((start, end - start));
            }
        }
    }
    bounds.sort_unstable();
    bounds.dedup();
    extents.sort_unstable();
    extents.dedup();
    Ok(cuts(size, &bounds, &extents, max)
        .into_iter()
        .map(|cut| raw(cut.start, cut.len))
        .collect())
}

#[cfg(test)]
mod tests {
    use test_support::nds;

    use super::*;

    #[test]
    fn the_card_is_cut_at_its_files() {
        let files: &[(&str, &[u8])] = &[
            ("a.bin", &[1; 0x345]),
            ("snd/b.sdat", &[2; 0x1001]),
            ("empty", &[]),
        ];
        let img = nds::card_with(2, 1, 0x103, files, 0xFF, false);
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("card.nds");
        std::fs::write(&path, &img).unwrap();
        let size = img.len() as u64;
        let plans = plans(&mut Iso::open(&path).unwrap(), size, usize::MAX).unwrap();
        // tiling the card
        let mut at = 0;
        for plan in &plans {
            assert_eq!(plan.start, at);
            assert_eq!(plan.kind, AreaKind::Raw);
            at += plan.len;
        }
        assert_eq!(at, size);
        let starts = |start: u64, len: u64| {
            plans
                .iter()
                .any(|plan| plan.start == start && plan.len == len)
        };
        // each file and overlay an area, from the FAT
        let (fat, fat_len) = (le32(&img, 0x48) as usize, le32(&img, 0x4C) as usize);
        let mut cut = 0;
        for entry in img[fat..fat + fat_len].as_chunks::<8>().0 {
            let (start, end) = (le32(entry, 0), le32(entry, 4));
            if end > start {
                assert!(starts(start, end - start), "a file at {start:#x}");
                cut += 1;
            }
        }
        // three overlays and two files with data
        assert_eq!(cut, 5);
        // the regions the header points at
        for (at, len) in [
            (le32(&img, 0x20), le32(&img, 0x2C)),
            (le32(&img, 0x30), le32(&img, 0x3C)),
            (le32(&img, 0x40), le32(&img, 0x44)),
            (fat as u64, fat_len as u64),
            (le32(&img, 0x50), le32(&img, 0x54)),
            (le32(&img, 0x58), le32(&img, 0x5C)),
            (le32(&img, 0x68), 0x23C0),
        ] {
            assert!(starts(at, len), "a region at {at:#x}");
        }
        // the padding past the used size an area of its own
        assert!(plans.iter().any(|plan| plan.start == le32(&img, 0x80)));

        // a header pointing past the card cuts nothing there
        let mut img = img;
        img[0x4C..0x50].copy_from_slice(&u32::MAX.to_le_bytes());
        std::fs::write(&path, &img).unwrap();
        let plans = super::plans(&mut Iso::open(&path).unwrap(), size, usize::MAX).unwrap();
        assert_eq!(plans.iter().map(|plan| plan.len).sum::<u64>(), size);
        assert!(
            !plans
                .iter()
                .any(|plan| plan.start == fat as u64 && plan.len == fat_len as u64)
        );
    }

    #[test]
    fn a_dsi_enhanced_card_is_cut_at_its_dsi_binaries() {
        let mut img = nds::card_with(1, 0, 1, &[("a.bin", &[1; 0x345])], 0xFF, true);
        let used = le32(&img, 0x80);
        // ARM9i and ARM7i in the padding, the DSi area ending past them
        let put = |img: &mut Vec<u8>, at: usize, value: u64| {
            img[at..at + 4].copy_from_slice(&(value as u32).to_le_bytes())
        };
        put(&mut img, 0x1C0, used);
        put(&mut img, 0x1CC, 0x100);
        put(&mut img, 0x1D0, used + 0x100);
        put(&mut img, 0x1DC, 0x80);
        put(&mut img, 0x210, used + 0x400);
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("card.nds");
        std::fs::write(&path, &img).unwrap();
        let size = img.len() as u64;
        let plans = plans(&mut Iso::open(&path).unwrap(), size, usize::MAX).unwrap();
        assert_eq!(plans.iter().map(|plan| plan.len).sum::<u64>(), size);
        let starts = |start: u64, len: u64| {
            plans
                .iter()
                .any(|plan| plan.start == start && plan.len == len)
        };
        assert!(starts(used, 0x100), "ARM9i");
        assert!(starts(used + 0x100, 0x80), "ARM7i");
        assert!(starts(used + 0x180, 0x280), "up to the DSi area's end");
        assert!(plans.iter().any(|plan| plan.start == used + 0x400));
    }
}
