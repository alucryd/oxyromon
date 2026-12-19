// SPDX-License-Identifier: MIT OR Apache-2.0
//! A DS game card cut by its files: chunks for each region the header
//! points at, the ARM9 and ARM7 binaries, their overlay tables, the file
//! name and allocation tables and the banner, for each file the allocation
//! table lists, overlays included, and for each stretch between them,
//! so that a file's first chunk starts with the file, as it does in the
//! game's other copies and in what an alloy builds from it. A DSi-enhanced
//! card's ARM9i and ARM7i binaries get theirs too. What lies past the card's
//! end is cut no further.

use super::ctr_card::le32;
use super::*;

/// What the allocation table may take, past which the files are not cut:
/// 16 MiB, room for every one of the 65,536 IDs an FNT numbers.
const MAX_FAT: u64 = 16 << 20;

/// The banner's length by its version, the first two bytes.
fn banner_len(version: u16) -> u64 {
    match version {
        2 => 0x940,
        3 => 0xA40,
        0x103 => 0x23C0,
        _ => 0x840,
    }
}

/// Record the DS card's file and system boundaries.
pub(super) fn cuts(iso: &mut Iso, size: u64, cuts: &mut FileCuts) -> Result<()> {
    if size < 0x1000 {
        return Ok(());
    }
    let mut header = [0; 0x1000];
    iso.read_at(0, &mut header)?;
    // what lies within the card, of what the header says is at `at`
    let within = |at: u64, len: u64| {
        at.checked_add(len)
            .is_some_and(|end| len > 0 && end <= size)
    };
    cuts.bound(le32(&header, 0x84).min(size));
    cuts.bound(le32(&header, 0x80).min(size));
    let mut region = |at: u64, len: u64| {
        if within(at, len) {
            cuts.extent(at, len);
        }
    };
    // ARM9, ARM7, FNT, FAT, and the overlay tables
    for entry in [0x20, 0x30] {
        region(le32(&header, entry), le32(&header, entry + 0xC));
    }
    for entry in [0x40, 0x48, 0x50, 0x58] {
        region(le32(&header, entry), le32(&header, entry + 4));
    }
    let banner = le32(&header, 0x68);
    if banner > 0 && within(banner, 2) {
        let mut version = [0; 2];
        iso.read_at(banner, &mut version)?;
        region(banner, banner_len(u16::from_le_bytes(version)));
    }
    // a DSi-enhanced card's ARM9i and ARM7i, and where its DSi area ends
    if header[0x12] & 2 != 0 {
        region(le32(&header, 0x1C0), le32(&header, 0x1CC));
        region(le32(&header, 0x1D0), le32(&header, 0x1DC));
        cuts.bound(le32(&header, 0x210).min(size));
    }
    let (fat, fat_len) = (le32(&header, 0x48), le32(&header, 0x4C));
    if within(fat, fat_len) && fat_len <= MAX_FAT {
        let mut table = vec![0; fat_len as usize];
        iso.read_at(fat, &mut table)?;
        for entry in table.as_chunks::<8>().0 {
            let (start, end) = (le32(entry, 0), le32(entry, 4));
            if end > start && end <= size {
                cuts.extent(start, end - start);
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use test_support::nds;

    use super::*;

    fn boundaries(path: &Path) -> Vec<u64> {
        let mut iso = Iso::open(path).unwrap();
        let size = iso.size();
        let mut files = FileCuts::default();
        cuts(&mut iso, size, &mut files).unwrap();
        files.sort();
        files.inside(0, size).to_vec()
    }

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
        let ends = boundaries(&path);
        let starts = |start: u64, len: u64| ends.contains(&start) && ends.contains(&(start + len));
        // each file and overlay cut, from the FAT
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
        // the padding past the used size
        assert!(ends.contains(&le32(&img, 0x80)));

        // a header pointing past the card cuts nothing there
        let mut img = img;
        img[0x4C..0x50].copy_from_slice(&u32::MAX.to_le_bytes());
        std::fs::write(&path, &img).unwrap();
        assert!(!boundaries(&path).contains(&(fat as u64 + fat_len as u64)));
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
        let ends = boundaries(&path);
        let starts = |start: u64, len: u64| ends.contains(&start) && ends.contains(&(start + len));
        assert!(starts(used, 0x100), "ARM9i");
        assert!(starts(used + 0x100, 0x80), "ARM7i");
        assert!(starts(used + 0x180, 0x280), "up to the DSi area's end");
        assert!(ends.contains(&(used + 0x400)));
    }

    #[test]
    fn a_full_fat_keeps_every_cut_in_one_area() {
        // 65,536 one-byte files separated by one-byte gaps. The old
        // area budget could not describe even the files and gaps alone.
        let count = 1 << 16;
        let fat = 0x1000;
        let data = fat + 8 * count;
        let mut img = vec![0u8; data + count * 2];
        img[0x48..0x4c].copy_from_slice(&(fat as u32).to_le_bytes());
        img[0x4c..0x50].copy_from_slice(&((count * 8) as u32).to_le_bytes());
        for i in 0..count {
            let at = fat + i * 8;
            let file = (data + i * 2) as u32;
            img[at..at + 4].copy_from_slice(&file.to_le_bytes());
            img[at + 4..at + 8].copy_from_slice(&(file + 1).to_le_bytes());
        }
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("card.nds");
        let ore = dir.path().join("card.ore");
        std::fs::write(&input, &img).unwrap();
        let options = Options {
            platform: Some("nds"),
            ..Default::default()
        };
        compress(&input, &ore, &options, &[], &mut |_| {}).unwrap();
        let bytes = std::fs::read(&ore).unwrap();
        let header = Header::read(bytes[..HEADER_LEN].try_into().unwrap()).unwrap();
        assert!(header.chunk_count as usize >= 2 * count);
        let at = header.meta_offset as usize;
        let meta: Meta = from_cbor(&bytes[at..at + header.meta_len as usize]).unwrap();
        assert_eq!(meta.media.areas.len(), 1);
        let mut back = vec![0; img.len()];
        Reader::open(&ore).unwrap().read_at(0, &mut back).unwrap();
        assert!(back == img);
    }
}
