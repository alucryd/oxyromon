//! RomFS: the file system in a control NCA's first section, behind its IVFC
//! hash levels. Only what reading `control.nacp` needs: a file of the root
//! directory, by name.

use crate::error::{Error, Result};

/// Offset of the IVFC level holding the data, within the section, from its
/// FS header: the sixth level's logical offset.
pub fn data_offset(fs_header: &[u8]) -> u64 {
    u64::from_le_bytes(fs_header[0x90..0x98].try_into().unwrap())
}

fn read_u32(buf: &[u8], at: usize) -> Result<u32> {
    buf.get(at..at + 4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .ok_or_else(|| Error::Corrupt("romfs truncated".into()))
}

fn read_u64(buf: &[u8], at: usize) -> Result<u64> {
    buf.get(at..at + 8)
        .map(|b| u64::from_le_bytes(b.try_into().unwrap()))
        .ok_or_else(|| Error::Corrupt("romfs truncated".into()))
}

/// The file `name` of the RomFS's root directory, or `None` when it has none.
pub fn root_file<'a>(romfs: &'a [u8], name: &str) -> Result<Option<&'a [u8]>> {
    let meta_offset = read_u64(romfs, 0x38)? as usize;
    let meta_size = read_u64(romfs, 0x40)? as usize;
    let data_offset = read_u64(romfs, 0x48)? as usize;
    let meta = meta_offset
        .checked_add(meta_size)
        .and_then(|end| romfs.get(meta_offset..end))
        .ok_or_else(|| Error::Corrupt("romfs file table beyond romfs".into()))?;
    // Entries follow each other: parent, sibling, offset, size, hash, name
    // size, then the name, padded to 4 bytes.
    let mut at = 0;
    while at + 0x20 <= meta.len() {
        let parent = read_u32(meta, at)?;
        let offset = read_u64(meta, at + 0x8)? as usize;
        let size = read_u64(meta, at + 0x10)? as usize;
        let name_size = read_u32(meta, at + 0x1C)? as usize;
        let entry_name = meta
            .get(at + 0x20..at + 0x20 + name_size)
            .ok_or_else(|| Error::Corrupt("romfs file name beyond table".into()))?;
        if parent == 0 && entry_name == name.as_bytes() {
            let start = data_offset
                .checked_add(offset)
                .ok_or_else(|| Error::Corrupt("romfs file beyond romfs".into()))?;
            return start
                .checked_add(size)
                .and_then(|end| romfs.get(start..end))
                .map(Some)
                .ok_or_else(|| Error::Corrupt(format!("romfs {name} beyond romfs")));
        }
        at += (0x20 + name_size).next_multiple_of(4);
    }
    Ok(None)
}
