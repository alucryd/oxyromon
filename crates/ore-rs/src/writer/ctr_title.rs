// SPDX-License-Identifier: GPL-3.0-or-later
//! A 3DS eShop title written as an ORE, from its CDN folder: its TMD, a
//! file a content, as No-Intro's CDN DATs list them, and its ticket, which
//! no DAT lists. Its files go end to end in name order, as a Wii U title's
//! do; each content, an NCCH under the CDN's AES-128-CBC, is stored
//! decrypted with what encrypts it back, an `ncch` area: the title key's
//! chain, and inside it the NCCH's own AES-128-CTR regions, its ExHeader,
//! ExeFS and RomFS, each by its key. The keys come from the user, as
//! Azahar's `aes_keys.txt` holds them.

use std::collections::HashMap;
use std::path::Path;

use sha2::{Digest, Sha256};

use super::wiiu_disc::{Disc, REGION_WINDOW, layer};
use super::*;
use crate::crypto::cbc_decrypt;
use crate::format::{Layer, LayerMode, MEDIA_CDN_TITLE, Piece, Sidecar, Wiiu};
use crate::wiiu::nus::{self, Tmd};
use crate::wiiu_crypt::{Layers, block_iv};

/// A 3DS title ID's high half: its platform, 0x0004, then its kind.
const PLATFORM: u64 = 0x0004;

/// The 3DS keys an eShop title is decrypted with, as Azahar's
/// `aes_keys.txt` names them: the key scrambler's constant, the ticket
/// common keys' keyX and keyYs, and the keyXs an NCCH's regions are under,
/// and the seeds of the titles that take one, as `seed_<title ID>` lines.
pub struct CtrKeys {
    generator: u128,
    common_x: u128,
    common_y: [Option<u128>; 6],
    /// The NCCH keyXs by keyslot: 0x2C, then the secondary slots 0x25,
    /// 0x18 and 0x1B.
    ncch_x: HashMap<u8, u128>,
    /// The seeds by title ID, from a console's `seeddb.bin`.
    seeds: HashMap<u64, [u8; 16]>,
}

// Keys are never printed, in an `Options` logged or anywhere else
impl std::fmt::Debug for CtrKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CtrKeys(..)")
    }
}

impl CtrKeys {
    /// The keys of a text file of `name=hex` lines, as Azahar's
    /// `aes_keys.txt`.
    pub fn load(path: &Path) -> Result<Self> {
        Self::parse(&std::fs::read_to_string(path)?)
    }

    /// The keys of `name=hex` lines: the generator constant and the common
    /// keyX are needed, the rest taken when there; other lines are ignored.
    pub fn parse(text: &str) -> Result<Self> {
        let found: HashMap<&str, &str> = text
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(name, value)| (name.trim(), value.trim()))
            .collect();
        let key = |name: &str| -> Result<Option<u128>> {
            found
                .get(name)
                .map(|value| {
                    hex::decode(value)
                        .ok()
                        .and_then(|bytes| <[u8; 16]>::try_from(bytes).ok())
                        .map(u128::from_be_bytes)
                        .ok_or_else(|| Error::Corrupt(format!("{name} is not 16 bytes of hex")))
                })
                .transpose()
        };
        let needed = |name: &str| key(name)?.ok_or_else(|| Error::MissingKey(name.into()));
        let mut common_y = [None; 6];
        for (i, y) in common_y.iter_mut().enumerate() {
            *y = key(&format!("common{i}"))?;
        }
        let mut ncch_x = HashMap::new();
        for slot in [0x2C, 0x25, 0x18, 0x1B] {
            if let Some(x) = key(&format!("slot0x{slot:02X}KeyX"))? {
                ncch_x.insert(slot, x);
            }
        }
        // In file order, a later spelling of a title ID replacing an
        // earlier one; a malformed seed loses its own title only
        let seeds = text
            .lines()
            .filter_map(|line| {
                let (name, value) = line.split_once('=')?;
                let id = name.trim().strip_prefix("seed_")?;
                let title_id = u64::from_str_radix(id, 16).ok()?;
                let seed = <[u8; 16]>::try_from(hex::decode(value.trim()).ok()?).ok()?;
                Some((title_id, seed))
            })
            .collect();
        Ok(Self {
            generator: needed("generatorConstant")?,
            common_x: needed("slot0x3DKeyX")?,
            common_y,
            ncch_x,
            seeds,
        })
    }

    /// The normal key the console's scrambler makes of `x` and `y`.
    fn scramble(&self, x: u128, y: u128) -> Key {
        (x.rotate_left(2) ^ y)
            .wrapping_add(self.generator)
            .rotate_left(87)
            .to_be_bytes()
    }

    /// The title key a ticket wraps, `encrypted`, under common key `index`.
    fn title_key(&self, title_id: u64, index: u8, encrypted: &[u8; 16]) -> Option<Key> {
        let common = self.scramble(self.common_x, (*self.common_y.get(index as usize)?)?);
        let mut iv = [0; 16];
        iv[..8].copy_from_slice(&title_id.to_be_bytes());
        let mut key = *encrypted;
        cbc_decrypt(&common, &iv, &mut key);
        Some(key)
    }

    /// An NCCH region's key: keyslot `slot`'s keyX and the NCCH's keyY.
    fn ncch_key(&self, slot: u8, y: u128) -> Option<Key> {
        Some(self.scramble(*self.ncch_x.get(&slot)?, y))
    }
}

/// Whether `input` is a 3DS title's CDN folder: a TMD of a 3DS title ID.
pub fn is_ctr_title_folder(input: &Path) -> bool {
    input.is_dir()
        && nus::tmd_path(input)
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|tmd| nus::parse_tmd(&tmd).ok())
            .is_some_and(|tmd| tmd.title_id >> 48 == PLATFORM)
}

/// The ticket's title ID, the title key it wraps, and the common key's
/// index, at their places in a ticket signed with RSA-2048.
fn parse_ticket(ticket: &[u8]) -> Result<(u64, [u8; 16], u8)> {
    if ticket.len() < 0x1F2 {
        return Err(Error::Corrupt("the ticket is cut short".into()));
    }
    let title_id = u64::from_be_bytes(ticket[0x1DC..0x1E4].try_into().unwrap());
    Ok((
        title_id,
        ticket[0x1BF..0x1CF].try_into().unwrap(),
        ticket[0x1F1],
    ))
}

/// The CTR counter of an NCCH region of `kind`, 1 ExHeader, 2 ExeFS, 3
/// RomFS, starting `at` bytes in: for versions 0 and 2 the partition ID, big
/// endian, the kind, zeros; for version 1 the partition ID, little endian,
/// zeros, and `at`, big endian, as ctrtool has it.
fn counter(version: u16, partition: u64, kind: u8, at: u64) -> u128 {
    match version {
        1 => (partition.swap_bytes() as u128) << 64 | at as u128,
        _ => (partition as u128) << 64 | (kind as u128) << 56,
    }
}

/// What an NCCH's header holds at 0x114 to tell its seed: the first 4 bytes
/// of SHA-256(seed ‖ program ID, little endian).
fn seed_check(seed: &[u8; 16], program_id: u64) -> [u8; 4] {
    let digest = Sha256::new()
        .chain_update(seed)
        .chain_update(program_id.to_le_bytes())
        .finalize();
    digest[..4].try_into().unwrap()
}

/// The secondary keyY a seed makes of the header's keyY `y`: the first 16
/// bytes of SHA-256(keyY ‖ seed).
fn seeded_y(y: &[u8; 16], seed: &[u8; 16]) -> u128 {
    let digest = Sha256::new().chain_update(y).chain_update(seed).finalize();
    u128::from_be_bytes(digest[..16].try_into().unwrap())
}

/// One CTR piece of an NCCH, `start..end` in it, under `key`, its region
/// starting at `base` with counter `counter`.
fn piece(start: u64, end: u64, key: &Key, base: u64, counter: u128) -> Piece {
    Piece {
        offset: start,
        len: end - start,
        layer: Layer {
            iv: Some(
                counter
                    .wrapping_add((start / 16 - base / 16) as u128)
                    .to_be_bytes()
                    .to_vec(),
            ),
            ivs: Vec::new(),
            key: key.to_vec(),
            mode: LayerMode::Ctr,
            index: 0,
        },
    }
}

/// A content's plaintext under `outer` and `pieces`, from `at`, `len` bytes:
/// for reading the NCCH's own headers and checking its hashes.
fn plain(
    read: &dyn Fn(u64, &mut [u8]) -> Result<()>,
    size: u64,
    layers: &Layers,
    at: u64,
    len: u64,
) -> Result<Vec<u8>> {
    let span = layers.span(size, at, at + len);
    let mut buf = vec![0; (span.hi - span.lo) as usize];
    read(span.lo, &mut buf)?;
    let mut before = [0; 16];
    if span.lo > 0 {
        read(span.lo - 16, &mut before)?;
    }
    layers.decrypt(&span, &before, &mut buf);
    let from = (at - span.lo) as usize;
    Ok(buf[from..from + len as usize].to_vec())
}

/// A superblock can span the whole region. Bound each plaintext read
/// independently of the hash length in the header.
fn hash_region(
    read: &dyn Fn(u64, &mut [u8]) -> Result<()>,
    size: u64,
    layers: &Layers,
    mut at: u64,
    len: u64,
) -> Result<[u8; 32]> {
    let end = at + len;
    let mut hash = Sha256::new();
    while at < end {
        let n = (end - at).min(REGION_WINDOW);
        hash.update(plain(read, size, layers, at, n)?);
        at += n;
    }
    Ok(hash.finalize().into())
}

/// The CTR pieces of the NCCH a content or a card's partition holds, `read`
/// reading its bytes, `outer` a content's CDN chain: `None` when it is no
/// NCCH, is stored plain already, or needs a seed, a system fixed key or a
/// key `keys` lack, or its hashes do not check out under them, its NCCH layer
/// then kept as it is.
fn ncch_pieces(
    read: &dyn Fn(u64, &mut [u8]) -> Result<()>,
    size: u64,
    outer: Option<&Layer>,
    keys: &CtrKeys,
) -> Result<Option<Vec<Piece>>> {
    let mut ncch = Wiiu {
        outer: outer.cloned(),
        pieces: Vec::new(),
    };
    if size < 0x200 {
        return Ok(None);
    }
    let header = plain(read, size, &Layers::ncch(&ncch, size)?, 0, 0x200)?;
    let u32_at = |at: usize| u32::from_le_bytes(header[at..at + 4].try_into().unwrap()) as u64;
    let flags = &header[0x188..0x190];
    let version = u16::from_le_bytes([header[0x112], header[0x113]]);
    let program_id = u64::from_le_bytes(header[0x118..0x120].try_into().unwrap());
    let fixed = flags[7] & 0x01 != 0;
    // shortcut: a system title's fixed key is not public, so it stays
    // encrypted; add it if it ever turns up in a user's aes_keys.txt
    if &header[0x100..0x104] != b"NCCH"
        || flags[7] & 0x04 != 0
        || version > 2
        || (fixed && program_id & 0x10 << 32 != 0)
    {
        return Ok(None);
    }
    let y = u128::from_be_bytes(header[..16].try_into().unwrap());
    let (primary, secondary) = match fixed {
        // an application's fixed key is zeros, for both regions
        true => ([0; 16], [0; 16]),
        false => {
            let slot = match flags[3] {
                0x00 => 0x2C,
                0x01 => 0x25,
                0x0A => 0x18,
                0x0B => 0x1B,
                _ => return Ok(None),
            };
            // A seed changes the secondary keyY, and its hash in the header
            // tells the right one
            let secondary_y = match flags[7] & 0x20 != 0 {
                true => {
                    let Some(seed) = keys.seeds.get(&program_id) else {
                        return Ok(None);
                    };
                    if seed_check(seed, program_id) != header[0x114..0x118] {
                        return Ok(None);
                    }
                    seeded_y(header[..16].try_into().unwrap(), seed)
                }
                false => y,
            };
            let (Some(primary), Some(secondary)) =
                (keys.ncch_key(0x2C, y), keys.ncch_key(slot, secondary_y))
            else {
                return Ok(None);
            };
            (primary, secondary)
        }
    };
    let partition = u64::from_le_bytes(header[0x108..0x110].try_into().unwrap());
    let unit = 0x200u64 << flags[6].min(20);
    let region = |at: usize| {
        (
            u32_at(at) * unit,
            u32_at(at + 4) * unit,
            u32_at(at + 8) * unit,
        )
    };
    let (exefs, exefs_len, exefs_hashed) = region(0x1A0);
    let (romfs, romfs_len, romfs_hashed) = region(0x1B0);
    if exefs_hashed > exefs_len || romfs_hashed > romfs_len {
        return Ok(None);
    }
    let mut pieces = Vec::new();
    let mut keyed_files = Vec::new();
    if u32_at(0x180) != 0 {
        pieces.push(piece(
            0x200,
            0xA00,
            &primary,
            0x200,
            counter(version, partition, 1, 0x200),
        ));
    }
    if exefs_len != 0 {
        if exefs + 0x200 > size {
            return Ok(None);
        }
        let exefs_counter = counter(version, partition, 2, exefs);
        // The ExeFS is under the primary key, but for each file other than
        // its icon and banner, which is under the secondary key, exactly
        // its bytes, so a piece may end and the next start mid-block
        ncch.pieces = vec![piece(exefs, exefs + 0x200, &primary, exefs, exefs_counter)];
        let table = plain(read, size, &Layers::ncch(&ncch, size)?, exefs, 0x200)?;
        // each keyed file with its hash, at the table's end, last file first
        let mut files: Vec<(u64, u64, [u8; 32])> = (0..10)
            .filter_map(|i| {
                let entry = &table[i * 16..(i + 1) * 16];
                let name = &entry[..8];
                let offset = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as u64;
                let len = u32::from_le_bytes(entry[12..16].try_into().unwrap()) as u64;
                let keyed = !name.starts_with(b"icon\0") && !name.starts_with(b"banner\0");
                (len > 0 && keyed && secondary != primary).then(|| {
                    let hash = table[0x200 - 32 * (i + 1)..0x200 - 32 * i]
                        .try_into()
                        .unwrap();
                    (exefs + 0x200 + offset, exefs + 0x200 + offset + len, hash)
                })
            })
            .collect();
        files.sort();
        let mut at = exefs;
        for &(start, end, _) in &files {
            if start < at || end > exefs + exefs_len {
                return Ok(None);
            }
            if start > at {
                pieces.push(piece(at, start, &primary, exefs, exefs_counter));
            }
            pieces.push(piece(start, end, &secondary, exefs, exefs_counter));
            at = end;
        }
        keyed_files = files;
        if at < exefs + exefs_len {
            pieces.push(piece(at, exefs + exefs_len, &primary, exefs, exefs_counter));
        }
    }
    if romfs_len != 0 {
        pieces.push(piece(
            romfs,
            romfs + romfs_len,
            &secondary,
            romfs,
            counter(version, partition, 3, romfs),
        ));
    }
    ncch.pieces = pieces;
    let Ok(layers) = Layers::ncch(&ncch, size) else {
        return Ok(None);
    };
    // The NCCH's hashes: its ExHeader's, and its ExeFS's and RomFS's
    // superblocks', which only the right keys give back, then each ExeFS
    // file under the secondary key's, from the table the superblock's
    // vouches for: without a RomFS, nothing else checks that key
    let hash = |at: usize| <[u8; 32]>::try_from(&header[at..at + 32]).unwrap();
    let mut checks = Vec::new();
    if u32_at(0x180) != 0 {
        checks.push((0x200, 0x400, hash(0x160)));
    }
    if exefs_len != 0 {
        checks.push((exefs, exefs_hashed, hash(0x1C0)));
    }
    if romfs_len != 0 {
        checks.push((romfs, romfs_hashed, hash(0x1E0)));
    }
    checks.extend(
        keyed_files
            .into_iter()
            .map(|(start, end, hash)| (start, end - start, hash)),
    );
    for (at, len, hash) in checks {
        if len == 0 || at + len > size {
            return Ok(None);
        }
        let digest = hash_region(read, size, &layers, at, len)?;
        if digest.as_slice() != hash {
            return Ok(None);
        }
    }
    Ok(Some(ncch.pieces))
}

/// The layers of a 3DS card's encrypted NCCH partition, `len` bytes of
/// `iso` at `start`, an `ncch` area's without a CDN chain: none when it is
/// plaintext, or `keys` lack its keys or its hashes do not check out.
pub(super) fn card_partition(
    iso: &mut dyn Source,
    start: u64,
    len: u64,
    keys: &CtrKeys,
) -> Result<Option<Wiiu>> {
    let iso = std::cell::RefCell::new(iso);
    let read = |at: u64, buf: &mut [u8]| iso.borrow_mut().read_at(start + at, buf);
    Ok(ncch_pieces(&read, len, None, keys)?
        .filter(|pieces| !pieces.is_empty())
        .map(|pieces| Wiiu {
            outer: None,
            pieces,
        }))
}

/// Write the 3DS title in the CDN folder `input`, decrypted with `keys`,
/// to `part`: its files end to end in name order, each content stored
/// decrypted by its title key and its NCCH's keys if the folder holds its
/// ticket and the keys open it, as it is otherwise; the ticket kept beside
/// them, which no DAT lists.
pub(super) fn encode_title(
    input: &Path,
    part: &Path,
    options: &Options,
    store: Option<&mut StoreWriter>,
    progress: &mut dyn FnMut(u64),
) -> Result<Stats> {
    let tmd_path = nus::tmd_path(input)
        .ok_or_else(|| Error::Unsupported("a folder holding no 3DS title".into()))?;
    let tmd: Tmd = nus::parse_tmd(&std::fs::read(&tmd_path)?)?;
    let ticket = match nus::ticket_path(input) {
        Some(path) => Some(Sidecar {
            name: file_name(&path),
            bytes: std::fs::read(&path)?,
        }),
        None => None,
    };
    // Its files, the ticket aside, in name order
    let mut names = Vec::new();
    let mut seen = std::collections::HashSet::new();
    if let Some(ticket) = &ticket {
        seen.insert(ticket.name.to_lowercase());
    }
    for entry in std::fs::read_dir(input)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_file() && ticket.as_ref().is_none_or(|t| t.name != name) {
            let restored = options
                .ctr_names
                .as_ref()
                .and_then(|names| names.get(&name))
                .unwrap_or(&name);
            if !crate::file_index::component(restored) || !seen.insert(restored.to_lowercase()) {
                return Err(Error::Unsupported(format!(
                    "invalid or duplicate title filename: {restored}"
                )));
            }
            names.push((restored.clone(), name));
        }
    }
    names.sort();
    // A content's file, as No-Intro names it, or as downloaders do
    let content = |name: &str| {
        let name = name.to_lowercase();
        tmd.contents
            .iter()
            .find(|c| name == format!("{:08x}", c.id) || name == format!("{:08x}.app", c.id))
    };
    let mut files = Vec::with_capacity(names.len());
    let mut size = 0;
    for (_, name) in &names {
        let file = File::open(input.join(name))?;
        let len = file.metadata()?.len();
        if len == 0 {
            return Err(Error::Unsupported(format!("an empty file: {name}")));
        }
        files.push((size, len, file));
        size += len;
    }
    // A file's bytes at a logical offset: reads stay within one
    let read = |at: u64, buf: &mut [u8]| -> Result<()> {
        let (start, len, file) = files
            .iter()
            .find(|(start, len, _)| (*start..start + len).contains(&at))
            .ok_or_else(|| Error::Corrupt("a read past the title".into()))?;
        if at + buf.len() as u64 > start + len {
            return Err(Error::Corrupt("a read across a title's files".into()));
        }
        Ok(io::read_exact_at(file, buf, at - start)?)
    };
    // Its title key, from its ticket, if the keys open it: the first
    // content then starts with an NCCH's magic
    let title_key = match (&ticket, &options.ctr_keys) {
        (Some(ticket), Some(keys)) => {
            let (title_id, encrypted, index) = parse_ticket(&ticket.bytes)?;
            if title_id != tmd.title_id {
                return Err(Error::Corrupt(format!(
                    "the ticket is for {title_id:016x}, the TMD for {:016x}",
                    tmd.title_id
                )));
            }
            keys.title_key(title_id, index, &encrypted).filter(|key| {
                names
                    .iter()
                    .zip(&files)
                    .any(|((_, name), (start, len, _))| {
                        let Some(c) = content(name).filter(|c| c.flags & 1 != 0 && *len >= 0x110)
                        else {
                            return false;
                        };
                        let mut header = [0; 0x110];
                        read(*start, &mut header).is_ok() && {
                            cbc_decrypt(key, &block_iv(c.index, 0), &mut header);
                            &header[0x100..0x104] == b"NCCH"
                        }
                    })
            })
        }
        _ => None,
    };

    let mut encoder = Encoder::new(part, options, store)?;
    encoder.set_codec(options.codec)?;
    let mut disc = Disc {
        read: &read,
        encoder,
        hashes: Hashes::default(),
        file: Hashes::default(),
        areas: Vec::new(),
        progress,
        decrypted: 0,
        repeated: 0,
    };
    let mut identity = Vec::new();
    for ((name, source), (start, len, _)) in names.iter().zip(&files) {
        let (start, len) = (*start, *len);
        let first = disc.areas.len();
        match (content(source), &title_key, &options.ctr_keys) {
            // An encrypted content, its whole file
            (Some(content), Some(key), Some(keys))
                if content.flags & 1 != 0 && len == content.size.next_multiple_of(16) =>
            {
                let content_read = |at: u64, buf: &mut [u8]| read(start + at, buf);
                let outer = layer(LayerMode::Chain, key, content.index, len, &mut |at, iv| {
                    content_read(at, iv)
                })?;
                let pieces =
                    ncch_pieces(&content_read, len, Some(&outer), keys)?.unwrap_or_default();
                disc.layered(
                    AreaKind::Ncch,
                    start,
                    len,
                    Wiiu {
                        outer: Some(outer),
                        pieces,
                    },
                )?;
            }
            _ => disc.raw(start, len)?,
        }
        for area in &mut disc.areas[first..] {
            area.file = Some(name.clone());
        }
        let Hashes {
            crc32, md5, sha1, ..
        } = std::mem::take(&mut disc.file);
        identity.extend(file_identity(name, crc32, md5, sha1));
    }
    let mut input_size = size;
    if let Some(ticket) = &ticket {
        let ticket_size = ticket.bytes.len() as u64;
        input_size += ticket_size;
        (disc.progress)(ticket_size);
        let mut hashes = Hashes::default();
        hashes.update(&ticket.bytes);
        let Hashes {
            crc32, md5, sha1, ..
        } = hashes;
        identity.extend(file_identity(&ticket.name, crc32, md5, sha1));
    }

    let Disc {
        encoder,
        hashes,
        areas,
        decrypted,
        ..
    } = disc;
    let logical_hash: [u8; 32] = hashes.blake3.finalize().into();
    identity.insert(
        0,
        Identity {
            algo: "blake3-256".into(),
            view: "logical".into(),
            value: logical_hash.to_vec(),
        },
    );
    let meta = Meta {
        media: Media {
            cue: None,
            sbi: None,
            ticket,
            size,
            areas,
            class: MEDIA_CDN_TITLE,
            platform: "3ds".into(),
        },
        store: None,
        ledger: vec![
            step("ctr-decrypt", Some(decrypted)),
            step("zero", Some(encoder.zeros)),
            step("mincdc-dedup", Some(encoder.deduped)),
        ],
        identity,
        provenance: placeholder_provenance(options.codec),
    };
    Ok(Stats {
        input_size,
        output_size: encoder.finish(meta, options, logical_hash)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    // Known answers, independent of test-support's encryptor: the counters
    // as 3dbrew lays them out, byte by byte, and the seed's hashes from
    // Python's hashlib over the same inputs
    #[test]
    fn ncch_counters_follow_their_version() {
        let partition = 0x0004_0000_0012_3400;
        assert_eq!(
            counter(2, partition, 2, 0x5000).to_be_bytes(),
            [0, 4, 0, 0, 0, 0x12, 0x34, 0, 2, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            counter(0, partition, 3, 0x5000).to_be_bytes(),
            [0, 4, 0, 0, 0, 0x12, 0x34, 0, 3, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            counter(1, partition, 2, 0x5000).to_be_bytes(),
            [0, 0x34, 0x12, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 0x50, 0]
        );
        assert_eq!(
            counter(1, partition, 1, 0x200).to_be_bytes(),
            [0, 0x34, 0x12, 0, 0, 0, 4, 0, 0, 0, 0, 0, 0, 0, 2, 0]
        );
    }

    #[test]
    fn a_seed_is_checked_and_makes_the_secondary_key_y() {
        let seed: [u8; 16] = std::array::from_fn(|i| i as u8);
        let y: [u8; 16] = std::array::from_fn(|i| 0x10 + i as u8);
        // hashlib.sha256(seed + struct.pack("<Q", program_id)).digest()[:4]
        assert_eq!(
            seed_check(&seed, 0x0004_0000_0012_3400),
            [0x95, 0x92, 0x9c, 0x24]
        );
        // hashlib.sha256(y + seed).digest()[:16]
        assert_eq!(seeded_y(&y, &seed), 0xca3ef70dce268f98be9ee506f6855b10);
    }

    #[test]
    fn seeds_parse_in_file_order_a_bad_one_skipped() {
        let keys = CtrKeys::parse(&format!(
            "generatorConstant={0}\nslot0x3DKeyX={0}\n\
             seed_0004000000abcdef={1}\nseed_0004000000ABCDEF={2}\n\
             seed_0004000000123400=AB\n",
            "00".repeat(16),
            "11".repeat(16),
            "22".repeat(16),
        ))
        .unwrap();
        assert_eq!(keys.seeds.get(&0x0004_0000_00AB_CDEF), Some(&[0x22; 16]));
        assert!(!keys.seeds.contains_key(&0x0004_0000_0012_3400));
    }

    #[test]
    fn large_hash_ranges_are_read_in_windows() {
        let size = 2 * REGION_WINDOW + 0x400;
        let layers = Layers::ncch(
            &Wiiu {
                outer: None,
                pieces: vec![],
            },
            size,
        )
        .unwrap();
        let data: Vec<_> = (0..size).map(|i| (i % 251) as u8).collect();
        let read = |at: u64, buf: &mut [u8]| {
            assert!(buf.len() <= REGION_WINDOW as usize);
            let start = at as usize;
            buf.copy_from_slice(&data[start..start + buf.len()]);
            Ok(())
        };
        let digest = hash_region(&read, size, &layers, 0x200, size - 0x200).unwrap();
        assert_eq!(digest.as_slice(), Sha256::digest(&data[0x200..]).as_slice());
    }

    /// The scrambler and a ticket's title key against values from a
    /// separate implementation, under the test keys, which a real title
    /// checked: every TMD and NCCH hash of eleven retail CIAs matched.
    #[test]
    fn keys_scramble_and_unwrap_as_the_console_does() {
        let keys = CtrKeys::parse(test_support::ctr_title::KEYS).unwrap();
        let y = u128::from_be_bytes(core::array::from_fn(|i| i as u8));
        assert_eq!(
            hex::encode(keys.ncch_key(0x2C, y).unwrap()),
            "4c0d081aa4e855ce2f3d59dd5fdd7fa6"
        );
        let wrapped = core::array::from_fn(|i| i as u8);
        assert_eq!(
            hex::encode(keys.title_key(0x0004_0000_0012_3400, 0, &wrapped).unwrap()),
            "34ed97d66378c4a1034d58a702c51d91"
        );
        // A keyslot or common key the file lacks gives none
        assert!(keys.ncch_key(0x18, y).is_none());
        assert!(keys.title_key(0x0004_0000_0012_3400, 1, &wrapped).is_none());
        assert!(matches!(
            CtrKeys::parse("slot0x3DKeyX=00000000000000000000000000000000"),
            Err(Error::MissingKey(_))
        ));
    }
}
