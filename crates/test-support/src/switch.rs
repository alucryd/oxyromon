//! A synthetic Nintendo Switch NSP: one title, its CNMT in a Meta NCA, a
//! Program NCA for an NSZ to compress, and for an application or a patch a
//! rights-managed control NCA whose RomFS holds its NACP, with the ticket
//! granting its title key. Keys made up, as nsz-rs's tests use them, built
//! with nsz-rs's own crypto.

use nsz_rs::crypto::{ctr, ecb, xtsn};
pub use nsz_rs::format::nacp::{Board, Language};
use nsz_rs::format::{nca, pfs0};
use nsz_rs::keys::Keys;
use sha2::{Digest, Sha256};

/// A `prod.keys` with made-up values: the sources, master key 0 and the
/// header key are all a synthetic NSP needs.
pub const KEYS: &str = "\
aes_kek_generation_source = 222930373e454c535a61686f767d848b
aes_key_generation_source = 41484f565d646b727980878e959ca3aa
titlekek_source = 60676e757c838a91989fa6adb4bbc2c9
key_area_key_application_source = 7f868d949ba2a9b0b7bec5ccd3dae1e8
key_area_key_ocean_source = 9ea5acb3bac1c8cfd6dde4ebf2f90007
key_area_key_system_source = bdc4cbd2d9e0e7eef5fc030a11181f26
master_key_00 = f3fa01080f161d242b323940474e555c
header_key = 000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f
";

pub const APPLICATION: u8 = 0x80;
pub const PATCH: u8 = 0x81;
pub const ADD_ON_CONTENT: u8 = 0x82;

/// [`KEYS`], unchecked: made-up keys fail the real ones' CRCs.
pub fn keys() -> Keys {
    Keys::from_str(KEYS, false).expect("synthetic keys parse")
}

/// One title of an NSP.
pub struct Title<'a> {
    pub title_id: u64,
    pub application_id: u64,
    pub version: u32,
    /// [`APPLICATION`], [`PATCH`] or [`ADD_ON_CONTENT`].
    pub title_type: u8,
    /// Names per language and display version, for its NACP; an add-on has
    /// none.
    pub nacp: Option<(&'a [(Language, &'a str)], &'a str)>,
    /// The languages its NACP supports.
    pub languages: &'a [Language],
    /// The boards that rated it in its NACP, at age 0; the others did not.
    pub rated: &'a [Board],
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// An NSP holding `title`.
pub fn nsp(title: &Title) -> Vec<u8> {
    nsp_of(std::slice::from_ref(title))
}

/// An NSP holding `titles`, as a merged NSP holds a game with its update and
/// DLC. Its header ends on 0x10 but not 0x20, as dumps from other tools than
/// nxdumptool do.
pub fn nsp_of(titles: &[Title]) -> Vec<u8> {
    let keys = keys();
    let mut members: Vec<(String, Vec<u8>)> = vec![];
    for (i, title) in titles.iter().enumerate() {
        members.extend(title_members(&keys, title, i as u8, true));
    }
    let files: Vec<(&str, &[u8])> = members
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    pfs0(&files, false)
}

/// The offset of a game card's root HFS0, as real cards place it.
const XCI_ROOT_OFFSET: usize = 0xF000;

/// The 0xFF padding an untrimmed [`xci`] ends with, past its valid data.
pub const XCI_PADDING: usize = 0x40000;

/// An XCI holding `titles` in its secure partition, their NCAs keyed by
/// their key area as a game card's are, with no ticket, and the card's key
/// area in front when `key_area` is set.
pub fn xci_of(titles: &[Title], key_area: bool) -> Vec<u8> {
    let keys = keys();
    let mut members: Vec<(String, Vec<u8>)> = vec![];
    for (i, title) in titles.iter().enumerate() {
        members.extend(title_members(&keys, title, i as u8, false));
    }
    let files: Vec<(&str, &[u8])> = members
        .iter()
        .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
        .collect();
    xci(&files, key_area)
}

/// An XCI whose secure partition holds `files`, (name, bytes) pairs, the
/// card's key area in front when `key_area` is set. Untrimmed: its valid
/// data, which its header gives the end of, is followed by [`XCI_PADDING`]
/// bytes of 0xFF.
pub fn xci(files: &[(&str, &[u8])], key_area: bool) -> Vec<u8> {
    let secure = hfs0(files);
    let root = hfs0(&[
        ("update", &hfs0(&[])),
        ("normal", &hfs0(&[])),
        ("secure", &secure),
    ]);
    let mut out = vec![0u8; XCI_ROOT_OFFSET];
    out[0x100..0x104].copy_from_slice(b"HEAD");
    out[0x130..0x138].copy_from_slice(&(XCI_ROOT_OFFSET as u64).to_le_bytes());
    out.extend_from_slice(&root);
    out.resize(out.len().next_multiple_of(0x200), 0xFF);
    let pages = (out.len() / 0x200 - 1) as u32;
    out[0x118..0x11C].copy_from_slice(&pages.to_le_bytes());
    out.resize(out.len() + XCI_PADDING, 0xFF);
    if key_area {
        out.splice(0..0, vec![0xAB; 0x1000]);
    }
    out
}

/// An HFS0 of (name, bytes) pairs, each hashing its first 0x200 bytes.
fn hfs0(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut string_table: Vec<u8> = vec![];
    let mut table: Vec<u8> = vec![];
    let mut at = 0u64;
    for (name, bytes) in files {
        let hashed = bytes.len().min(0x200);
        table.extend_from_slice(&at.to_le_bytes());
        table.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        table.extend_from_slice(&(string_table.len() as u32).to_le_bytes());
        table.extend_from_slice(&(hashed as u32).to_le_bytes());
        table.extend_from_slice(&[0; 8]);
        table.extend_from_slice(&Sha256::digest(&bytes[..hashed]));
        string_table.extend_from_slice(name.as_bytes());
        string_table.push(0);
        at += bytes.len() as u64;
    }
    string_table.resize(string_table.len().next_multiple_of(0x20), 0);
    let mut out = b"HFS0".to_vec();
    out.extend_from_slice(&(files.len() as u32).to_le_bytes());
    out.extend_from_slice(&(string_table.len() as u32).to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.extend_from_slice(&table);
    out.extend_from_slice(&string_table);
    for (_, bytes) in files {
        out.extend_from_slice(bytes);
    }
    out
}

/// The members of one title, the `i`th of its container: its NCAs, and with
/// `ticketed` its control NCA rights-managed and its ticket.
fn title_members(keys: &Keys, title: &Title, i: u8, ticketed: bool) -> Vec<(String, Vec<u8>)> {
    let mut members: Vec<(String, Vec<u8>)> = vec![];
    // (nca, content id, content type in the CNMT)
    let mut contents: Vec<(Vec<u8>, [u8; 16], u8)> = vec![];

    let program_plain: Vec<u8> = (0..0x8000u32).map(|i| (i / 7) as u8).collect();
    let program = build_nca(
        keys,
        nca::CONTENT_PROGRAM,
        [0; 16],
        [0x21; 16],
        &[section(0xC00, program_plain, 3, vec![])],
    );
    contents.push((program, [0x11 + i; 16], 1));

    let mut ticket = None;
    if let Some((names, display_version)) = title.nacp {
        let rights_id = match ticketed {
            true => rights_id(title.title_id),
            false => [0; 16],
        };
        let title_key = [0x5A; 16];
        let romfs = romfs(&nacp(names, title.languages, title.rated, display_version));
        // the RomFS behind a level of hashes, as the IVFC's last level
        let mut plain = vec![0u8; 0x200];
        plain.extend_from_slice(&romfs);
        plain.resize(plain.len().next_multiple_of(0x200), 0);
        let control = build_nca(
            keys,
            nca::CONTENT_CONTROL,
            rights_id,
            title_key,
            &[section(
                0xC00,
                plain,
                3,
                vec![(0x90, 0x200u64.to_le_bytes().to_vec())],
            )],
        );
        contents.push((control, [0x22 + i; 16], 3));
        if ticketed {
            ticket = Some((rights_id, build_ticket(keys, rights_id, title_key)));
        }
    }

    let mut cnmt = vec![0u8; 0x30];
    cnmt[0..8].copy_from_slice(&title.title_id.to_le_bytes());
    cnmt[8..12].copy_from_slice(&title.version.to_le_bytes());
    cnmt[12] = title.title_type;
    cnmt[14..16].copy_from_slice(&0x10u16.to_le_bytes());
    cnmt[16..18].copy_from_slice(&(contents.len() as u16).to_le_bytes());
    if title.title_type != APPLICATION {
        cnmt[0x20..0x28].copy_from_slice(&title.application_id.to_le_bytes());
    }
    for (bytes, id, content_type) in &contents {
        let mut entry = [0u8; 0x38];
        entry[..32].copy_from_slice(&Sha256::digest(bytes));
        entry[32..48].copy_from_slice(id);
        entry[48..54].copy_from_slice(&(bytes.len() as u64).to_le_bytes()[..6]);
        entry[54] = *content_type;
        cnmt.extend_from_slice(&entry);
        members.push((format!("{}.nca", hex(id)), bytes.clone()));
    }
    let mut meta_section = pfs0(
        &[(&format!("Application_{:016x}.cnmt", title.title_id), &cnmt)],
        true,
    );
    meta_section.resize(meta_section.len().next_multiple_of(0x200), 0);
    let meta = build_nca(
        keys,
        nca::CONTENT_META,
        [0; 16],
        [0x42; 16],
        &[section(0xC00, meta_section, 3, vec![])],
    );
    members.push((format!("{}.cnmt.nca", hex(&[0x33 + i; 16])), meta));
    if let Some((rights_id, ticket)) = ticket {
        members.push((format!("{}.tik", hex(&rights_id)), ticket));
    }
    members
}

/// A title's rights id: its title id, then its key generation.
fn rights_id(title_id: u64) -> [u8; 16] {
    let mut rights_id = [0u8; 16];
    rights_id[..8].copy_from_slice(&title_id.to_be_bytes());
    rights_id
}

/// A 0x4000-byte NACP.
fn nacp(
    names: &[(Language, &str)],
    languages: &[Language],
    rated: &[Board],
    display_version: &str,
) -> Vec<u8> {
    let mut nacp = vec![0u8; 0x4000];
    for (language, name) in names {
        let index = Language::ALL.iter().position(|l| l == language).unwrap();
        nacp[index * 0x300..index * 0x300 + name.len()].copy_from_slice(name.as_bytes());
    }
    let flags = languages.iter().fold(0u32, |flags, language| {
        flags | 1 << Language::ALL.iter().position(|l| l == language).unwrap()
    });
    nacp[0x302C..0x3030].copy_from_slice(&flags.to_le_bytes());
    // 0xFF, -1, where a board did not rate it
    for (i, board) in Board::ALL.iter().enumerate() {
        nacp[0x3040 + i] = if rated.contains(board) { 0 } else { 0xFF };
    }
    nacp[0x3060..0x3060 + display_version.len()].copy_from_slice(display_version.as_bytes());
    nacp
}

/// A RomFS whose root holds `control.nacp` alone.
fn romfs(nacp: &[u8]) -> Vec<u8> {
    romfs_of(&[("control.nacp", nacp)]).0
}

/// A RomFS holding `files`, (path, bytes) pairs, each on 0x10
/// bytes, and where each file's bytes start in it.
fn romfs_of(files: &[(&str, &[u8])]) -> (Vec<u8>, Vec<usize>) {
    // Encode nested RomFS fixtures as linked directory and file tables.
    // Keep the compact implicit root for flat fixtures.
    let mut dirs = Vec::new();
    // Each directory's (offset, parent offset), the root first
    let mut dir_ids = vec![(0u32, 0u32)];
    let mut parents = std::collections::BTreeMap::new();
    let mut leaves = Vec::new();
    for &(path, data) in files {
        let mut parent = 0u32;
        let mut parts = path.split('/');
        let leaf = parts.next_back().unwrap();
        for part in parts {
            parent = *parents.entry((parent, part)).or_insert_with(|| {
                if dirs.is_empty() {
                    dirs.resize(24, 0);
                }
                let id = dirs.len();
                dirs.resize(id + 24 + part.len().next_multiple_of(4), 0);
                dirs[id..id + 4].copy_from_slice(&parent.to_le_bytes());
                dirs[id + 20..id + 24].copy_from_slice(&(part.len() as u32).to_le_bytes());
                dirs[id + 24..id + 24 + part.len()].copy_from_slice(part.as_bytes());
                dir_ids.push((id as u32, parent));
                id as u32
            });
        }
        leaves.push((parent, leaf, data));
    }
    let meta = 0x60 + dirs.len();
    let entries: Vec<usize> = leaves
        .iter()
        .map(|(_, name, _)| 0x20 + name.len().next_multiple_of(4))
        .collect();
    let meta_len: usize = entries.iter().sum();
    // Each file entry's offset in the file table
    let file_ids: Vec<u32> = entries
        .iter()
        .scan(0, |at, len| {
            let id = *at as u32;
            *at += len;
            Some(id)
        })
        .collect();
    let next_file = |after: usize, parent: u32| {
        (after..leaves.len())
            .find(|&j| leaves[j].0 == parent)
            .map_or(u32::MAX, |j| file_ids[j])
    };
    if !dirs.is_empty() {
        for (i, &(id, parent)) in dir_ids.iter().enumerate() {
            let sibling = match id {
                0 => None,
                _ => dir_ids[i + 1..].iter().find(|d| d.1 == parent),
            };
            let child = dir_ids[1..].iter().find(|d| d.1 == id);
            let links = [
                sibling.map_or(u32::MAX, |d| d.0),
                child.map_or(u32::MAX, |d| d.0),
                next_file(0, id),
                u32::MAX,
            ];
            for (k, link) in links.into_iter().enumerate() {
                let at = id as usize + 4 + k * 4;
                dirs[at..at + 4].copy_from_slice(&link.to_le_bytes());
            }
        }
    }
    let data = (meta + meta_len).next_multiple_of(0x10).max(0x200);
    let mut romfs = vec![0u8; data];
    let fields: [(usize, u64); 4] = [
        (0x0, 0x50),
        (0x38, meta as u64),
        (0x40, meta_len as u64),
        (0x48, data as u64),
    ];
    for (at, value) in fields {
        romfs[at..at + 8].copy_from_slice(&value.to_le_bytes());
    }
    if !dirs.is_empty() {
        romfs[0x18..0x20].copy_from_slice(&0x60u64.to_le_bytes());
        romfs[0x20..0x28].copy_from_slice(&(dirs.len() as u64).to_le_bytes());
        romfs[0x60..meta].copy_from_slice(&dirs);
    }
    let mut starts = vec![];
    let (mut entry_at, mut offset) = (meta, 0usize);
    for (i, ((parent, name, bytes), len)) in leaves.iter().zip(&entries).enumerate() {
        let sibling = next_file(i + 1, *parent);
        let entry = &mut romfs[entry_at..entry_at + 0x20 + name.len()];
        entry[..4].copy_from_slice(&parent.to_le_bytes());
        entry[4..8].copy_from_slice(&sibling.to_le_bytes());
        entry[8..0x10].copy_from_slice(&(offset as u64).to_le_bytes());
        entry[0x10..0x18].copy_from_slice(&(bytes.len() as u64).to_le_bytes());
        entry[0x18..0x1C].copy_from_slice(&u32::MAX.to_le_bytes());
        entry[0x1C..0x20].copy_from_slice(&(name.len() as u32).to_le_bytes());
        entry[0x20..].copy_from_slice(name.as_bytes());
        entry_at += len;
        starts.push(data + offset);
        offset = (offset + bytes.len()).next_multiple_of(0x10);
    }
    for ((_, bytes), &start) in files.iter().zip(&starts) {
        romfs.resize(start, 0);
        romfs.extend_from_slice(bytes);
    }
    (romfs, starts)
}

/// An NSP of one program NCA, and where each of its files' bytes lie in it.
pub struct Program {
    pub img: Vec<u8>,
    /// Each ExeFS file's, then each RomFS file's `(start, len)`.
    pub files: Vec<(usize, usize)>,
}

/// An NSP of one program NCA, its ExeFS, a PFS0 behind a hash table,
/// holding `exefs`, and its RomFS, behind a level of IVFC hashes, `romfs`,
/// both sections encrypted under its key area's title key.
pub fn program_nsp(exefs: &[(&str, &[u8])], romfs: &[(&str, &[u8])]) -> Program {
    program(exefs, romfs, false)
}

/// A program with real PFS0 hashes and a padded IVFC data level. The
/// preceding IVFC level stays stored.
pub fn hashed_program_nsp(exefs: &[(&str, &[u8])], romfs: &[(&str, &[u8])]) -> Program {
    program(exefs, romfs, true)
}

fn program(exefs: &[(&str, &[u8])], romfs: &[(&str, &[u8])], hashed: bool) -> Program {
    fn table(data: &[u8], block: usize, pad: bool) -> Vec<u8> {
        let mut hashes = Vec::new();
        for bytes in data.chunks(block) {
            let mut input = bytes.to_vec();
            if pad {
                input.resize(block, 0);
            }
            hashes.extend_from_slice(&Sha256::digest(input));
        }
        hashes
    }
    let u32le = |value: usize| (value as u32).to_le_bytes().to_vec();
    let u64le = |value: usize| (value as u64).to_le_bytes().to_vec();
    let pfs = pfs0(exefs, true);
    let mut exefs_plain = if hashed {
        table(&pfs, 0x1000, false)
    } else {
        vec![0; 32]
    };
    let pfs_table = exefs_plain.len();
    let pfs_data = pfs_table.next_multiple_of(0x200);
    exefs_plain.resize(pfs_data, 0);
    exefs_plain.extend_from_slice(&pfs);
    exefs_plain.resize(exefs_plain.len().next_multiple_of(0x200), 0);
    let (rom, rom_starts) = romfs_of(romfs);
    let mut romfs_plain = if hashed {
        table(&rom, 0x4000, true)
    } else {
        vec![0; 32]
    };
    let rom_table = romfs_plain.len();
    let mut levels = vec![(0x2, vec![0, 3]), (0x8, b"IVFC".to_vec()), (0x18, u64le(0))];
    let level = if hashed {
        let mut upper = table(&romfs_plain, 0x4000, true);
        levels.extend([(0x20, u64le(upper.len())), (0x28, u32le(14))]);
        upper.resize(upper.len().next_multiple_of(0x200), 0);
        levels.push((0x30, u64le(upper.len())));
        upper.extend(romfs_plain);
        romfs_plain = upper;
        0x30
    } else {
        0x18
    };
    let rom_data = romfs_plain.len().next_multiple_of(0x200);
    romfs_plain.resize(rom_data, 0);
    levels.extend([
        (0x14, u32le(if hashed { 4 } else { 3 })),
        (level + 8, u64le(rom_table)),
        (level + 0x18, u64le(rom_data)),
        (level + 0x20, u64le(rom.len())),
    ]);
    if hashed {
        levels.extend([(level + 0x10, u32le(14)), (level + 0x28, u32le(14))]);
    }
    romfs_plain.extend_from_slice(&rom);
    romfs_plain.resize(romfs_plain.len().next_multiple_of(0x200), 0);
    let romfs_at = 0xC00 + exefs_plain.len();
    let nca = build_nca(
        &keys(),
        nca::CONTENT_PROGRAM,
        [0; 16],
        [0x77; 16],
        &[
            // PFS0, HierarchicalSha256: the hash table, then the PFS0
            section(
                0xC00,
                exefs_plain,
                3,
                vec![
                    (0x2, vec![1, 2]),
                    (0x28, u32le(if hashed { 0x1000 } else { 0 })),
                    (0x2C, u32le(2)),
                    (0x30, u64le(0)),
                    (0x38, u64le(pfs_table)),
                    (0x40, u64le(pfs_data)),
                    (0x48, u64le(pfs.len())),
                ],
            ),
            section(romfs_at as u64, romfs_plain, 3, levels),
        ],
    );
    let img = pfs0(&[("00112233445566778899aabbccddeeff.nca", &nca)], false);
    let nca_at = img.len() - nca.len();
    let exefs_files = pfs.len() - exefs.iter().map(|(_, bytes)| bytes.len()).sum::<usize>();
    let mut at = nca_at + 0xC00 + pfs_data + exefs_files;
    let mut files = vec![];
    for (_, bytes) in exefs {
        files.push((at, bytes.len()));
        at += bytes.len();
    }
    for ((_, bytes), start) in romfs.iter().zip(rom_starts) {
        files.push((nca_at + romfs_at + rom_data + start, bytes.len()));
    }
    Program { img, files }
}

/// One NCA section: plaintext at `offset`, CTR-encrypted for crypto type 3,
/// with bytes of its FS header patched.
struct Section {
    offset: u64,
    plain: Vec<u8>,
    crypto_type: u8,
    fs_header: Vec<(usize, Vec<u8>)>,
}

fn section(
    offset: u64,
    plain: Vec<u8>,
    crypto_type: u8,
    fs_header: Vec<(usize, Vec<u8>)>,
) -> Section {
    Section {
        offset,
        plain,
        crypto_type,
        fs_header,
    }
}

/// An NCA with master key 0: a rights-managed one (non-zero `rights_id`)
/// needs a ticket for `title_key`, others carry it in their key area.
fn build_nca(
    keys: &Keys,
    content_type: u8,
    rights_id: [u8; 16],
    title_key: [u8; 16],
    sections: &[Section],
) -> Vec<u8> {
    let mut header = vec![0u8; 0xC00];
    header[0x200..0x204].copy_from_slice(b"NCA3");
    header[0x205] = content_type;
    header[0x206] = 1;
    header[0x230..0x240].copy_from_slice(&rights_id);
    for slot in 0..4u8 {
        let plain = if slot == 2 {
            title_key
        } else {
            [0x30 + slot; 16]
        };
        let at = 0x300 + slot as usize * 0x10;
        header[at..at + 0x10].copy_from_slice(&keys.wrap_title_key(&plain, 0).unwrap());
    }
    for (i, s) in sections.iter().enumerate() {
        let table = 0x240 + i * 0x10;
        let end = s.offset + s.plain.len() as u64;
        header[table..table + 4].copy_from_slice(&((s.offset / 0x200) as u32).to_le_bytes());
        header[table + 4..table + 8].copy_from_slice(&((end / 0x200) as u32).to_le_bytes());
        let fs = nca::fs_header_offset(i);
        header[fs + 0x3] = 3;
        header[fs + 0x4] = s.crypto_type;
        header[fs + 0x140..fs + 0x148].copy_from_slice(&[0x10 + i as u8; 8]);
        for (at, bytes) in &s.fs_header {
            header[fs + at..fs + at + bytes.len()].copy_from_slice(bytes);
        }
    }
    let mut out = header.clone();
    for (i, s) in sections.iter().enumerate() {
        out.resize(s.offset as usize, 0);
        let mut data = s.plain.clone();
        if nca::is_ctr(s.crypto_type as i64) {
            ctr::keystream_xor(
                &title_key,
                &nca::section_counter(&header, i),
                s.offset,
                &mut data,
            );
        }
        out.extend_from_slice(&data);
    }
    let header_key = keys.header_key().unwrap();
    xtsn::crypt_with_32byte_key(&header_key, 0x200, 0, &mut out[..0xC00], false);
    out
}

/// A common ticket (RSA-2048) granting `title_key`, encrypted with titlekek 0.
fn build_ticket(keys: &Keys, rights_id: [u8; 16], title_key: [u8; 16]) -> Vec<u8> {
    let mut ticket = vec![0u8; 0x2C0];
    ticket[..4].copy_from_slice(&0x010004u32.to_le_bytes());
    let mut encrypted = title_key;
    ecb::encrypt_block(&keys.title_kek(0).unwrap(), &mut encrypted);
    ticket[0x180..0x190].copy_from_slice(&encrypted);
    ticket[0x2A0..0x2B0].copy_from_slice(&rights_id);
    ticket
}

/// A PFS0 of (name, bytes) pairs, its header padded to 0x20 as nxdumptool
/// pads it, or else ending on 0x10 but not 0x20.
fn pfs0(files: &[(&str, &[u8])], nxdumptool: bool) -> Vec<u8> {
    let names: Vec<&str> = files.iter().map(|(name, _)| *name).collect();
    let string_table_size = match nxdumptool {
        true => pfs0::padded_string_table_size(&names),
        false => {
            let fixed = 0x10 + files.len() * 0x18;
            let size = (fixed + names.iter().map(|name| name.len() + 1).sum::<usize>())
                .next_multiple_of(0x10)
                - fixed;
            match (fixed + size) % 0x20 {
                0 => size + 0x10,
                _ => size,
            }
        }
    };
    let mut at = (0x10 + files.len() * 0x18 + string_table_size) as u64;
    let mut laid = vec![];
    for (name, bytes) in files {
        laid.push((name.to_string(), at, bytes.len() as u64));
        at += bytes.len() as u64;
    }
    let mut out = pfs0::build_header(&laid, string_table_size);
    for (_, bytes) in files {
        out.extend_from_slice(bytes);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Walks a RomFS by its links from the root: every file's path.
    fn walk(romfs: &[u8]) -> Vec<String> {
        let u32_at = |at: usize| u32::from_le_bytes(romfs[at..at + 4].try_into().unwrap());
        let u64_at = |at: usize| u64::from_le_bytes(romfs[at..at + 8].try_into().unwrap()) as usize;
        let (dirs, files) = (u64_at(0x18), u64_at(0x38));
        let name = |at: usize, header: usize| {
            let len = u32_at(at + header - 4) as usize;
            String::from_utf8(romfs[at + header..at + header + len].to_vec()).unwrap()
        };
        let mut paths = vec![];
        let mut stack = vec![(0u32, String::new())];
        while let Some((dir, prefix)) = stack.pop() {
            let at = dirs + dir as usize;
            let mut file = u32_at(at + 12);
            while file != u32::MAX {
                let entry = files + file as usize;
                assert_eq!(u32_at(entry), dir);
                paths.push(format!("{prefix}{}", name(entry, 0x20)));
                file = u32_at(entry + 4);
            }
            let mut child = u32_at(at + 8);
            while child != u32::MAX {
                let entry = dirs + child as usize;
                assert_eq!(u32_at(entry), dir);
                stack.push((child, format!("{prefix}{}/", name(entry, 0x18))));
                child = u32_at(entry + 4);
            }
        }
        paths.sort();
        paths
    }

    #[test]
    fn nested_romfs_links_reach_every_file() {
        let files: [(&str, &[u8]); 5] = [
            ("audio/en/sound", b"words"),
            ("empty", b""),
            ("audio/fr/son", b"mots"),
            ("audio/en/voice", b"hi"),
            ("readme", b"r"),
        ];
        let mut expected: Vec<String> = files.iter().map(|(p, _)| p.to_string()).collect();
        expected.sort();
        assert_eq!(walk(&romfs_of(&files).0), expected);
    }
}
