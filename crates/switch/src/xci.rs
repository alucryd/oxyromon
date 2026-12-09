// SPDX-License-Identifier: MIT
//! XCI, a game card image: its header, the root HFS0 it points to, and the
//! secure partition holding the titles' NCAs. An image may carry the card's
//! 0x1000-byte key area in front, as some dumpers keep it.

use std::io::{Read, Seek, SeekFrom};

use super::error::{Error, Result};
use super::pfs0::{Pfs0Entry, read_cstr};
use super::read_vec;

pub const HEAD_MAGIC: &[u8; 4] = b"HEAD";
pub const HFS0_MAGIC: &[u8; 4] = b"HFS0";
/// The key area some dumps keep in front of the card header.
pub const KEY_AREA_SIZE: u64 = 0x1000;
/// The card header's magic, behind its RSA-2048 signature.
pub const HEAD_OFFSET: u64 = 0x100;
const HFS0_ENTRY_SIZE: u64 = 0x40;

/// Whether `buf`, the start of a file, is a game card image, with or
/// without its key area.
pub fn is_xci(buf: &[u8]) -> bool {
    [HEAD_OFFSET, KEY_AREA_SIZE + HEAD_OFFSET]
        .iter()
        .any(|&at| buf.get(at as usize..at as usize + 4) == Some(HEAD_MAGIC))
}

/// The entries of the HFS0 at `base`, their offsets absolute.
pub fn read_hfs0<R: Read + Seek>(reader: &mut R, base: u64) -> Result<Vec<Pfs0Entry>> {
    reader.seek(SeekFrom::Start(base))?;
    let head = read_vec(reader, 16)?;
    if &head[0..4] != HFS0_MAGIC {
        return Err(Error::BadMagic {
            expected: "HFS0".into(),
            found: hex::encode(&head[0..4]),
        });
    }
    let file_count = u64::from(u32::from_le_bytes(head[4..8].try_into().unwrap()));
    let string_table_size = u64::from(u32::from_le_bytes(head[8..12].try_into().unwrap()));
    let table = read_vec(reader, file_count * HFS0_ENTRY_SIZE)?;
    let string_table = read_vec(reader, string_table_size)?;
    let data = base + 16 + file_count * HFS0_ENTRY_SIZE + string_table_size;

    table
        .as_chunks::<{ HFS0_ENTRY_SIZE as usize }>()
        .0
        .iter()
        .map(|entry| {
            let rel_offset = u64::from_le_bytes(entry[0..8].try_into().unwrap());
            let size = u64::from_le_bytes(entry[8..16].try_into().unwrap());
            let string_offset = u32::from_le_bytes(entry[16..20].try_into().unwrap()) as usize;
            let name = read_cstr(&string_table, string_offset)?;
            let offset = data
                .checked_add(rel_offset)
                .filter(|offset| offset.checked_add(size).is_some())
                .ok_or_else(|| Error::Corrupt(format!("{name}: offset out of range")))?;
            Ok(Pfs0Entry {
                name,
                offset,
                size,
                flag: 0,
            })
        })
        .collect()
}

/// Where the card header starts: 0, or behind the key area.
pub fn card_offset<R: Read + Seek>(reader: &mut R) -> Result<u64> {
    let mut found = [0u8; 4];
    for at in [0, KEY_AREA_SIZE] {
        reader.seek(SeekFrom::Start(at + HEAD_OFFSET))?;
        if reader.read_exact(&mut found).is_ok() && &found == HEAD_MAGIC {
            return Ok(at);
        }
    }
    Err(Error::BadMagic {
        expected: "HEAD".into(),
        found: hex::encode(found),
    })
}

/// Where the root HFS0 starts, the card header starting at `base`.
pub fn root_offset<R: Read + Seek>(reader: &mut R, base: u64) -> Result<u64> {
    reader.seek(SeekFrom::Start(base + HEAD_OFFSET + 0x30))?;
    let root_offset = u64::from_le_bytes(read_vec(reader, 8)?.try_into().unwrap());
    base.checked_add(root_offset)
        .ok_or_else(|| Error::Corrupt("root partition offset out of range".into()))
}

/// The secure partition's entries: the NCAs of the titles on the card.
pub fn secure_entries<R: Read + Seek>(reader: &mut R) -> Result<Vec<Pfs0Entry>> {
    let base = card_offset(reader)?;
    let root = root_offset(reader, base)?;
    let secure = read_hfs0(reader, root)?
        .into_iter()
        .find(|entry| entry.name == "secure")
        .ok_or_else(|| Error::Corrupt("no secure partition".into()))?;
    read_hfs0(reader, secure.offset)
}
