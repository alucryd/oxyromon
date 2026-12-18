//! A synthetic 3DS game card, plaintext as No-Intro's decrypted DAT lists
//! them: an NCSD header, one NCCH partition flagged NoCrypto, its ExeFS and
//! its RomFS, the latter's IVFC hash levels hashed as a card's are.

use sha2::{Digest, Sha256};

/// A media unit, which the NCSD and NCCH headers count in.
pub const UNIT: usize = 0x200;
/// An IVFC level's block, each hashed by the level above it.
pub const BLOCK: usize = 0x1000;
/// Where the card's only partition starts.
pub const PARTITION: usize = 0x4000;

pub struct Card {
    /// The whole card, padded with 0xFF to its size.
    pub img: Vec<u8>,
    /// Where each RomFS file lies in `img`.
    pub files: Vec<(String, usize, usize)>,
    /// Where the RomFS's level 2 hashes lie, and how long they are.
    pub level2: (usize, usize),
}

fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn put64(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

fn pad(bytes: &mut Vec<u8>, to: usize) {
    bytes.resize(bytes.len().next_multiple_of(to), 0);
}

/// The SHA-256 of each `BLOCK` of `bytes`, the last zero-padded.
fn hashes(bytes: &[u8]) -> Vec<u8> {
    bytes
        .chunks(BLOCK)
        .flat_map(|block| {
            let mut block = block.to_vec();
            block.resize(BLOCK, 0);
            Sha256::digest(&block).to_vec()
        })
        .collect()
}

/// `exefs` the ExeFS's files, at most 10, names of 8 bytes at most;
/// `romfs` the RomFS's, all in its root.
pub fn card(exefs: &[(&str, Vec<u8>)], romfs: &[(&str, Vec<u8>)]) -> Card {
    // ExeFS: a header of 10 entries, then the files, each on a unit;
    // without files, the card has no ExeFS at all, as an NCCH may
    let mut ex = if exefs.is_empty() {
        Vec::new()
    } else {
        vec![0; UNIT]
    };
    for (i, (name, bytes)) in exefs.iter().enumerate() {
        let at = ex.len() - UNIT;
        ex[i * 16..i * 16 + name.len()].copy_from_slice(name.as_bytes());
        put32(&mut ex, i * 16 + 8, at as u32);
        put32(&mut ex, i * 16 + 12, bytes.len() as u32);
        ex.extend_from_slice(bytes);
        pad(&mut ex, UNIT);
    }

    // Level 3: its header, a root directory, the files' metadata, their data
    let mut meta = Vec::new();
    let mut data = Vec::new();
    let mut offsets = Vec::new();
    for (name, bytes) in romfs {
        pad(&mut data, 16);
        offsets.push(data.len());
        let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut entry = vec![0; 0x20];
        put32(&mut entry, 4, u32::MAX);
        put64(&mut entry, 8, data.len() as u64);
        put64(&mut entry, 0x10, bytes.len() as u64);
        put32(&mut entry, 0x18, u32::MAX);
        put32(&mut entry, 0x1C, name.len() as u32);
        entry.extend_from_slice(&name);
        pad(&mut entry, 4);
        meta.extend_from_slice(&entry);
        data.extend_from_slice(bytes);
    }
    let root = 0x28 + 4;
    let file_meta = root + 0x18 + 4;
    let file_data = (file_meta + meta.len()).next_multiple_of(16);
    let mut l3 = vec![0; file_data];
    put32(&mut l3, 0, 0x28);
    for (at, value) in [
        (4, 0x28),
        (8, 4),
        (0xC, root),
        (0x10, 0x18),
        (0x14, root + 0x18),
        (0x18, 4),
        (0x1C, file_meta),
        (0x20, meta.len()),
        (0x24, file_data),
    ] {
        put32(&mut l3, at, value as u32);
    }
    l3[file_meta..file_meta + meta.len()].copy_from_slice(&meta);
    l3.extend_from_slice(&data);

    // The hash levels: L2 hashes L3, L1 hashes L2, the master hash L1
    let l2 = hashes(&l3);
    let l1 = hashes(&l2);
    let master = hashes(&l1);
    let mut rom = vec![0; 0x60];
    rom[..4].copy_from_slice(b"IVFC");
    put32(&mut rom, 4, 0x10000);
    put32(&mut rom, 8, master.len() as u32);
    for (k, len) in [l1.len(), l2.len(), l3.len()].into_iter().enumerate() {
        put64(&mut rom, 0x14 + 0x18 * k, len as u64);
        put32(&mut rom, 0x1C + 0x18 * k, 12);
    }
    put32(&mut rom, 0x54, 0x5C);
    rom.truncate(0x5C);
    rom.extend_from_slice(&master);
    pad(&mut rom, BLOCK);
    let l3_at = rom.len();
    rom.extend_from_slice(&l3);
    pad(&mut rom, BLOCK);
    rom.extend_from_slice(&l1);
    pad(&mut rom, BLOCK);
    let l2_at = rom.len();
    rom.extend_from_slice(&l2);
    pad(&mut rom, UNIT);

    // The NCCH: its header, then the ExeFS and the RomFS, each on a unit
    let mut ncch = vec![0; UNIT];
    ncch[0x100..0x104].copy_from_slice(b"NCCH");
    ncch[0x18F] = 4;
    let ex_at = if ex.is_empty() { 0 } else { UNIT };
    let rom_at = UNIT + ex.len();
    for (at, value) in [
        (0x1A0, ex_at),
        (0x1A4, ex.len()),
        (0x1B0, rom_at),
        (0x1B4, rom.len()),
    ] {
        put32(&mut ncch, at, (value / UNIT) as u32);
    }
    put32(&mut ncch, 0x104, ((rom_at + rom.len()) / UNIT) as u32);
    ncch.extend_from_slice(&ex);
    ncch.extend_from_slice(&rom);

    // The NCSD: its header, the partition, then 0xFF to a whole MiB
    let mut img = vec![0; PARTITION];
    let size = (PARTITION + ncch.len()).next_multiple_of(1 << 20);
    img[..0x100].fill(0x5A);
    img[0x100..0x104].copy_from_slice(b"NCSD");
    put32(&mut img, 0x104, (size / UNIT) as u32);
    put32(&mut img, 0x120, (PARTITION / UNIT) as u32);
    put32(&mut img, 0x124, (ncch.len() / UNIT) as u32);
    img.extend_from_slice(&ncch);
    img.resize(size, 0xFF);

    let l3_at = PARTITION + rom_at + l3_at;
    Card {
        img,
        files: romfs
            .iter()
            .zip(offsets)
            .map(|((name, bytes), at)| (name.to_string(), l3_at + file_data + at, bytes.len()))
            .collect(),
        level2: (PARTITION + rom_at + l2_at, l2.len()),
    }
}
