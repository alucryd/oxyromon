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
    xci_partitions(&[], files, key_area)
}

fn xci_partitions(normal: &[(&str, &[u8])], files: &[(&str, &[u8])], key_area: bool) -> Vec<u8> {
    let secure = hfs0(files);
    let root = hfs0(&[
        ("update", &hfs0(&[])),
        ("normal", &hfs0(normal)),
        ("secure", &secure),
    ]);
    let mut out = vec![0u8; XCI_ROOT_OFFSET];
    out[0x100..0x104].copy_from_slice(b"HEAD");
    out[0x130..0x138].copy_from_slice(&(XCI_ROOT_OFFSET as u64).to_le_bytes());
    let header = 16 + 3 * 0x40 + word(&root, 8);
    out[0x138..0x140].copy_from_slice(&(header as u64).to_le_bytes());
    out[0x140..0x160].copy_from_slice(&Sha256::digest(&root[..header]));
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

/// Two identically named and sized NCAs with different contents, plus
/// a unique NCA and a non-NCA member named like a qualified directory.
pub fn repeated_nca_xci(key_area: bool) -> Vec<u8> {
    fn nca(main: &[u8]) -> Vec<u8> {
        let program = program_nsp(&[("main", main)], &[("sound", b"music")]);
        let start = 16 + 24 + word(&program.img, 8);
        program.img[start..].to_vec()
    }
    xci_partitions(
        &[("game.nca", &nca(b"normal"))],
        &[
            ("game.nca", &nca(b"secure")),
            ("other.nca", &nca(b"unique")),
            ("game.nca@1", &nca(b"decoy!")),
        ],
        key_area,
    )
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

fn word(bytes: &[u8], at: usize) -> usize {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}

fn wide(bytes: &[u8], at: usize) -> usize {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap()) as usize
}

fn padded(mut bytes: Vec<u8>, to: usize) -> Vec<u8> {
    bytes.resize(bytes.len().next_multiple_of(to), 0);
    bytes
}

/// A PFS0 behind its hash table, as an ExeFS or a CNMT is.
fn pfs_section(offset: u64, files: &[(&str, &[u8])], block: usize, align: usize) -> Section {
    let pfs = pfs0(files, true);
    let table: Vec<u8> = (pfs.chunks(block).flat_map(Sha256::digest)).collect();
    let (hash, len) = (Sha256::digest(&table).to_vec(), table.len());
    let mut plain = padded(table, align);
    let fields = [len, plain.len(), pfs.len()].map(|n| (n as u64).to_le_bytes().to_vec());
    let [table_len, data, data_len] = fields;
    plain.extend(pfs);
    let header = vec![
        (0x2, vec![1, 2]),
        (0x8, hash),
        (0x28, (block as u32).to_le_bytes().to_vec()),
        (0x2C, vec![2]),
        (0x38, table_len),
        (0x40, data),
        (0x48, data_len),
    ];
    section(offset, padded(plain, 0x200), 3, header)
}

/// A RomFS behind its IVFC's five levels of hashes.
fn romfs_section(offset: u64, romfs: Vec<u8>) -> Section {
    let mut levels = vec![romfs];
    while levels.len() < 6 {
        let blocks = padded(levels.last().unwrap().clone(), 0x4000);
        let hashes = blocks.chunks(0x4000).flat_map(Sha256::digest).collect();
        levels.push(padded(hashes, 0x4000));
    }
    let master = Sha256::digest(&levels[5]).to_vec();
    let mut header = vec![
        (0x2, vec![0, 3]),
        (0x8, b"IVFC".to_vec()),
        (0x14, vec![7]),
        (0xC8, master),
    ];
    let mut plain = Vec::new();
    for (i, level) in levels.iter().rev().enumerate() {
        header.push((0x18 + 24 * i, (plain.len() as u64).to_le_bytes().to_vec()));
        header.push((0x20 + 24 * i, (level.len() as u64).to_le_bytes().to_vec()));
        header.push((0x28 + 24 * i, vec![14]));
        plain.extend(level);
    }
    section(offset, padded(plain, 0x4000), 3, header)
}

/// A game as cards and stores have them: a program NCA, its logo first,
/// its RomFS then its ExeFS, and the CNMT listing it, every hash real. In an
/// NSP, the program is under a ticket, which comes last; else in an XCI.
pub fn game(exefs: &[(&str, &[u8])], romfs: &[(&str, &[u8])], card: bool) -> Vec<u8> {
    let keys = keys();
    let logo = section(0x4000, vec![0x10; 0x4000], 1, vec![(0x2, vec![1, 9])]);
    let rom = romfs_section(0x8000, romfs_of(romfs).0);
    let exe = pfs_section(0x8000 + rom.plain.len() as u64, exefs, 0x1000, 0x4000);
    let (rights, key) = (
        if card {
            [0; 16]
        } else {
            rights_id(0x0100_0000_0000_1000)
        },
        [0x77; 16],
    );
    let program = build_nca(&keys, nca::CONTENT_PROGRAM, rights, key, &[exe, rom, logo]);
    let hash = Sha256::digest(&program);
    let mut cnmt = vec![0u8; 0x30 + 0x38 + 0x20];
    cnmt[12] = APPLICATION;
    cnmt[14] = 0x10;
    cnmt[16] = 1;
    cnmt[0x30..0x50].copy_from_slice(&hash);
    cnmt[0x50..0x60].copy_from_slice(&hash[..16]);
    cnmt[0x60..0x66].copy_from_slice(&(program.len() as u64).to_le_bytes()[..6]);
    cnmt[0x66] = 1;
    let files: [(&str, &[u8]); 1] = [("Application_0100000000001000.cnmt", &cnmt)];
    let listed = pfs_section(0xC00, &files, 0x1000, 0x20);
    let meta = build_nca(&keys, nca::CONTENT_META, [0; 16], [0x42; 16], &[listed]);
    let names = [&hash[..16], &Sha256::digest(&meta)[..16]].map(hex);
    let (program_name, meta_name) = (
        format!("{}.nca", names[0]),
        format!("{}.cnmt.nca", names[1]),
    );
    let mut files: Vec<(&str, &[u8])> = vec![(&program_name, &program), (&meta_name, &meta)];
    if card {
        return xci(&files, true);
    }
    let ticket_name = format!("{}.tik", hex(&rights));
    let ticket = build_ticket(&keys, rights, key);
    files.push((&ticket_name, &ticket));
    pfs0(&files, false)
}

/// The decrypted files of the NSP or XCI `read` reads by offset and length,
/// each its SHA-256 by its path, every hash and name above them checked, and
/// each RomFS file looked up as the console does. NCAs the CNMT does not list
/// or `keys` do not open fail.
pub fn check_game(
    read: &mut dyn FnMut(usize, usize) -> Vec<u8>,
    keys: &Keys,
) -> std::collections::BTreeMap<String, [u8; 32]> {
    /// Each member's name, offset, and size, their hashes checked.
    fn members(
        read: &mut dyn FnMut(usize, usize) -> Vec<u8>,
        at: usize,
    ) -> Vec<(String, usize, usize)> {
        let head = read(at, 16);
        let hashed = &head[..4] == b"HFS0";
        assert!(hashed || &head[..4] == b"PFS0", "no container at {at:#x}");
        let width = if hashed { 0x40 } else { 0x18 };
        let (count, strings) = (word(&head, 4), word(&head, 8));
        let table = read(at + 16, count * width + strings);
        let data = at + 16 + table.len();
        let (entries, names) = table.split_at(count * width);
        let mut members = Vec::new();
        for entry in entries.chunks(width) {
            let name = &names[word(entry, 16)..];
            let name = &name[..name.iter().position(|&b| b == 0).unwrap()];
            let name = String::from_utf8(name.to_vec()).unwrap();
            let start = data + wide(entry, 0);
            if hashed {
                let covered = read(start, word(entry, 0x14));
                assert_eq!(Sha256::digest(covered)[..], entry[0x20..], "{name}");
            }
            members.push((name, start, wide(entry, 8)));
        }
        members
    }
    fn digest(read: &mut dyn FnMut(usize, usize) -> Vec<u8>, at: usize, len: usize) -> [u8; 32] {
        let mut hash = Sha256::new();
        for start in (0..len).step_by(1 << 20) {
            hash.update(read(at + start, (len - start).min(1 << 20)));
        }
        hash.finalize().into()
    }

    let card = [0, 0x1000]
        .into_iter()
        .find(|at| read(at + 0x100, 4) == b"HEAD");
    let archives = match card {
        None => members(read, 0),
        Some(card) => {
            let head = read(card, 0x200);
            let root = card + wide(&head, 0x130);
            let header = read(root, wide(&head, 0x138));
            assert_eq!(Sha256::digest(header)[..], head[0x140..0x160], "root");
            let partitions = members(read, root);
            let (_, at, len) = partitions.iter().find(|p| p.0 == "secure").unwrap();
            let members = members(read, *at);
            let end = members.iter().map(|m| m.1 + m.2).max().unwrap();
            assert!(end <= at + len, "secure partition too short");
            let valid = card + (word(&head, 0x118) + 1) * 0x200;
            assert_eq!(valid, end.next_multiple_of(0x200), "valid data");
            members
        }
    };
    let mut title_keys = std::collections::BTreeMap::new();
    for (name, at, len) in &archives {
        if name.ends_with(".tik") {
            let ticket = read(*at, *len);
            title_keys.insert(ticket[0x2A0..0x2B0].to_vec(), ticket[0x180..0x190].to_vec());
        }
    }
    let mut files = std::collections::BTreeMap::new();
    let (mut found, mut listed) = (std::collections::BTreeMap::new(), Vec::new());
    for (index, (name, nca_at, nca_len)) in archives.iter().enumerate() {
        if !name.ends_with(".nca") {
            continue;
        }
        let hash = digest(read, *nca_at, *nca_len);
        assert_eq!(name[..32], hex(&hash[..16]), "NCA's name");
        let mut header = read(*nca_at, 0xC00);
        nca::decrypt_header_bytes(&keys.header_key().unwrap(), &mut header);
        assert_eq!(wide(&header, 0x208), *nca_len, "NCA's size");
        if header[0x205] != nca::CONTENT_META {
            found.insert(hash.to_vec(), *nca_len);
        }
        let title_key = title_keys.get(&header[0x230..0x240]);
        let title_key = title_key.map(|key| <&[u8; 16]>::try_from(&key[..]).unwrap());
        let parsed = nca::NcaHeader::parse(&header, keys, title_key).unwrap();
        // Several NCAs may have files of the same names
        let own = match header[0x205] {
            nca::CONTENT_PROGRAM => String::new(),
            _ => format!("{index}:"),
        };
        let mut ends = 0xC00;
        let mut order: Vec<_> = parsed.section_tables.iter().enumerate().collect();
        order.sort_by_key(|(_, table)| table.offset);
        for (i, table) in order {
            if table.end_offset == 0 {
                continue;
            }
            assert!(table.offset >= ends, "sections overlap");
            ends = table.end_offset;
            let fs = &header[nca::fs_header_offset(i)..][..0x200];
            assert_eq!(Sha256::digest(fs)[..], header[0x280 + 0x20 * i..][..0x20]);
            if fs[4] != 3 {
                continue;
            }
            let counter = nca::section_counter(&header, i);
            let start = table.offset as usize;
            let mut plain = |at: usize, len: usize| {
                let mut bytes = read(nca_at + start + at, len);
                let at = (start + at) as u64;
                ctr::keystream_xor(&parsed.title_key_dec, &counter, at, &mut bytes);
                bytes
            };
            if fs[2] == 1 {
                let folder = match (header[0x205], i) {
                    (nca::CONTENT_PROGRAM, 0) => "exefs",
                    _ => "pfs0",
                };
                let hashes = plain(wide(fs, 0x30), wide(fs, 0x38));
                assert_eq!(Sha256::digest(&hashes)[..], fs[8..0x28], "PFS0 table");
                let (at, len, block) = (wide(fs, 0x40), wide(fs, 0x48), word(fs, 0x28));
                assert_eq!(hashes.len(), len.div_ceil(block) * 32);
                for (n, hash) in hashes.chunks(32).enumerate() {
                    let data = plain(at + n * block, block.min(len - n * block));
                    assert_eq!(Sha256::digest(data)[..], *hash, "PFS0 block {n}");
                }
                for (file, start, size) in members(&mut plain, at) {
                    assert!(start + size <= at + len, "{file} past its PFS0");
                    files.insert(
                        format!("{own}{folder}/{file}"),
                        digest(&mut plain, start, size),
                    );
                    if file.ends_with(".cnmt") {
                        let cnmt = plain(start, size);
                        let first = 0x20 + word(&cnmt, 0xC) / 0x10000;
                        let count = word(&cnmt, 0x10) % 0x10000;
                        for entry in cnmt[first..].chunks(0x38).take(count) {
                            assert_eq!(entry[..16], entry[0x20..0x30], "content id");
                            listed.push((entry[..32].to_vec(), wide(entry, 0x30) % (1 << 40)));
                        }
                    }
                }
                continue;
            }
            let level = |k: usize| (wide(fs, 0x18 + 24 * k), wide(fs, 0x20 + 24 * k));
            let top = plain(level(0).0, level(0).1);
            assert_eq!(Sha256::digest(top)[..], fs[0xC8..0xE8], "IVFC master hash");
            for k in 0..5 {
                let ((table, _), (at, len)) = (level(k), level(k + 1));
                let blocks = len.div_ceil(0x4000);
                let hashes = plain(table, blocks * 32);
                for (n, hash) in hashes.chunks(32).enumerate() {
                    let data = plain(at + n * 0x4000, (len - n * 0x4000).min(0x4000));
                    assert_eq!(
                        Sha256::digest(padded(data, 0x4000))[..],
                        *hash,
                        "level {k}, {n}"
                    );
                }
            }
            let (at, len) = level(5);
            let mut rom = |start: usize, size: usize| {
                assert!(start + size <= len, "past the RomFS");
                plain(at + start, size)
            };
            let head = rom(0, 0x50);
            let [dir_hash, dirs, file_hash, entries] =
                [8, 0x18, 0x28, 0x38].map(|field| rom(wide(&head, field), wide(&head, field + 8)));
            let name = |table: &[u8], at: usize, fixed: usize| {
                let name = &table[at + fixed..][..word(table, at + fixed - 4)];
                String::from_utf8(name.to_vec()).unwrap()
            };
            let none = u32::MAX as usize;
            // An entry's offset by its parent and name, through the buckets
            let look_up = |hashes: &[u8], table: &[u8], fixed: usize, parent: usize, text: &str| {
                let seed = parent as u32 ^ 123_456_789;
                let hash = text
                    .bytes()
                    .fold(seed, |h, b| h.rotate_right(5) ^ u32::from(b));
                let mut at = word(hashes, hash as usize % (hashes.len() / 4) * 4);
                while word(table, at) != parent || name(table, at, fixed) != text {
                    at = word(table, at + fixed - 8);
                }
                at
            };
            let mut stack = vec![(0, format!("{own}romfs/"))];
            let mut seen = 0;
            while let Some((dir, prefix)) = stack.pop() {
                let (mut child, mut file) = match dirs.is_empty() {
                    true => (none, 0),
                    false => (word(&dirs, dir + 8), word(&dirs, dir + 12)),
                };
                while child != none {
                    let text = name(&dirs, child, 0x18);
                    if !dir_hash.is_empty() {
                        assert_eq!(look_up(&dir_hash, &dirs, 0x18, dir, &text), child);
                    }
                    stack.push((child, format!("{prefix}{text}/")));
                    child = word(&dirs, child + 4);
                }
                while file != none {
                    let text = name(&entries, file, 0x20);
                    if !file_hash.is_empty() {
                        assert_eq!(look_up(&file_hash, &entries, 0x20, dir, &text), file);
                    }
                    let start = wide(&head, 0x48) + wide(&entries, file + 8);
                    let hash = digest(&mut rom, start, wide(&entries, file + 16));
                    assert!(files.insert(format!("{prefix}{text}"), hash).is_none());
                    seen += 0x20 + text.len().next_multiple_of(4);
                    file = word(&entries, file + 4);
                }
            }
            assert_eq!(seen, entries.len(), "files no folder has");
        }
    }
    for (hash, len) in listed {
        // A card leaves out what only the store has.
        if let Some(found) = found.remove(&hash) {
            assert_eq!(found, len, "size in the CNMT");
        }
    }
    assert!(found.is_empty(), "NCAs no CNMT lists");
    files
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
        let hash = Sha256::digest(&header[fs..fs + 0x200]);
        header[0x280 + 0x20 * i..][..0x20].copy_from_slice(&hash);
    }
    let size = (sections.iter())
        .map(|s| s.offset + s.plain.len() as u64)
        .max()
        .unwrap_or(0xC00);
    header[0x208..0x210].copy_from_slice(&size.to_le_bytes());
    let mut out = header.clone();
    let mut placed: Vec<_> = sections.iter().enumerate().collect();
    placed.sort_by_key(|(_, s)| s.offset);
    for (i, s) in placed {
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
