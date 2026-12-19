// SPDX-License-Identifier: GPL-3.0-or-later
//! A Nintendo Switch game card's XCI or eShop title's NSP written as an ORE
//! (design 14): the dump bit for bit, each NCA's AES-CTR sections stored
//! decrypted, so that what lies under the encryption compresses and dedups,
//! and encrypted back on read under the title key their areas carry. NCA
//! headers, containers, tickets and what the writer does not recognise stay
//! raw; a card's padding, one byte repeated, becomes runs. Without the
//! user's Switch keys, or for an NCA they do not open, everything is raw:
//! decrypting under a wrong key is still undone on read, so a key only ever
//! changes the size, never the bytes.
//!
//! A decrypted section is cut by its file system, an ExeFS's or a logo's
//! PFS0 or a RomFS: an area for each file, and one for each stretch between
//! them and around its hash levels, each still a `ctr` area, its counter
//! where it starts, so that a file's first chunk starts with the file, as it
//! does in the game's other copies. An update's patched RomFS, which only
//! reads over its base game's, is cut no further.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};

use super::ctr_card::{MAX_META, le32, le64};
use super::vita_card::cuts;
use super::*;
use crate::ps3::pkg::Crypt;
use crate::switch::error::Error as SwitchError;
use crate::switch::keys::Keys;
use crate::switch::nca::{self, HEADER_ENCRYPTED_SIZE, NcaHeader};
use crate::switch::pfs0::{Pfs0Entry, Pfs0Reader};
use crate::switch::{ticket, xci};

/// How much of an area is read at a time.
const SWITCH_WINDOW: u64 = 4 << 20;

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

/// A stretch of the dump: raw, or an NCA section stored decrypted under
/// `(key, iv)`, its counter at its first byte.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Piece {
    start: u64,
    len: u64,
    ctr: Option<([u8; 16], [u8; 16])>,
}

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

/// Where the dump's sections are cut, and their files' extents as
/// `(offset, length)`, in the dump, on their sections' 16-byte grid: none
/// once more than `max`, more than the metadata holds, are found, so a
/// dump of millions of tiny files costs no more memory than its areas may.
struct Layout {
    bounds: Vec<u64>,
    extents: Vec<(u64, u64)>,
    max: usize,
    over: bool,
}

impl Layout {
    fn new(max: usize) -> Self {
        Self {
            bounds: Vec::new(),
            extents: Vec::new(),
            max,
            over: false,
        }
    }
}

/// An NCA section read decrypted: `len` bytes of the dump at `start`, under
/// `crypt`.
struct Plain<'a> {
    file: &'a File,
    start: u64,
    len: u64,
    crypt: Crypt,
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

    /// A bound at `at`, within the section, on its 16-byte grid.
    fn bound(&self, at: u64, layout: &mut Layout) {
        if at < self.len {
            layout.bounds.push(self.start + at / 16 * 16);
        }
    }

    /// A file of `len` bytes at `at`, within the section, both its ends
    /// moved back to its 16-byte grid: files sharing a block each start an
    /// area of their own, but for one lying within a single block.
    fn extent(&self, at: u64, len: u64, layout: &mut Layout) {
        if let Some(end) = at.checked_add(len).filter(|&end| end <= self.len) {
            let (start, end) = (at / 16 * 16, end / 16 * 16);
            if start < end && !layout.over {
                // past the budget the files are not cut apart: drop them
                if layout.extents.len() >= layout.max {
                    layout.over = true;
                    layout.extents = Vec::new();
                    return;
                }
                layout.extents.push((self.start + start, end - start));
            }
        }
    }

    /// The section's file system, which its FS header `fs` describes: its
    /// hash levels, then the PFS0 or RomFS the last one holds.
    fn walk(&self, fs: &[u8], layout: &mut Layout) {
        let regions: Vec<(u64, u64)> = match fs[3] {
            // HierarchicalSha256: a hash table, then the data
            2 => {
                let count = le32(fs, 0x2C) as usize;
                if !(1..=5).contains(&count) {
                    return;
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
                    return;
                }
                (0..count - 1)
                    .map(|k| (le64(fs, 0x18 + 0x18 * k), le64(fs, 0x20 + 0x18 * k)))
                    .collect()
            }
            _ => return,
        };
        for &(at, len) in &regions {
            self.bound(at, layout);
            self.bound(at.saturating_add(len), layout);
        }
        let &(data, len) = regions.last().unwrap();
        if data.checked_add(len).is_none_or(|end| end > self.len) {
            return;
        }
        match fs[2] {
            0 => self.romfs(data, len, layout),
            1 => self.pfs0(data, len, layout),
            _ => {}
        }
    }

    /// The PFS0 at `data`, `len` long: its header, then its files.
    fn pfs0(&self, data: u64, len: u64, layout: &mut Layout) {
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
        self.bound(data + header, layout);
        for entry in table.chunks(0x18) {
            if layout.over {
                break;
            }
            let (at, size) = (le64(entry, 0), le64(entry, 8));
            if at.checked_add(size).is_some_and(|end| end <= len - header) {
                self.extent(data + header + at, size, layout);
            }
        }
    }

    /// The RomFS at `data`, `len` long: its header, then its files from its
    /// file metadata, each entry 0x20 bytes then its name, on 4 bytes.
    fn romfs(&self, data: u64, len: u64, layout: &mut Layout) {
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
        self.bound(data + files, layout);
        let mut at = 0;
        while at + 0x20 <= meta.len() && !layout.over {
            let (offset, size) = (le64(&meta, at + 8), le64(&meta, at + 0x10));
            if offset
                .checked_add(size)
                .is_some_and(|end| end <= len - files)
            {
                self.extent(data + files + offset, size, layout);
            }
            at += 0x20 + (le32(&meta, at + 0x1C) as usize).next_multiple_of(4);
        }
    }
}

/// The AES-CTR sections of the NCA `entry` holds, each under its title key
/// and its counter at its first byte, their file systems in `layout`: none
/// when the keys do not open it, or what is not an NCA.
fn nca_pieces(
    file: &File,
    entry: &Pfs0Entry,
    keys: &Keys,
    tickets: &HashMap<[u8; 16], [u8; 16]>,
    layout: &mut Layout,
) -> Vec<Piece> {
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
    let rights_id: [u8; 16] = header[0x230..0x240].try_into().unwrap();
    let rights_key = tickets
        .get(&rights_id)
        .copied()
        .or_else(|| keys.title_key_by_rights(&hex::encode(rights_id)));
    let Ok(parsed) = NcaHeader::parse(&header, keys, rights_key.as_ref()) else {
        return Vec::new();
    };
    let mut member = Member {
        file,
        offset: entry.offset,
        len: entry.size,
        at: 0,
    };
    let Ok(mut sections) = parsed.encryption_sections(&header, &mut member) else {
        return Vec::new();
    };
    sections.sort_by_key(|section| section.offset);
    let mut pieces: Vec<Piece> = Vec::new();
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
        if let Some(i) = (section.crypto_type == 3)
            .then(|| {
                parsed.section_tables.iter().position(|table| {
                    table.offset == offset && table.end_offset.checked_sub(offset) == Some(len)
                })
            })
            .flatten()
        {
            let fs = nca::fs_header_offset(i);
            Plain {
                file,
                start: entry.offset + offset,
                len,
                crypt: Crypt::new(&section.crypto_key, &iv),
            }
            .walk(&header[fs..fs + 0x200], layout);
        }
        pieces.push(Piece {
            start: entry.offset + offset,
            len,
            ctr: Some((section.crypto_key, iv)),
        });
        end = offset + len;
    }
    pieces
}

/// The dump of `size` bytes tiled: `pieces`, sorted and apart, raw between
/// them, all cut at `bounds` and around `layout`'s files, not cut apart past
/// `max` areas. A cut of a piece keeps its key, its counter moved on to
/// where the cut starts.
fn tile(size: u64, bounds: &[u64], pieces: &[Piece], layout: Layout, max: usize) -> Vec<Piece> {
    let mut bounds = bounds.to_vec();
    bounds.extend(layout.bounds);
    bounds.extend(
        pieces
            .iter()
            .flat_map(|piece| [piece.start, piece.start + piece.len]),
    );
    bounds.sort_unstable();
    let mut extents = layout.extents;
    extents.sort_unstable();
    cuts(size, &bounds, &extents, max)
        .into_iter()
        .map(|cut| {
            // the piece the cut lies in: the bounds hold every piece's ends
            let i = pieces.partition_point(|piece| piece.start <= cut.start);
            let ctr = pieces[..i]
                .last()
                .filter(|piece| cut.start < piece.start + piece.len)
                .and_then(|piece| {
                    let (key, iv) = piece.ctr?;
                    let blocks = u128::from((cut.start - piece.start) / 16);
                    Some((
                        key,
                        (u128::from_be_bytes(iv).wrapping_add(blocks)).to_be_bytes(),
                    ))
                });
            Piece {
                start: cut.start,
                len: cut.len,
                ctr,
            }
        })
        .collect()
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
    let mut bounds = Vec::new();
    let mut trimmed = None;
    match dump {
        Dump::Card => {
            let base = xci::card_offset(&mut reader)?;
            let root = xci::root_offset(&mut reader, base)?;
            bounds.extend([base, root]);
            for partition in xci::read_hfs0(&mut reader, root)? {
                bounds.push(partition.offset);
                entries.extend(xci::read_hfs0(&mut reader, partition.offset)?);
            }
            let end = valid_data_end(&file, base)?;
            if end < size {
                bounds.push(end);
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

    // each member its own areas, so that one NCA chunks alike in any container
    bounds.extend(
        entries
            .iter()
            .flat_map(|entry| [entry.offset, entry.offset + entry.size]),
    );
    let mut pieces = Vec::new();
    let name = file_name(input);
    let mut layout = Layout::new(area_budget(&name));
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
            pieces.extend(nca_pieces(&file, entry, &keys.0, &tickets, &mut layout));
            end = entry.offset + entry.size;
        }
    }
    let tiled = tile(size, &bounds, &pieces, layout, area_budget(&name));

    (|| {
        let mut encoder = Encoder::new(part, options, store)?;
        encoder.set_codec(options.codec)?;
        let mut hashes = Hashes::default();
        let mut trimmed_hashes = trimmed.map(|_| Hashes::default());
        let mut areas = Vec::new();
        let mut decrypted = 0;
        let mut buf = vec![0; SWITCH_WINDOW as usize];
        for piece in &tiled {
            let records = encoder.records;
            let crypt = piece.ctr.map(|(key, iv)| Crypt::new(&key, &iv));
            let mut segmenter = Segmenter::without_padding(piece.start);
            let mut at = 0;
            while at < piece.len {
                let length = (piece.len - at).min(SWITCH_WINDOW) as usize;
                let buf = &mut buf[..length];
                let from = piece.start + at;
                io::read_exact_at(&file, buf, from)?;
                hashes.update(buf);
                if let (Some(end), Some(trimmed)) = (trimmed, &mut trimmed_hashes) {
                    let keep = end.saturating_sub(from).min(length as u64) as usize;
                    trimmed.update(&buf[..keep]);
                }
                if let Some(crypt) = &crypt {
                    crypt.crypt(at, buf);
                }
                segmenter.feed(buf, at, None, &mut |run| encoder.push(run));
                encoder.flush(false)?;
                progress(length as u64);
                at += length as u64;
            }
            segmenter.finish(&mut |run| encoder.push(run));
            if crypt.is_some() {
                decrypted += piece.len;
            }
            areas.push(Area {
                iv: piece.ctr.map(|(_, iv)| iv.to_vec()),
                len: piece.len,
                file: Some(name.clone()),
                kind: match piece.ctr {
                    Some(_) => AreaKind::Ctr,
                    None => AreaKind::Raw,
                },
                frame: None,
                start: piece.start,
                keyreq: None,
                records: encoder.records - records,
                sectors: None,
                title_key: piece.ctr.map(|(key, _)| key.to_vec()),
                codec: None,
                exceptions: Vec::new(),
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
        Ok(Stats {
            input_size: size,
            output_size: encoder.finish(meta, options, logical_hash)?,
        })
    })()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(start: u64, len: u64, ctr: bool) -> Piece {
        Piece {
            start,
            len,
            ctr: ctr.then_some(([1; 16], [2; 16])),
        }
    }

    #[test]
    fn the_dump_is_tiled_around_its_sections_and_cut_at_its_bounds() {
        let tiled = tile(
            100,
            &[0, 10, 50, 90],
            &[piece(20, 10, true), piece(30, 5, true)],
            Layout::new(usize::MAX),
            usize::MAX,
        );
        assert_eq!(
            tiled,
            [
                piece(0, 10, false),
                piece(10, 10, false),
                piece(20, 10, true),
                piece(30, 5, true),
                piece(35, 15, false),
                piece(50, 40, false),
                piece(90, 10, false),
            ]
        );
    }

    /// The NSP at `path` tiled, as the writer tiles it, with the
    /// synthetic keys.
    fn tiled(path: &Path, max: usize) -> Vec<Piece> {
        let (size, pieces, layout) = walked(path, max);
        tile(size, &[], &pieces, layout, max)
    }

    /// The NSP at `path` walked, as the writer walks it: its size, its
    /// pieces and their layout, past `max` extents none.
    fn walked(path: &Path, max: usize) -> (u64, Vec<Piece>, Layout) {
        let file = File::open(path).unwrap();
        let entries = Pfs0Reader::new(std::io::BufReader::new(&file))
            .unwrap()
            .entries;
        let keys = Keys::from_str(test_support::switch::KEYS, false).unwrap();
        let mut layout = Layout::new(max);
        let pieces: Vec<Piece> = entries
            .iter()
            .flat_map(|entry| nca_pieces(&file, entry, &keys, &HashMap::new(), &mut layout))
            .collect();
        (file.metadata().unwrap().len(), pieces, layout)
    }

    #[test]
    fn a_section_is_cut_at_its_files_each_cut_counting_on() {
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

        let cut = tiled(&path, usize::MAX);
        let mut at = 0;
        for piece in &cut {
            assert_eq!(piece.start, at);
            at += piece.len;
        }
        assert_eq!(at, program.img.len() as u64);
        // each file starts an area of its own, decrypted, on its grid
        for &(start, len) in &program.files {
            let piece = cut
                .iter()
                .find(|piece| piece.start <= start as u64 && (start as u64) < piece.start + 16)
                .unwrap_or_else(|| panic!("no area at {start:#x}"));
            assert!(
                piece.ctr.is_some() && piece.len >= (len as u64).saturating_sub(16),
                "{start:#x}"
            );
        }
        // each cut decrypts where it lies: the files read back
        let mut plain = program.img.clone();
        for piece in cut.iter().filter(|piece| piece.ctr.is_some()) {
            let (key, iv) = piece.ctr.unwrap();
            let range = piece.start as usize..(piece.start + piece.len) as usize;
            Crypt::new(&key, &iv).crypt(0, &mut plain[range]);
        }
        for (&(start, len), file) in program.files.iter().zip([&main, &npdm, &a, &b]) {
            assert!(
                plain[start..start + len] == file[..],
                "the file at {start:#x}"
            );
        }

        // more areas than the metadata holds: cut at the bounds alone
        let bounded = tiled(&path, 4);
        assert!(bounded.len() < cut.len());
        assert_eq!(bounded.iter().map(|piece| piece.len).sum::<u64>(), at);
        // more files than that: the walk keeps none of them
        let (_, _, layout) = walked(&path, 3);
        assert!(layout.over && layout.extents.is_empty());
        assert_eq!(walked(&path, 4).2.extents.len(), 4);
    }
}
