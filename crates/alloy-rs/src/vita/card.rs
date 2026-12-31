// SPDX-License-Identifier: MIT OR Apache-2.0
//! A game card's image: its first sector names the card's partitions, in
//! 512-byte sectors, and the image's size, which the card itself may exceed.

use std::io;

/// The unit the header counts in.
pub const SECTOR: u64 = 512;

/// What a card's image starts with.
pub const MAGIC: &[u8; 32] = b"Sony Computer Entertainment Inc.";

/// Bytes unique to each card, kept outside its files: two dumps of one game
/// differ there, as `(offset, length)` in the image.
pub const UNIQUE: (u64, u64) = (0x1C00, 0x260);

/// Where a BlackFin dumper records the card's chip, as `(offset, length)`.
pub const BLACKFIN: (u64, u64) = (0x2000, 0x400);

/// What the BlackFin record starts with.
pub const BLACKFIN_MAGIC: &[u8; 16] = b"BlackFin GC Dump";

/// The partition code of the game's read-only partition, `gro0:`.
pub const GAME_RO: u8 = 0x09;

/// The partition code of the game's writable partition, `grw0:`.
pub const GAME_RW: u8 = 0x0A;

/// The partition table: up to 16 entries of 17 bytes.
const TABLE: usize = 0x50;
const ENTRY: usize = 0x11;
const ENTRIES: usize = 16;

/// How a partition is formatted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileSystem {
    Fat16,
    ExFat,
    Raw,
    Unknown(u8),
}

impl FileSystem {
    fn from_byte(byte: u8) -> Self {
        match byte {
            0x06 => FileSystem::Fat16,
            0x07 => FileSystem::ExFat,
            0xDA => FileSystem::Raw,
            other => FileSystem::Unknown(other),
        }
    }
}

/// A partition, in bytes from the image's start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Partition {
    pub offset: u64,
    pub size: u64,
    /// What the partition is for: [`GAME_RO`], [`GAME_RW`], and others.
    pub code: u8,
    pub file_system: FileSystem,
}

impl Partition {
    /// The device the console mounts the partition as, if a game's.
    pub fn mount(&self) -> Option<&'static str> {
        match self.code {
            GAME_RO => Some("gro0"),
            GAME_RW => Some("grw0"),
            _ => None,
        }
    }
}

/// The image's first sector.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub version: u32,
    /// The image's size in bytes, which a dump of the whole card exceeds.
    pub size: u64,
    pub partitions: Vec<Partition>,
}

impl Header {
    /// The partitions holding an exFAT file system, in table order.
    pub fn exfat_partitions(&self) -> impl Iterator<Item = &Partition> {
        self.partitions
            .iter()
            .filter(|partition| partition.file_system == FileSystem::ExFat)
    }
}

fn invalid(message: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

/// Read a card image's first sector. Partitions must lie within the image
/// and not overlap.
pub fn parse(sector: &[u8; 512]) -> io::Result<Header> {
    if &sector[..MAGIC.len()] != MAGIC {
        return Err(invalid("not a PlayStation Vita card image".into()));
    }
    let version = u32_at(sector, 0x20);
    // the only layout known, every card's
    if version != 3 {
        return Err(invalid(format!("card image layout version {version}")));
    }
    let size = u32_at(sector, 0x24) as u64 * SECTOR;
    let mut partitions: Vec<Partition> = Vec::new();
    for i in 0..ENTRIES {
        let entry = &sector[TABLE + i * ENTRY..TABLE + (i + 1) * ENTRY];
        let offset = u32_at(entry, 0) as u64 * SECTOR;
        if offset == 0 {
            break;
        }
        let partition = Partition {
            offset,
            size: u32_at(entry, 4) as u64 * SECTOR,
            code: entry[8],
            file_system: FileSystem::from_byte(entry[9]),
        };
        if partition.offset + partition.size > size {
            return Err(invalid(format!(
                "a partition ends at {:#x}, past the image's {size:#x} bytes",
                partition.offset + partition.size
            )));
        }
        partitions.push(partition);
    }
    let mut sorted: Vec<&Partition> = partitions.iter().collect();
    sorted.sort_by_key(|partition| partition.offset);
    if sorted
        .windows(2)
        .any(|pair| pair[0].offset + pair[0].size > pair[1].offset)
    {
        return Err(invalid("two partitions overlap".into()));
    }
    Ok(Header {
        version,
        size,
        partitions,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sector(partitions: &[(u32, u32, u8, u8)], sectors: u32) -> [u8; 512] {
        let mut sector = [0u8; 512];
        sector[..32].copy_from_slice(MAGIC);
        sector[0x20..0x24].copy_from_slice(&3u32.to_le_bytes());
        sector[0x24..0x28].copy_from_slice(&sectors.to_le_bytes());
        for (i, (offset, size, code, file_system)) in partitions.iter().enumerate() {
            let entry = &mut sector[TABLE + i * ENTRY..];
            entry[..4].copy_from_slice(&offset.to_le_bytes());
            entry[4..8].copy_from_slice(&size.to_le_bytes());
            entry[8] = *code;
            entry[9] = *file_system;
        }
        sector
    }

    #[test]
    fn reads_the_partitions_in_bytes() {
        let header = parse(&sector(
            &[(64, 100, GAME_RO, 0x07), (164, 8, 0x0D, 0xDA)],
            172,
        ))
        .unwrap();
        assert_eq!(header.version, 3);
        assert_eq!(header.size, 172 * 512);
        assert_eq!(header.partitions.len(), 2);
        assert_eq!(header.partitions[0].offset, 64 * 512);
        assert_eq!(header.partitions[0].mount(), Some("gro0"));
        assert_eq!(header.partitions[1].file_system, FileSystem::Raw);
        assert_eq!(header.exfat_partitions().count(), 1);
    }

    #[test]
    fn refuses_what_is_not_a_card() {
        assert!(parse(&[0; 512]).is_err());
        // another layout
        let mut other = sector(&[(64, 100, GAME_RO, 0x07)], 172);
        other[0x20] = 4;
        assert!(parse(&other).is_err());
        // past the image
        assert!(parse(&sector(&[(64, 200, GAME_RO, 0x07)], 172)).is_err());
        // overlapping
        assert!(
            parse(&sector(
                &[(64, 100, GAME_RO, 0x07), (100, 8, 0x0D, 0xDA)],
                172
            ))
            .is_err()
        );
    }
}
