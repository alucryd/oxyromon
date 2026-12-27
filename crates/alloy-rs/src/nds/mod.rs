//! Nintendo DS cards, as No-Intro's DAT lists them: a header, the ARM9 and
//! ARM7 binaries, their overlays and overlay tables, the banner, and
//! NitroFS, whose file name table (FNT) names the files its file allocation
//! table (FAT) places. A DSi-enhanced card carries a DSi area past the DS
//! one.
//!
//! The tree takes ndstool's names: `arm9.bin`, the ARM9 binary with the
//! 12-byte footer its build may leave after it, `arm7.bin`, `y9.bin` and
//! `y7.bin`, the overlay tables, `banner.bin`, `overlay/overlay_NNNN.bin`,
//! each overlay by its file ID, and NitroFS under `data/`. Names that are
//! not ASCII, Shift-JIS on Japanese cards, read as Latin-1, byte for byte.

pub mod v1;

use std::collections::BTreeSet;

use crate::layout::Sources;
use crate::tree::{Data, Tree};
use crate::{Error, Result};

pub const ARM9: &str = "arm9.bin";
pub const ARM7: &str = "arm7.bin";
pub const OVERLAYS9: &str = "y9.bin";
pub const OVERLAYS7: &str = "y7.bin";
pub const BANNER: &str = "banner.bin";
pub const OVERLAY_DIR: &str = "overlay";
pub const DATA_DIR: &str = "data";

/// What the ARM9 binary's build may leave after it: the nitrocode magic,
/// then two words.
pub(crate) const FOOTER: [u8; 4] = 0xDEC0_0621u32.to_le_bytes();
pub(crate) const FOOTER_LEN: u64 = 12;
/// The header's CRC-16 covers the bytes before it.
pub(crate) const HEADER_CRC: usize = 0x15E;
/// The FNT's root folder, the others numbered after it.
pub(crate) const ROOT: u16 = 0xF000;
/// What download play's signature, after the DS area, starts with.
const SIGNATURE: &[u8; 2] = b"ac";
const SIGNATURE_LEN: u64 = 0x88;
/// A card holds 128 KiB shifted by its capacity byte: past this, 4 GiB,
/// its sizes no longer fit the header's fields.
const MAX_CAPACITY: u8 = 15;
/// Past this, a table is taken as garbage.
const MAX_TABLE: u64 = 16 << 20;
/// The bytes of all a card's paths, far past any retail card's.
const MAX_PATHS: usize = 64 << 20;

pub(crate) fn le16(bytes: &[u8], at: usize) -> u64 {
    u16::from_le_bytes(bytes[at..at + 2].try_into().unwrap()).into()
}

pub(crate) fn le32(bytes: &[u8], at: usize) -> u64 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()).into()
}

fn corrupt(message: impl Into<String>) -> Error {
    Error::Corrupt(message.into())
}

/// The CRC-16 the header and banner use: reflected, polynomial 0xA001,
/// from 0xFFFF.
pub(crate) fn crc16(bytes: &[u8]) -> u16 {
    bytes.iter().fold(0xFFFF, |crc, &byte| {
        (0..8).fold(crc ^ u16::from(byte), |crc, _| {
            if crc & 1 == 1 {
                (crc >> 1) ^ 0xA001
            } else {
                crc >> 1
            }
        })
    })
}

/// The banner's length, by its version.
fn banner_len(version: u64) -> Result<u64> {
    match version {
        1 => Ok(0x840),
        2 => Ok(0x940),
        3 => Ok(0xA40),
        0x103 => Ok(0x23C0),
        _ => Err(Error::Unsupported(format!("banner version {version:#x}"))),
    }
}

/// An FNT name as a path's, its bytes as Latin-1.
pub(crate) fn name(bytes: &[u8]) -> Result<String> {
    if bytes.is_empty()
        || bytes == b"."
        || bytes == b".."
        || bytes.iter().any(|&b| b == b'/' || b == b'\\' || b == 0)
    {
        return Err(corrupt(format!(
            "FNT name {:?}",
            String::from_utf8_lossy(bytes)
        )));
    }
    Ok(bytes.iter().map(|&b| char::from(b)).collect())
}

/// A path's name as the FNT's bytes, the inverse of [`name`].
pub(crate) fn name_bytes(name: &str) -> Result<Vec<u8>> {
    let bytes: Vec<u8> = name
        .chars()
        .map(|c| u8::try_from(u32::from(c)).ok())
        .collect::<Option<_>>()
        .ok_or_else(|| Error::Unsupported(format!("\"{name}\": past Latin-1")))?;
    if bytes.contains(&0) {
        return Err(Error::Unsupported(format!(
            "\"{name}\": a NUL in an FNT name"
        )));
    }
    if !(1..=127).contains(&bytes.len()) {
        return Err(Error::Unsupported(format!(
            "\"{name}\": an FNT name holds 1 to 127 bytes"
        )));
    }
    Ok(bytes)
}

/// What a region of the card holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Header,
    Arm9,
    Overlays9,
    Arm7,
    Overlays7,
    Fnt,
    Fat,
    Banner,
    /// The data of one or more FAT entries.
    File,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Region {
    pub role: Role,
    pub start: u64,
    pub len: u64,
    /// The bytes between its end and the next region's start, or the end
    /// of the DS area for the last.
    pub gap: u64,
}

/// A card, as much of it as a builder needs.
#[derive(Debug, Clone)]
pub struct Card {
    /// The image's length, the card's capacity or less when it is trimmed.
    pub len: u64,
    /// The header, as long as it says it is.
    pub header: Vec<u8>,
    /// Every region the header and FAT point to, in image order.
    pub regions: Vec<Region>,
    /// Each FAT entry's start and end.
    pub fat: Vec<(u64, u64)>,
    /// The root folder's first file ID: the overlays are the files before.
    pub first_file: u64,
    /// The end of the DS area.
    pub used: u64,
    /// The end of what follows the DS area and is kept as it is: download
    /// play's signature, or the DSi area.
    pub keep: u64,
    /// What fills the card past that, when it is not trimmed.
    pub fill: u8,
    /// Whether the card is DSi-enhanced.
    pub twl: bool,
    /// Whether the ARM9 binary is followed by its footer.
    pub footer: bool,
    /// The card's files, by the tree's names.
    pub tree: Tree,
}

impl Card {
    /// The region of `role`, when the card has it.
    pub fn region(&self, role: Role) -> Option<&Region> {
        self.regions.iter().find(|region| region.role == role)
    }
}

fn read(sources: &mut Sources, input: usize, at: u64, len: u64) -> Result<Vec<u8>> {
    let mut buf = vec![0; len as usize];
    sources.read_input(input, at, &mut buf)?;
    Ok(buf)
}

/// The NitroFS under `data/` of the FNT `fnt`, its files placed by `fat`.
fn read_fnt(fnt: &[u8], fat: &[(u64, u64)], input: usize, tree: &mut Tree) -> Result<u64> {
    let entry = |id: usize| -> Result<(usize, u64)> {
        let at = 8 * id;
        if at + 8 > fnt.len() {
            return Err(corrupt(format!("FNT folder {id} past the FNT")));
        }
        Ok((le32(fnt, at) as usize, le16(fnt, at + 4)))
    };
    let folders = le16(fnt, 6) as usize;
    if !(1..=0x1000).contains(&folders) || 8 * folders > fnt.len() {
        return Err(corrupt("FNT folder count"));
    }
    let (_, first_file) = entry(0)?;
    tree.dirs.insert(DATA_DIR.into());
    let mut seen = BTreeSet::from([0]);
    // a crafted FNT can point folders at the same names and FAT IDs, or nest
    // long names deep: each file ID is named once, and the paths are bounded
    let mut named = vec![false; fat.len()];
    let mut budget = MAX_PATHS;
    let mut stack = vec![(0, DATA_DIR.to_string())];
    while let Some((id, path)) = stack.pop() {
        let (mut at, mut file) = entry(id)?;
        loop {
            let kind = *fnt.get(at).ok_or_else(|| corrupt("FNT past its end"))?;
            at += 1;
            if kind == 0 {
                break;
            }
            let len = usize::from(kind & 0x7F);
            let bytes = fnt
                .get(at..at + len)
                .ok_or_else(|| corrupt("FNT name past its end"))?;
            at += len;
            let child = format!("{path}/{}", name(bytes)?);
            budget = budget
                .checked_sub(child.len())
                .ok_or_else(|| corrupt("FNT paths past 64 MiB"))?;
            if tree.dirs.contains(&child) || tree.files.contains_key(&child) {
                return Err(corrupt(format!("\"{child}\" twice")));
            }
            if kind & 0x80 != 0 {
                let sub = fnt
                    .get(at..at + 2)
                    .map(|b| u16::from_le_bytes([b[0], b[1]]))
                    .ok_or_else(|| corrupt("FNT folder ID past its end"))?;
                at += 2;
                let sub = usize::from(sub.wrapping_sub(ROOT));
                if sub >= folders || !seen.insert(sub) {
                    return Err(corrupt(format!("\"{child}\": folder ID")));
                }
                tree.dirs.insert(child.clone());
                stack.push((sub, child));
            } else {
                if file < first_file {
                    return Err(Error::Unsupported(format!(
                        "\"{child}\": a file ID among the overlays'"
                    )));
                }
                let &(start, end) = fat
                    .get(file as usize)
                    .ok_or_else(|| corrupt(format!("\"{child}\": no FAT entry")))?;
                if std::mem::replace(&mut named[file as usize], true) {
                    return Err(corrupt(format!("\"{child}\": a file ID named twice")));
                }
                tree.files.insert(
                    child,
                    Data::Input {
                        input,
                        offset: start,
                        len: end - start,
                    },
                );
                file += 1;
            }
        }
    }
    // the builder numbers only named files: an unnamed one would be lost
    if let Some(id) = (first_file as usize..fat.len()).find(|&id| !named[id]) {
        return Err(Error::Unsupported(format!("FAT entry {id}, unnamed")));
    }
    Ok(first_file)
}

/// The start and end of each file, from the FAT, of a card `len` bytes long.
fn read_fat(
    sources: &mut Sources,
    input: usize,
    fat_at: u64,
    fat_len: u64,
    len: u64,
) -> Result<Vec<(u64, u64)>> {
    if fat_len == 0 {
        return Err(Error::Unsupported("a card without a FAT".into()));
    }
    let fat: Vec<(u64, u64)> = read(sources, input, fat_at, fat_len)?
        .as_chunks::<8>()
        .0
        .iter()
        .map(|entry| (le32(entry, 0), le32(entry, 4)))
        .collect();
    for (id, &(start, end)) in fat.iter().enumerate() {
        if start > end || end > len {
            return Err(corrupt(format!("FAT entry {id}")));
        }
    }
    Ok(fat)
}

/// Measure the gap after each of `regions`, in order, the DS area ending at
/// `used`.
fn set_gaps(regions: &mut [Region], used: u64) -> Result<()> {
    for i in 0..regions.len() {
        let end = regions[i].start + regions[i].len;
        let next = regions.get(i + 1).map_or(used, |next| next.start);
        if next < end {
            return Err(Error::Unsupported(format!("regions overlap at {next:#x}")));
        }
        regions[i].gap = next - end;
    }
    Ok(())
}

/// How much of the card is kept: its DS area, `used` bytes long, with the
/// download play signature past it, or its DSi area.
fn kept_len(
    sources: &mut Sources,
    input: usize,
    header: &[u8],
    used: u64,
    len: u64,
) -> Result<u64> {
    let twl = header[0x12] & 2 != 0;
    Ok(if twl && header.len() >= 0x214 {
        let twl_used = le32(header, 0x210);
        if twl_used < used || twl_used > len {
            return Err(corrupt("the DSi area"));
        }
        twl_used
    } else if used + SIGNATURE_LEN <= len && read(sources, input, used, 2)? == SIGNATURE {
        used + SIGNATURE_LEN
    } else {
        used
    })
}

/// Input `input`'s card, `len` bytes long.
pub fn read_card(sources: &mut Sources, input: usize, len: u64) -> Result<Card> {
    if len < 0x200 {
        return Err(corrupt("shorter than a DS header"));
    }
    let head = read(sources, input, 0, 0x200)?;
    if le16(&head, 0x15C) != 0xCF56
        || le16(&head, HEADER_CRC) != u64::from(crc16(&head[..HEADER_CRC]))
    {
        return Err(Error::BadMagic {
            expected: "a DS header and its CRC".into(),
            found: format!("logo CRC {:04x}", le16(&head, 0x15C)),
        });
    }
    let header_len = le32(&head, 0x84);
    if !(0x200..=0x8000).contains(&header_len) || header_len > len {
        return Err(corrupt("header size"));
    }
    let header = read(sources, input, 0, header_len)?;
    if header[0x14] > MAX_CAPACITY {
        return Err(corrupt(format!("capacity {:#x}", header[0x14])));
    }
    let twl = header[0x12] & 2 != 0;
    let within = |what: &str, at: u64, size: u64| -> Result<()> {
        if at.checked_add(size).is_none_or(|end| end > len) {
            return Err(corrupt(format!("{what} past the image")));
        }
        Ok(())
    };
    let field = |at: usize| (le32(&header, at), le32(&header, at + 4));

    let (fnt_at, fnt_len) = field(0x40);
    let (fat_at, fat_len) = field(0x48);
    within("the FNT", fnt_at, fnt_len)?;
    within("the FAT", fat_at, fat_len)?;
    if !(8..=MAX_TABLE).contains(&fnt_len) || fat_len > MAX_TABLE || fat_len % 8 != 0 {
        return Err(corrupt("FNT or FAT size"));
    }
    let fat = read_fat(sources, input, fat_at, fat_len, len)?;
    let mut tree = Tree::default();
    let fnt = read(sources, input, fnt_at, fnt_len)?;
    let first_file = read_fnt(&fnt, &fat, input, &mut tree)?;
    if first_file > fat.len() as u64 {
        return Err(corrupt("more overlays than FAT entries"));
    }
    if first_file > 0 {
        tree.dirs.insert(OVERLAY_DIR.into());
    }
    for (id, &(start, end)) in fat.iter().enumerate().take(first_file as usize) {
        let data = Data::Input {
            input,
            offset: start,
            len: end - start,
        };
        tree.files
            .insert(format!("{OVERLAY_DIR}/overlay_{id:04}.bin"), data);
    }

    let (arm9_at, arm9_len) = (le32(&header, 0x20), le32(&header, 0x2C));
    within("the ARM9 binary", arm9_at, arm9_len)?;
    let footer = arm9_at + arm9_len + FOOTER_LEN <= len
        && read(sources, input, arm9_at + arm9_len, 4)? == FOOTER;
    let banner_at = le32(&header, 0x68);
    let banner = if banner_at == 0 {
        0
    } else {
        within("the banner", banner_at, 2)?;
        banner_len(le16(&read(sources, input, banner_at, 2)?, 0))?
    };
    let mut regions = Vec::new();
    for (role, path, at, size) in [
        (Role::Header, None, 0, header_len),
        (
            Role::Arm9,
            Some(ARM9),
            arm9_at,
            arm9_len + if footer { FOOTER_LEN } else { 0 },
        ),
        (
            Role::Overlays9,
            Some(OVERLAYS9),
            field(0x50).0,
            field(0x50).1,
        ),
        (Role::Arm7, Some(ARM7), field(0x30).0, le32(&header, 0x3C)),
        (
            Role::Overlays7,
            Some(OVERLAYS7),
            field(0x58).0,
            field(0x58).1,
        ),
        (Role::Fnt, None, fnt_at, fnt_len),
        (Role::Fat, None, fat_at, fat_len),
        (Role::Banner, Some(BANNER), banner_at, banner),
    ] {
        if size == 0 {
            if matches!(role, Role::Arm9 | Role::Arm7) {
                return Err(corrupt(format!("{role:?}: empty")));
            }
            continue;
        }
        within(&format!("{role:?}"), at, size)?;
        if let Some(path) = path {
            let data = Data::Input {
                input,
                offset: at,
                len: size,
            };
            tree.files.insert(path.into(), data);
        }
        regions.push(Region {
            role,
            start: at,
            len: size,
            gap: 0,
        });
    }
    let mut files: Vec<(u64, u64)> = fat
        .iter()
        .filter(|(start, end)| start < end)
        .map(|&(start, end)| (start, end - start))
        .collect();
    files.sort_unstable();
    files.dedup();
    regions.extend(files.into_iter().map(|(start, len)| Region {
        role: Role::File,
        start,
        len,
        gap: 0,
    }));
    regions.sort_by_key(|region| region.start);
    if regions[0].role != Role::Header {
        return Err(corrupt("a region inside the header"));
    }

    let used = le32(&header, 0x80);
    set_gaps(&mut regions, used)?;
    if used > len {
        return Err(corrupt("the DS area past the image"));
    }
    let keep = kept_len(sources, input, &header, used, len)?;
    let fill = if keep < len {
        read(sources, input, keep, 1)?[0]
    } else {
        0xFF
    };
    Ok(Card {
        len,
        header,
        regions,
        fat,
        first_file,
        used,
        keep,
        fill,
        twl,
        footer,
        tree,
    })
}

#[cfg(test)]
mod tests;
