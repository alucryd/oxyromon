// SPDX-License-Identifier: GPL-3.0-or-later
//! A Nintendo Switch game card's XCI or eShop title's NSP written as an ORE
//! (design 14): the dump bit for bit, each NCA's AES-CTR sections stored
//! decrypted, so that what lies under the encryption compresses and dedups,
//! and encrypted back on read under the title key their areas carry. NCA
//! headers use the user's 32-byte XTS key. Containers, tickets and what
//! the writer does not recognise stay raw. A card's padding becomes runs.
//! Without a working header key the whole NCA stays raw. A wrong section
//! key still gives the original bytes back when the reader reverses CTR.
//!
//! A decrypted section is cut by its file system, an ExeFS's or a logo's
//! PFS0 or a RomFS. File boundaries restart chunking at the exact byte
//! while the section's counter continues, so a file chunks as it
//! does in the game's other copies. An update's patched RomFS, which only
//! reads over its base game's, is cut no further.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};

use super::ctr_card::{MAX_META, le32, le64};
use super::*;
use crate::ps3::pkg::Crypt;
use crate::switch::error::Error as SwitchError;
use crate::switch::keys::Keys;
use crate::switch::nca::{self, HEADER_ENCRYPTED_SIZE, NcaHeader};
use crate::switch::pfs0::{Pfs0Entry, Pfs0Reader};
use crate::switch::{ticket, xci};

/// The user's Switch keys: `prod.keys`, and the title keys of `title.keys`
/// for an NSP whose tickets are missing.
#[derive(Clone)]
pub struct SwitchKeys(Keys);

impl SwitchKeys {
    /// Keys from a `prod.keys`, its known keys checked against their CRCs.
    pub fn load(path: &Path) -> Result<Self> {
        Ok(Self(Keys::load(path, true)?))
    }

    /// Keys from the text of a `prod.keys`; `verify` checks the known ones
    /// against their CRCs, which made-up keys fail.
    pub fn parse(text: &str, verify: bool) -> Result<Self> {
        Ok(Self(Keys::from_str(text, verify)?))
    }

    /// Add the title keys of a `title.keys`, rights ID = key, read from
    /// `path`, which may be the `prod.keys` file holding both.
    pub fn load_title_keys(&mut self, path: &Path) -> Result<()> {
        Ok(self.0.load_title_keys(path)?)
    }
}

// Keys are never printed, in an `Options` logged or anywhere else
impl std::fmt::Debug for SwitchKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SwitchKeys(..)")
    }
}

impl From<SwitchError> for Error {
    fn from(error: SwitchError) -> Self {
        match error {
            SwitchError::Io(error) => Error::Io(error),
            SwitchError::BadMagic { expected, found } => Error::BadMagic { expected, found },
            SwitchError::Unsupported(message) => Error::Unsupported(message),
            SwitchError::MissingKey(message) => Error::MissingKey(message),
            SwitchError::InvalidKey(message) => {
                Error::MissingKey(format!("invalid key: {message}"))
            }
            other => Error::Corrupt(other.to_string()),
        }
    }
}

/// What a Switch dump is.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Dump {
    /// A game card's XCI, with its key area in front or without.
    Card,
    /// An eShop title's NSP.
    Title,
}

/// What `input` is, if it is a Switch dump: a card by its header's magic,
/// an NSP by its PFS0's and its extension, a PFS0 being a generic container.
pub(super) fn dump(input: &Path) -> Option<Dump> {
    let mut head = Vec::new();
    File::open(input)
        .ok()?
        .take(xci::KEY_AREA_SIZE + 0x104)
        .read_to_end(&mut head)
        .ok()?;
    if xci::is_xci(&head) {
        Some(Dump::Card)
    } else if head.starts_with(b"PFS0")
        && input
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("nsp"))
    {
        Some(Dump::Title)
    } else {
        None
    }
}

#[derive(Clone, Copy)]
enum Transform {
    Header([u8; 32]),
    Ctr([u8; 16], [u8; 16]),
    Hash([u8; 16], [u8; 16], HashSource),
}

type Section = (u64, u64, Transform);

/// An NCA within the dump, read as a file of its own.
struct Member<'a> {
    file: &'a File,
    offset: u64,
    len: u64,
    at: u64,
}

impl Read for Member<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let n = (self.len.saturating_sub(self.at)).min(buf.len() as u64) as usize;
        let n = io::read_at(self.file, &mut buf[..n], self.offset + self.at)?;
        self.at += n as u64;
        Ok(n)
    }
}

impl Seek for Member<'_> {
    fn seek(&mut self, from: SeekFrom) -> std::io::Result<u64> {
        let at = match from {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::End(delta) => self.len.checked_add_signed(delta),
            SeekFrom::Current(delta) => self.at.checked_add_signed(delta),
        };
        self.at = at.ok_or_else(|| std::io::Error::from(std::io::ErrorKind::InvalidInput))?;
        Ok(self.at)
    }
}

/// An NCA section read decrypted: `len` bytes of the dump at `start`, under
/// `crypt`.
struct Plain<'a> {
    root: String,
    file: &'a File,
    start: u64,
    len: u64,
    crypt: Crypt,
}

// A sequential reader reaches the table before the data it hashes. When
// the data exceeds the default cache, regenerating the table can force a
// second decode of the entire section. At 16 KiB per digest the table
// costs about 0.2% of the data. Keep it as ordinary CTR in stream mode.
fn store_hash_table(profile: Profile, len: u64, block: u64) -> bool {
    profile == Profile::Stream && len > crate::pack::DEFAULT_CACHE_BYTES as u64 && block >= 16 << 10
}

impl Plain<'_> {
    /// `len` bytes at `at`, none when they lie past the section's end.
    fn read(&self, at: u64, len: u64) -> Option<Vec<u8>> {
        if at.checked_add(len).is_none_or(|end| end > self.len) {
            return None;
        }
        let mut buf = vec![0; len as usize];
        io::read_exact_at(self.file, &mut buf, self.start + at).ok()?;
        self.crypt.crypt(at, &mut buf);
        Some(buf)
    }

    fn bound(&self, at: u64, layout: &mut FileCuts) {
        if at < self.len {
            layout.bound(self.start + at);
        }
    }

    /// The section's file system, which its FS header `fs` describes: its
    /// hash levels, then the PFS0 or RomFS the last one holds.
    fn walk(
        &self,
        fs: &[u8],
        layout: &mut FileCuts,
        profile: Profile,
    ) -> Option<(u64, u64, HashSource)> {
        let regions: Vec<(u64, u64)> = match fs[3] {
            // HierarchicalSha256: a hash table, then the data
            2 => {
                let count = le32(fs, 0x2C) as usize;
                if !(1..=5).contains(&count) {
                    return None;
                }
                (0..count)
                    .map(|k| (le64(fs, 0x30 + 16 * k), le64(fs, 0x38 + 16 * k)))
                    .collect()
            }
            // HierarchicalIntegrity: IVFC levels of hashes, then the data.
            // MaxLayers counts the master hash, which the header holds:
            // a retail NCA's 7 are 6 levels, the 6th the data
            3 => {
                let count = le32(fs, 0x14) as usize;
                if fs[8..12] != *b"IVFC" || !(2..=7).contains(&count) {
                    return None;
                }
                (0..count - 1)
                    .map(|k| (le64(fs, 0x18 + 0x18 * k), le64(fs, 0x20 + 0x18 * k)))
                    .collect()
            }
            _ => return None,
        };
        for &(at, len) in &regions {
            self.bound(at, layout);
            self.bound(at.saturating_add(len), layout);
        }
        let &(data, len) = regions.last()?;
        if data.checked_add(len).is_none_or(|end| end > self.len) {
            return None;
        }
        if let Some((nca, _)) = self.root.split_once('/')
            && layout.listing.parent(nca).is_none()
        {
            layout.listing.discard()
        }
        match fs[2] {
            0 => self.romfs(data, len, layout),
            1 => self.pfs0(data, len, layout),
            _ => {}
        }

        // The last table alone hashes stored data. Earlier levels and
        // any alignment bytes following the digests stay stored.
        let [.., (table, table_len), _] = regions.as_slice() else {
            return None;
        };
        let pad = fs[3] == 3;
        let block = if pad {
            1u64.checked_shl(le32(fs, 0x28 + 0x18 * (regions.len() - 1)) as u32)?
        } else {
            le32(fs, 0x28)
        };
        if !HashSource::valid_block(block) || len == 0 || !table.is_multiple_of(16) {
            return None;
        }
        let bytes = len.div_ceil(block) * 32;
        if bytes > *table_len || table.checked_add(*table_len)? > data {
            return None;
        }
        if store_hash_table(profile, len, block) {
            return None;
        }
        let mut at = 0;
        while at < len {
            let input = self.read(data + at, (len - at).min(WINDOW))?;
            let expected = self.read(
                table + at / block * 32,
                (input.len() as u64).div_ceil(block) * 32,
            )?;
            if crate::reader::digests(&input, block as usize, pad).as_flattened() != expected {
                return None;
            }
            at += input.len() as u64;
        }
        Some((
            *table,
            bytes,
            HashSource {
                source: self.start + data,
                len,
                block,
                pad,
            },
        ))
    }

    /// The PFS0 at `data`, `len` long: its header, then its files.
    fn pfs0(&self, data: u64, len: u64, layout: &mut FileCuts) {
        let Some(head) = self.read(data, 0x10) else {
            return;
        };
        let count = le32(&head, 4);
        let header = 0x10 + count * 0x18 + le32(&head, 8);
        if head[..4] != *b"PFS0" || header > len.min(MAX_META) {
            return;
        }
        let Some(table) = self.read(data + 0x10, count * 0x18) else {
            return;
        };
        let names = self.read(data + 0x10 + count * 0x18, le32(&head, 8));
        if layout.listing.dir(&self.root).is_none() {
            layout.listing.discard()
        }
        self.bound(data + header, layout);
        for entry in table.chunks(0x18) {
            if layout.over {
                break;
            }
            let (at, size) = (le64(entry, 0), le64(entry, 8));
            if at.checked_add(size).is_some_and(|end| end <= len - header) {
                let start = self.start + data + header + at;
                layout.extent(start, size);
                if layout.listing.disabled {
                    continue;
                }
                let name = names
                    .as_ref()
                    .and_then(|b| b.get(le32(entry, 16) as usize..))
                    .and_then(|b| {
                        let n = b
                            .iter()
                            .take(crate::file_index::MAX_PATH + 1)
                            .position(|&c| c == 0)?;
                        std::str::from_utf8(&b[..n]).ok()
                    });
                if name
                    .filter(|s| crate::file_index::component(s))
                    .and_then(|s| {
                        layout
                            .listing
                            .file(format!("{}/{s}", self.root), start, size)
                    })
                    .is_none()
                {
                    layout.listing.discard()
                }
            } else {
                layout.listing.discard()
            }
        }
    }

    /// The RomFS at `data`, `len` long: its header, then its files from its
    /// file metadata, each entry 0x20 bytes then its name, on 4 bytes.
    fn romfs(&self, data: u64, len: u64, layout: &mut FileCuts) {
        let Some(header) = self.read(data, 0x50) else {
            return;
        };
        let (meta, meta_len, files) = (
            le64(&header, 0x38),
            le64(&header, 0x40),
            le64(&header, 0x48),
        );
        if le64(&header, 0) != 0x50
            || meta_len > MAX_META
            || meta.checked_add(meta_len).is_none_or(|end| end > len)
            || files > len
        {
            return;
        }
        let Some(meta) = self.read(data + meta, meta_len) else {
            return;
        };
        let (dir, bytes) = (le64(&header, 0x18), le64(&header, 0x20));
        if dir.checked_add(bytes).is_none_or(|end| end > len)
            || bytes > MAX_META
            || self
                .read(data + dir, bytes)
                .and_then(|dirs| {
                    layout.listing.romfs(
                        &self.root,
                        &dirs,
                        &meta,
                        self.start + data + files,
                        len - files,
                        false,
                    )
                })
                .is_none()
        {
            layout.listing.discard()
        }
        self.bound(data + files, layout);
        let mut at = 0;
        while at + 0x20 <= meta.len() && !layout.over {
            let (offset, size) = (le64(&meta, at + 8), le64(&meta, at + 0x10));
            if offset
                .checked_add(size)
                .is_some_and(|end| end <= len - files)
            {
                layout.extent(self.start + data + files + offset, size);
            }
            let name = le32(&meta, at + 0x1C) as usize;
            if name > meta.len() - at - 0x20 {
                break;
            }
            at += 0x20 + name.next_multiple_of(4);
        }
    }
}

/// The XTS header and AES-CTR sections of `entry`, each section under its key
/// and its counter at its first byte, their file systems in `layout`: none
/// when the keys do not open it, or what is not an NCA.
fn nca_pieces(
    file: &File,
    entry: &Pfs0Entry,
    keys: &Keys,
    tickets: &HashMap<[u8; 16], [u8; 16]>,
    layout: &mut FileCuts,
    profile: Profile,
) -> Vec<Section> {
    if !entry.name.ends_with(".nca") || entry.size < HEADER_ENCRYPTED_SIZE as u64 {
        return Vec::new();
    }
    let Ok(header_key) = keys.header_key() else {
        return Vec::new();
    };
    let mut header = vec![0; HEADER_ENCRYPTED_SIZE];
    if io::read_exact_at(file, &mut header, entry.offset).is_err() {
        return Vec::new();
    }
    nca::decrypt_header_bytes(&header_key, &mut header);
    if !matches!(&header[0x200..0x204], b"NCA2" | b"NCA3") {
        return Vec::new();
    }
    // A readable header does not imply a usable section key.
    let mut pieces = vec![(
        entry.offset,
        HEADER_ENCRYPTED_SIZE as u64,
        Transform::Header(header_key),
    )];
    let rights_id: [u8; 16] = header[0x230..0x240].try_into().unwrap();
    let rights_key = tickets
        .get(&rights_id)
        .copied()
        .or_else(|| keys.title_key_by_rights(&hex::encode(rights_id)));
    let Ok(parsed) = NcaHeader::parse(&header, keys, rights_key.as_ref()) else {
        return pieces;
    };
    let mut member = Member {
        file,
        offset: entry.offset,
        len: entry.size,
        at: 0,
    };
    let Ok(mut sections) = parsed.encryption_sections(&header, &mut member) else {
        return pieces;
    };
    sections.sort_by_key(|section| section.offset);
    let mut end = HEADER_ENCRYPTED_SIZE as u64;
    for section in sections {
        let (Ok(offset), Ok(len)) = (u64::try_from(section.offset), u64::try_from(section.size))
        else {
            continue;
        };
        // a counter counts 16-byte blocks from the NCA's start: a section
        // off that grid, or out of the NCA, or over another, stays raw
        if !nca::is_ctr(section.crypto_type)
            || len == 0
            || !offset.is_multiple_of(16)
            || offset < end
            || offset.checked_add(len).is_none_or(|stop| stop > entry.size)
        {
            continue;
        }
        let mut iv = [0; 16];
        iv[..8].copy_from_slice(&section.crypto_counter[..8]);
        iv[8..].copy_from_slice(&(offset / 16).to_be_bytes());
        // a whole section under one counter; a BKTR section's file system
        // is its base game's, patched
        let mut hashes = None;
        if let Some(i) = (section.crypto_type == 3 && !layout.over)
            .then(|| {
                parsed.section_tables.iter().position(|table| {
                    table.offset == offset && table.end_offset.checked_sub(offset) == Some(len)
                })
            })
            .flatten()
        {
            let fs = nca::fs_header_offset(i);
            let folder = match (header[fs + 2], parsed.content_type, i) {
                (0, _, _) => "romfs",
                (1, nca::CONTENT_PROGRAM, 0) => "exefs",
                (1, nca::CONTENT_PROGRAM, 2) => "logo",
                _ => "pfs0",
            };
            if entry.name.len() > crate::file_index::MAX_PATH
                || !crate::file_index::component(&entry.name)
            {
                layout.listing.discard();
            }
            hashes = Plain {
                root: format!("{}/{folder}", entry.name),
                file,
                start: entry.offset + offset,
                len,
                crypt: Crypt::new(&section.crypto_key, &iv),
            }
            .walk(&header[fs..fs + 0x200], layout, profile);
        }
        let start = entry.offset + offset;
        let counter = |at: u64| (u128::from_be_bytes(iv) + u128::from(at / 16)).to_be_bytes();
        let key = section.crypto_key;
        let mut from = 0;
        if let Some((at, bytes, source)) = hashes {
            if at > 0 {
                pieces.push((start, at, Transform::Ctr(key, iv)));
            }
            pieces.push((start + at, bytes, Transform::Hash(key, counter(at), source)));
            from = at + bytes;
        }
        pieces.push((start + from, len - from, Transform::Ctr(key, counter(from))));
        end = offset + len;
    }
    pieces
}

/// Where a card's data ends, from its header: what a trimmed dump keeps.
fn valid_data_end(file: &File, base: u64) -> Result<u64> {
    let mut end = [0; 4];
    io::read_exact_at(file, &mut end, base + 0x118)?;
    Ok(base + (u64::from(u32::from_le_bytes(end)) + 1) * 0x200)
}

/// Write the Switch dump at `input` to `part`.
pub(super) fn encode(
    input: &Path,
    part: &Path,
    options: &Options,
    store: Option<&mut StoreWriter>,
    progress: &mut dyn FnMut(u64),
) -> Result<Stats> {
    let dump = dump(input).ok_or_else(|| Error::Unsupported("not a Switch XCI or NSP".into()))?;
    let file = File::open(input)?;
    let size = file.metadata()?.len();
    let mut reader = std::io::BufReader::new(&file);

    // The containers: their NCAs and tickets, and where a card's partitions
    // start and its data ends
    let mut entries = Vec::new();
    let mut layout = FileCuts::default();
    let mut trimmed = None;
    match dump {
        Dump::Card => {
            let base = xci::card_offset(&mut reader)?;
            let root = xci::root_offset(&mut reader, base)?;
            layout.bound(base);
            layout.bound(root);
            for partition in xci::read_hfs0(&mut reader, root)? {
                layout.bound(partition.offset);
                entries.extend(xci::read_hfs0(&mut reader, partition.offset)?);
            }
            let end = valid_data_end(&file, base)?;
            if end < size {
                layout.bound(end);
                trimmed = Some(end);
            }
        }
        Dump::Title => {
            entries = Pfs0Reader::new(&mut reader)?.entries;
            if let Some(entry) = entries.iter().find(|entry| entry.name.ends_with(".ncz")) {
                return Err(Error::Unsupported(format!(
                    "an NSZ, holding {}: decompress it to its NSP first",
                    entry.name
                )));
            }
        }
    }
    entries.sort_by_key(|entry| entry.offset);
    if let Some(entry) = entries.iter().find(|entry| {
        entry
            .offset
            .checked_add(entry.size)
            .is_none_or(|end| end > size)
    }) {
        return Err(Error::Corrupt(format!(
            "{} runs past the dump's {size} bytes",
            entry.name
        )));
    }

    // A member chunks alike in any container.
    for entry in &entries {
        layout.extent(entry.offset, entry.size);
    }
    let mut pieces = Vec::new();
    let name = file_name(input);
    if let Some(keys) = &options.switch_keys {
        let mut tickets = HashMap::new();
        for entry in entries.iter().filter(|entry| entry.name.ends_with(".tik")) {
            let mut bytes = vec![0; entry.size.min(0x1000) as usize];
            io::read_exact_at(&file, &mut bytes, entry.offset)?;
            if let Some((rights_id, key)) = ticket::parse_ticket(&bytes) {
                tickets.insert(rights_id, key);
            }
        }
        let mut end = 0;
        for entry in &entries {
            // two entries naming one NCA keep it raw past the first
            if entry.offset < end {
                continue;
            }
            pieces.extend(nca_pieces(
                &file,
                entry,
                &keys.0,
                &tickets,
                &mut layout,
                options.profile,
            ));
            end = entry.offset + entry.size;
        }
    }
    layout.sort();
    let tiled = file_cuts::tile(size, pieces);

    (|| {
        let mut encoder = Encoder::new(part, options, store)?;
        encoder.set_codec(options.codec)?;
        let mut hashes = Hashes::default();
        let mut trimmed_hashes = trimmed.map(|_| Hashes::default());
        let mut areas = Vec::new();
        let mut decrypted = 0;
        let mut buf = vec![0; WINDOW as usize];
        for (start, len, transform) in tiled {
            let records = encoder.records;
            let mut hash = None;
            let (kind, title_key, iv, crypt) = match transform {
                Some(Transform::Header(key)) => (AreaKind::Xts, Some(key.to_vec()), None, None),
                Some(Transform::Hash(key, iv, source)) => {
                    hash = Some(source);
                    (
                        AreaKind::Sha256Ctr,
                        Some(key.to_vec()),
                        Some(iv.to_vec()),
                        None,
                    )
                }
                Some(Transform::Ctr(key, iv)) => (
                    AreaKind::Ctr,
                    Some(key.to_vec()),
                    Some(iv.to_vec()),
                    Some(Crypt::new(&key, &iv)),
                ),
                None => (AreaKind::Raw, None, None, None),
            };
            let mut read = |from: u64, buf: &mut [u8]| -> Result<()> {
                io::read_exact_at(&file, buf, from)?;
                hashes.update(buf);
                if let (Some(end), Some(trimmed)) = (trimmed, &mut trimmed_hashes) {
                    let keep = end.saturating_sub(from).min(buf.len() as u64) as usize;
                    trimmed.update(&buf[..keep]);
                }
                if let Some(Transform::Header(key)) = transform {
                    // The whole header fits in one FileCuts window.
                    nca::decrypt_header_bytes(&key, buf);
                } else if let Some(crypt) = &crypt {
                    crypt.crypt(from - start, buf);
                }
                Ok(())
            };
            if hash.is_some() {
                // Count the original ciphertext in both identities, but
                // emit no records for this area.
                let mut at = 0;
                while at < len {
                    let n = (len - at).min(WINDOW);
                    read(start + at, &mut buf[..n as usize])?;
                    progress(n);
                    at += n;
                }
            } else {
                layout.write(start, len, &mut encoder, &mut buf, read, progress)?;
            }
            if transform.is_some() {
                decrypted += len;
            }
            areas.push(Area {
                hash,
                iv,
                len,
                file: Some(name.clone()),
                kind,
                frame: None,
                start,
                keyreq: None,
                records: encoder.records - records,
                sectors: None,
                title_key,
                codec: None,
                exceptions: Vec::new(),
                ncch: None,
                wiiu: None,
                period: None,
            });
        }

        let views = |view: &str, hashes: Hashes| {
            let Hashes {
                crc32,
                md5,
                sha1,
                blake3,
            } = hashes;
            let identity = |algo: &str, value: Vec<u8>| Identity {
                algo: algo.into(),
                view: view.into(),
                value,
            };
            [
                identity("blake3-256", blake3.finalize().as_bytes().to_vec()),
                identity("sha-1", sha1.finalize().to_vec()),
                identity("md5", md5.finalize().to_vec()),
                identity("crc-32", crc32.finalize().to_be_bytes().to_vec()),
            ]
        };
        let logical_hash: [u8; 32] = hashes.blake3.clone().finalize().into();
        let mut identity = views("logical", hashes).to_vec();
        if let Some(trimmed) = trimmed_hashes {
            identity.extend(views("trimmed", trimmed));
        }
        let mut ledger = vec![step("switch-decrypt", Some(decrypted))];
        ledger.push(step("zero", Some(encoder.zeros)));
        if encoder.filled > 0 {
            ledger.push(step("fill", Some(encoder.filled)));
        }
        ledger.push(step("mincdc-dedup", Some(encoder.deduped)));
        let mut provenance = placeholder_provenance(options.codec);
        provenance.decrypt_policy = Some(match decrypted {
            0 => DecryptPolicy::StoredEncrypted,
            _ => DecryptPolicy::StoredDecrypted,
        });
        let meta = Meta {
            media: Media {
                cue: None,
                sbi: None,
                ticket: None,
                size,
                areas,
                class: match dump {
                    Dump::Card => MEDIA_GAMECARD,
                    Dump::Title => MEDIA_CDN_TITLE,
                },
                platform: "switch".into(),
            },
            store: None,
            ledger,
            identity,
            provenance,
        };
        encoder.file_index = layout.listing.encode(&meta.media)?;
        Ok(Stats {
            input_size: size,
            output_size: encoder.finish(meta, options, logical_hash)?,
        })
    })()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_stream_keeps_small_tables_over_large_sources() {
        let cache = crate::pack::DEFAULT_CACHE_BYTES as u64;
        assert!(!store_hash_table(Profile::Stream, cache, 16384));
        assert!(!store_hash_table(Profile::Stream, cache + 1, 8192));
        assert!(store_hash_table(Profile::Stream, cache + 1, 16384));
        assert!(store_hash_table(Profile::Stream, cache * 2, 65536));
        assert!(!store_hash_table(Profile::Archive, cache * 2, 16384));
    }

    fn walked(path: &Path) -> (u64, Vec<Section>, FileCuts) {
        let file = File::open(path).unwrap();
        let entries = Pfs0Reader::new(std::io::BufReader::new(&file))
            .unwrap()
            .entries;
        let keys = Keys::from_str(test_support::switch::KEYS, false).unwrap();
        let mut layout = FileCuts::default();
        let pieces: Vec<Section> = entries
            .iter()
            .flat_map(|entry| {
                nca_pieces(
                    &file,
                    entry,
                    &keys,
                    &HashMap::new(),
                    &mut layout,
                    Profile::Stream,
                )
            })
            .collect();
        (file.metadata().unwrap().len(), pieces, layout)
    }

    #[test]
    fn files_are_cut_within_each_section() {
        let noise = |len: usize, seed: u8| -> Vec<u8> {
            (0..len)
                .map(|i| (i as u8).wrapping_mul(31) ^ seed)
                .collect()
        };
        let (main, npdm) = (noise(0x1234, 1), noise(0x81, 2));
        let (a, b) = (noise(0x2345, 3), noise(0x10001, 4));
        let program = test_support::switch::program_nsp(
            &[("main", &main), ("main.npdm", &npdm)],
            &[("a.bin", &a), ("b.bin", &b)],
        );
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("game.nsp");
        std::fs::write(&path, &program.img).unwrap();

        let (size, sections, mut cuts) = walked(&path);
        cuts.sort();
        assert_eq!(sections.len(), 3);
        let ends = cuts.inside(0, size);
        for &(start, len) in &program.files {
            assert!(ends.contains(&(start as u64)));
            assert!(ends.contains(&((start + len) as u64)));
        }
        let mut plain = program.img.clone();
        for (start, len, transform) in sections {
            let Transform::Ctr(key, iv) = transform else {
                continue;
            };
            Crypt::new(&key, &iv).crypt(0, &mut plain[start as usize..(start + len) as usize]);
        }
        for (&(start, len), file) in program.files.iter().zip([&main, &npdm, &a, &b]) {
            assert!(
                plain[start..start + len] == file[..],
                "the file at {start:#x}"
            );
        }
    }

    /// The store ids and lengths covering exactly one plaintext file.
    fn file_records(ore: &Path, (start, len): (usize, usize)) -> Vec<(Option<i64>, u64)> {
        let bytes = std::fs::read(ore).unwrap();
        let header = Header::read(bytes[..HEADER_LEN].try_into().unwrap()).unwrap();
        let mut index = Cursor::new(&bytes[header.index_offset as usize..]);
        let mut records = Vec::new();
        let mut at = 0;
        let mut id = 0;
        while at < start + len {
            let kind = index.u8().unwrap();
            let n = index.uvarint().unwrap();
            if kind == KIND_STORE {
                id += unzigzag(index.uvarint().unwrap());
            } else {
                assert_eq!(kind, KIND_ZERO);
            }
            if at >= start {
                if records.is_empty() {
                    assert_eq!(at, start);
                }
                records.push(((kind == KIND_STORE).then_some(id), n));
            }
            at += n as usize;
        }
        assert_eq!(at, start + len);
        assert!(!records.is_empty());
        records
    }

    #[test]
    fn moving_files_within_a_counter_block_keeps_their_store_records() {
        use test_support::switch::{KEYS, program_nsp};
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join(".ore-store");
        crate::create_store(&store, &Default::default()).unwrap();
        let options = Options {
            switch_keys: Some(Arc::new(SwitchKeys::parse(KEYS, false).unwrap())),
            ..Default::default()
        };
        let mut data: Vec<u8> = (0..WINDOW + 2 * BLOCK)
            .map(|i| (i ^ (i >> 9)) as u8)
            .collect();
        // This zero run starts on a file-relative block boundary and
        // straddles the writer's first read window.
        data[(WINDOW - BLOCK) as usize..(WINDOW + BLOCK) as usize].fill(0);
        let shifted = |prefix: usize| {
            let program = program_nsp(
                &[("a", &vec![1; prefix]), ("b", b"xyz"), ("c", &data)],
                &[("d", b"end")],
            );
            let input = dir.path().join("game.nsp");
            let ore = dir.path().join(format!("{prefix}.ore"));
            std::fs::write(&input, &program.img).unwrap();
            let mut progress = 0;
            compress_to_store(&input, &ore, &store, &options, &[], &mut |n| progress += n).unwrap();
            assert_eq!(progress, program.img.len() as u64);
            let mut reader = Reader::open(&ore).unwrap();
            let mut back = vec![0; program.img.len()];
            reader.read_at(0, &mut back).unwrap();
            assert!(back == program.img);
            let start = program.files[1].0;
            for at in [start + WINDOW as usize - 13, start - 1, start + 2] {
                let mut buf = [0; 31];
                reader.read_at(at as u64, &mut buf).unwrap();
                assert_eq!(buf, program.img[at..at + buf.len()]);
            }
            let tiny = file_records(&ore, program.files[1]);
            assert!(matches!(tiny.as_slice(), [(Some(_), 3)]));
            let large = file_records(&ore, program.files[2]);
            assert!(large.len() > 2);
            assert!(large.contains(&(None, 2 * BLOCK)));
            (tiny, large)
        };
        assert_eq!(shifted(1), shifted(8));
    }
}
