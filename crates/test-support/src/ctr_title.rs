//! A synthetic 3DS eShop title, as its CDN folder holds it: a TMD, a file a
//! content and a ticket, under made-up keys. Its first content is an NCCH
//! with an ExHeader, an ExeFS and a RomFS under the secondary keyslot, its
//! second one with neither ExHeader nor secondary key, as a manual is; both
//! are compressible once decrypted, and noise until.

use std::path::Path;

use aes::Aes128;
use aes::cipher::{Array, BlockCipherEncrypt, KeyInit};
use sha2::{Digest, Sha256};

/// Made-up keys, as Azahar's `aes_keys.txt` names them.
pub const KEYS: &str = "\
generatorConstant=1FF9E9AAC5FE0408024591DC5D52768A
slot0x3DKeyX=0123456789ABCDEF0123456789ABCDEF
common0=00112233445566778899AABBCCDDEEFF
slot0x2CKeyX=2C2C2C2C2C2C2C2C2C2C2C2C2C2C2C2C
slot0x25KeyX=25252525252525252525252525252525
";

/// The title's ID, a 3DS application's, and its version.
pub const TITLE_ID: u64 = 0x0004_0000_0012_3400;
pub const VERSION: u16 = 16;
const TITLE_KEY: [u8; 16] = [0x7E; 16];
/// The seed of the title's first content, its program ID's, as a line of
/// the keys: what [`seeded`] needs.
pub const SEED: [u8; 16] = [0x5E; 16];
pub const SEED_LINE: &str = "seed_0004000000123400=5E5E5E5E5E5E5E5E5E5E5E5E5E5E5E5E\n";

/// Flag an NCCH header as taking [`SEED`], its hash put in.
pub fn seeded(header: &mut [u8]) {
    header[0x18F] |= 0x20;
    let program_id = &header[0x118..0x120];
    let check = Sha256::new()
        .chain_update(SEED)
        .chain_update(program_id)
        .finalize();
    header[0x114..0x118].copy_from_slice(&check[..4]);
}

fn key(name: &str) -> u128 {
    let line = KEYS.lines().find(|line| line.starts_with(name)).unwrap();
    u128::from_str_radix(&line[name.len() + 1..], 16).unwrap()
}

/// The normal key the 3DS's scrambler makes of keyX `x` and keyY `y`.
pub fn scramble(x: u128, y: u128) -> [u8; 16] {
    (x.rotate_left(2) ^ y)
        .wrapping_add(key("generatorConstant"))
        .rotate_left(87)
        .to_be_bytes()
}

fn noise(len: usize, mut state: u64) -> Vec<u8> {
    (0..len)
        .map(|_| {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
            (state >> 56) as u8
        })
        .collect()
}

/// Bytes that compress: a short pattern, over and over.
fn pattern(len: usize, seed: u8) -> Vec<u8> {
    (0..len)
        .map(|i| seed.wrapping_add((i % 61) as u8))
        .collect()
}

fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

/// XOR `buf`, an NCCH region's bytes from `at`, with the AES-128-CTR
/// keystream of `key` from `counter`.
fn ctr(key: &[u8; 16], counter: u128, at: usize, buf: &mut [u8]) {
    let cipher = Aes128::new(key.into());
    for (i, byte) in buf.iter_mut().enumerate() {
        let o = at + i;
        let mut block = Array::from((counter + (o / 16) as u128).to_be_bytes());
        cipher.encrypt_block(&mut block);
        *byte ^= block[o % 16];
    }
}

fn cbc(key: &[u8; 16], iv: [u8; 16], buf: &mut [u8]) {
    let cipher = Aes128::new(key.into());
    let mut chain = iv;
    for block in buf.chunks_mut(16) {
        for (b, c) in block.iter_mut().zip(chain) {
            *b ^= c;
        }
        let mut out = Array::from(<[u8; 16]>::try_from(&*block).unwrap());
        cipher.encrypt_block(&mut out);
        block.copy_from_slice(&out);
        chain = out.into();
    }
}

/// An NCCH, plain: its ExeFS files, its RomFS's length, and whether it has
/// an ExHeader and takes the secondary keyslot 0x25.
fn ncch(
    partition: u64,
    exheader: bool,
    secondary: bool,
    exefs: &[(&str, usize)],
    romfs: usize,
    seed: u8,
) -> Vec<u8> {
    const UNIT: usize = 0x200;
    let mut plain = noise(0x100, partition);
    plain.resize(0x200, 0);
    plain[0x100..0x104].copy_from_slice(b"NCCH");
    plain[0x108..0x110].copy_from_slice(&partition.to_le_bytes());
    plain[0x112..0x114].copy_from_slice(&2u16.to_le_bytes());
    plain[0x118..0x120].copy_from_slice(&partition.to_le_bytes());
    plain[0x188 + 3] = if secondary { 0x01 } else { 0x00 };
    if exheader {
        put32(&mut plain, 0x180, 0x400);
        plain.extend(pattern(0x800, seed));
        let digest = Sha256::digest(&plain[0x200..0x600]);
        plain[0x160..0x180].copy_from_slice(&digest);
    }
    // The ExeFS: its header, then each file on a unit
    let exefs_at = plain.len();
    let mut header = vec![0; UNIT];
    let mut files = Vec::new();
    for (i, (name, len)) in exefs.iter().enumerate() {
        let file = pattern(*len, seed.wrapping_add(i as u8 + 1));
        let offset = files.len();
        header[i * 16..i * 16 + name.len()].copy_from_slice(name.as_bytes());
        put32(&mut header, i * 16 + 8, offset as u32);
        put32(&mut header, i * 16 + 12, *len as u32);
        let digest = Sha256::digest(&file);
        header[UNIT - 32 * (i + 1)..UNIT - 32 * i].copy_from_slice(&digest);
        files.extend(file);
        files.resize(files.len().next_multiple_of(UNIT), 0);
    }
    plain.extend(&header);
    plain.extend(&files);
    let exefs_len = plain.len() - exefs_at;
    // The RomFS, its superblock first
    let romfs_at = plain.len();
    let mut rom = pattern(romfs, seed.wrapping_add(0x40));
    rom[..4].copy_from_slice(b"IVFC");
    plain.extend(&rom);
    for (at, region) in [(0x1A0, (exefs_at, exefs_len)), (0x1B0, (romfs_at, romfs))] {
        put32(&mut plain, at, (region.0 / UNIT) as u32);
        put32(&mut plain, at + 4, (region.1 / UNIT) as u32);
        put32(&mut plain, at + 8, 1);
    }
    let digest = Sha256::digest(&plain[exefs_at..exefs_at + UNIT]);
    plain[0x1C0..0x1E0].copy_from_slice(&digest);
    let digest = Sha256::digest(&plain[romfs_at..romfs_at + UNIT]);
    plain[0x1E0..0x200].copy_from_slice(&digest);
    let units = (plain.len() / UNIT) as u32;
    put32(&mut plain, 0x104, units);
    plain
}

fn le32(bytes: &[u8], at: usize) -> usize {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}

/// The NCCH `plain` encrypted as its header says: the ExHeader and the
/// ExeFS under 0x2C but its keyed files under the secondary slot, exactly
/// their bytes; the RomFS under the secondary slot. A fixed key is zeros, a
/// seed is [`SEED`], and version 1 counts from each region's offset.
fn encrypt(plain: &[u8]) -> Vec<u8> {
    const UNIT: usize = 0x200;
    let partition = u64::from_le_bytes(plain[0x108..0x110].try_into().unwrap());
    let version = plain[0x112];
    let region = |at: usize| (le32(plain, at) * UNIT, le32(plain, at + 4) * UNIT);
    let (exefs_at, exefs_len) = region(0x1A0);
    let (romfs_at, romfs_len) = region(0x1B0);
    let y = u128::from_be_bytes(plain[..16].try_into().unwrap());
    let second_y = match plain[0x18F] & 0x20 {
        0 => y,
        _ => {
            let digest = Sha256::new()
                .chain_update(&plain[..16])
                .chain_update(SEED)
                .finalize();
            u128::from_be_bytes(digest[..16].try_into().unwrap())
        }
    };
    let (primary, second) = match plain[0x18F] & 0x01 {
        0 => (
            scramble(key("slot0x2CKeyX"), y),
            match plain[0x188 + 3] {
                0x01 => scramble(key("slot0x25KeyX"), second_y),
                _ => scramble(key("slot0x2CKeyX"), second_y),
            },
        ),
        _ => ([0; 16], [0; 16]),
    };
    let counter = |kind: u128| match version {
        1 => {
            let at = [0, 0x200, exefs_at, romfs_at][kind as usize] as u128;
            (partition.swap_bytes() as u128) << 64 | at
        }
        _ => (partition as u128) << 64 | kind << 56,
    };
    let mut encrypted = plain.to_vec();
    if le32(plain, 0x180) != 0 {
        ctr(&primary, counter(1), 0, &mut encrypted[0x200..0xA00]);
    }
    if exefs_len > 0 {
        let exefs = exefs_at..exefs_at + exefs_len;
        ctr(&primary, counter(2), 0, &mut encrypted[exefs.clone()]);
        for entry in plain[exefs][..0xA0].chunks(16) {
            let len = le32(entry, 12);
            if len == 0 || entry.starts_with(b"icon\0") || entry.starts_with(b"banner\0") {
                continue;
            }
            let at = UNIT + le32(entry, 8);
            let range = exefs_at + at..exefs_at + at + len;
            // the primary keystream off, the secondary's on
            ctr(&primary, counter(2), at, &mut encrypted[range.clone()]);
            ctr(&second, counter(2), at, &mut encrypted[range]);
        }
    }
    ctr(
        &second,
        counter(3),
        0,
        &mut encrypted[romfs_at..romfs_at + romfs_len],
    );
    encrypted
}

/// The plaintext game card `img`, its partition at [`crate::ctr::PARTITION`],
/// encrypted as a retail card is under [`KEYS`]: NoCrypto cleared, a KeyY,
/// a partition ID, the secondary slot 0x25, its ExeFS files hashed into
/// the ExeFS's header, and its ExeFS's and RomFS's first unit into the
/// NCCH's.
pub fn encrypt_card(img: &[u8]) -> Vec<u8> {
    card_pair(img).1
}

/// The same card with its completed headers, first decrypted with
/// NoCrypto set, then as the encrypted dump.
pub fn card_pair(img: &[u8]) -> (Vec<u8>, Vec<u8>) {
    let at = crate::ctr::PARTITION;
    let len = le32(img, 0x124) * crate::ctr::UNIT;
    let mut ncch = img[at..at + len].to_vec();
    ncch[..0x100].copy_from_slice(&noise(0x100, 7));
    ncch[0x108..0x110].copy_from_slice(&0x0004_0000_0056_7800u64.to_le_bytes());
    ncch[0x18B] = 0x01;
    ncch[0x18F] = 0;
    // each ExeFS file's hash, at its header's end, last file first
    if le32(&ncch, 0x1A4) > 0 {
        let exefs = le32(&ncch, 0x1A0) * crate::ctr::UNIT;
        for i in 0..10 {
            let entry = exefs + i * 16;
            let (at, len) = (le32(&ncch, entry + 8), le32(&ncch, entry + 12));
            if len > 0 {
                let file = exefs + crate::ctr::UNIT + at;
                let digest = Sha256::digest(&ncch[file..file + len]);
                let hash = exefs + crate::ctr::UNIT - 32 * (i + 1);
                ncch[hash..hash + 32].copy_from_slice(&digest);
            }
        }
    }
    for (region, hash) in [(0x1A0, 0x1C0), (0x1B0, 0x1E0)] {
        if le32(&ncch, region + 4) > 0 {
            put32(&mut ncch, region + 8, 1);
            let start = le32(&ncch, region) * crate::ctr::UNIT;
            let digest = Sha256::digest(&ncch[start..start + crate::ctr::UNIT]);
            ncch[hash..hash + 32].copy_from_slice(&digest);
        }
    }
    let mut encrypted = img.to_vec();
    encrypted[at..at + len].copy_from_slice(&encrypt(&ncch));
    let mut plain = img.to_vec();
    ncch[0x18F] |= 4;
    plain[at..at + len].copy_from_slice(&ncch);
    (plain, encrypted)
}

/// A signed blob: an RSA-2048 signature, its type 0x10004, then `body`.
fn signed(body: Vec<u8>, seed: u64) -> Vec<u8> {
    let mut blob = 0x0001_0004u32.to_be_bytes().to_vec();
    blob.extend(noise(0x100, seed));
    blob.resize(0x140, 0);
    blob.extend(body);
    blob
}

/// Write the title's CDN folder in `dir`: `00000000` and `00000001`,
/// `tmd.16` and `cetk`, each signed blob followed by made-up certificates
/// as the CDN's are. Returns the NCCHs' plaintexts.
pub fn title(dir: &Path) -> Vec<Vec<u8>> {
    title_with(dir, |_| {})
}

/// [`title`], `edit` applied to the first content's NCCH header, which no
/// CTR layer covers, before the TMD hashes it.
pub fn title_with(dir: &Path, edit: fn(&mut [u8])) -> Vec<Vec<u8>> {
    title_edited(dir, edit, false)
}

/// [`title`], `edit` applied to the first content's NCCH header before it
/// is encrypted, as that header then says.
pub fn title_encrypted_with(dir: &Path, edit: fn(&mut [u8])) -> Vec<Vec<u8>> {
    title_edited(dir, edit, true)
}

fn title_edited(dir: &Path, edit: fn(&mut [u8]), before: bool) -> Vec<Vec<u8>> {
    let mut plains = [
        ncch(
            0x0004_0000_0012_3400,
            true,
            true,
            &[(".code", 0x1234), ("icon", 0x36C0), ("logo", 0x2008)],
            0x9000,
            3,
        ),
        ncch(
            0x0005_0000_0012_3400,
            false,
            false,
            &[("icon", 0x400)],
            0x2200,
            9,
        ),
    ];
    if before {
        edit(&mut plains[0][..0x200]);
    }
    let mut contents: Vec<(Vec<u8>, Vec<u8>)> = plains
        .into_iter()
        .map(|plain| {
            let encrypted = encrypt(&plain);
            (plain, encrypted)
        })
        .collect();
    if !before {
        edit(&mut contents[0].0[..0x200]);
        edit(&mut contents[0].1[..0x200]);
    }
    let mut records = Vec::new();
    let mut plains = Vec::new();
    for (index, (plain, encrypted)) in contents.into_iter().enumerate() {
        // The CDN's chain from the content index's IV, its two bytes first;
        // the TMD hashes what it encrypts, the NCCH as it is
        let mut iv = [0; 16];
        iv[..2].copy_from_slice(&(index as u16).to_be_bytes());
        let mut file = encrypted.clone();
        cbc(&TITLE_KEY, iv, &mut file);
        let mut record = (index as u32).to_be_bytes().to_vec();
        record.extend((index as u16).to_be_bytes());
        record.extend(1u16.to_be_bytes());
        record.extend((file.len() as u64).to_be_bytes());
        record.extend(Sha256::digest(&encrypted));
        records.extend(record);
        std::fs::write(dir.join(format!("{index:08x}")), &file).unwrap();
        plains.push(plain);
    }
    let mut tmd = vec![0; 0xC4 + 64 * 0x24];
    tmd[0x4C..0x54].copy_from_slice(&TITLE_ID.to_be_bytes());
    tmd[0x9C..0x9E].copy_from_slice(&VERSION.to_be_bytes());
    tmd[0x9E..0xA0].copy_from_slice(&2u16.to_be_bytes());
    tmd.extend(records);
    let mut tmd = signed(tmd, 1);
    tmd.extend(noise(0x700, 2));
    std::fs::write(dir.join(format!("tmd.{VERSION}")), tmd).unwrap();

    let mut ticket = vec![0; 0x210];
    let mut iv = [0; 16];
    iv[..8].copy_from_slice(&TITLE_ID.to_be_bytes());
    let mut wrapped = TITLE_KEY;
    cbc(
        &scramble(key("slot0x3DKeyX"), key("common0")),
        iv,
        &mut wrapped,
    );
    ticket[0x7F..0x8F].copy_from_slice(&wrapped);
    ticket[0x9C..0xA4].copy_from_slice(&TITLE_ID.to_be_bytes());
    ticket[0xB1] = 0;
    let mut ticket = signed(ticket, 3);
    ticket.extend(noise(0x700, 4));
    std::fs::write(dir.join("cetk"), ticket).unwrap();
    plains
}
