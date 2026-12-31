// SPDX-License-Identifier: MIT OR Apache-2.0
//! Reading an exFAT file system, as a game card's partitions hold one: its
//! files, their sizes, and where their bytes lie, never their contents, so a
//! host reads them however suits it.
//!
//! The root directory is followed through the FAT; every other directory
//! and file through the FAT too, unless its stream flags it contiguous, as a
//! card's are. Bytes past a file's valid data
//! length read as zeros, whatever its clusters hold there.

use std::collections::HashSet;
use std::io::{self, Read, Seek, SeekFrom};

const FILE: u8 = 0x85;
const STREAM: u8 = 0xC0;
const NAME: u8 = 0xC1;
const DIRECTORY: u16 = 0x10;
const NO_FAT_CHAIN: u8 = 0x02;
const ENTRY: usize = 32;
/// Directories deeper than this are refused, as a loop would nest forever.
const DEPTH: usize = 64;
/// A million 32 KiB clusters cover 32 GiB. Even a tiny compressed image
/// can claim a much larger heap, so bound the FAT and chain walks too.
const MAX_CLUSTERS: u32 = 1 << 20;
/// Parent directories stay live while walking their children.
const MAX_DIRECTORY_BYTES: u64 = 32 << 20;
/// Bound the listing separately: many short entries can repeat a long path.
const MAX_LISTING_BYTES: usize = 32 << 20;

struct Walk {
    seen: HashSet<u32>,
    directory_bytes_left: u64,
    listing_bytes_left: usize,
    files: Vec<File>,
    allocations: Option<Vec<Allocation>>,
}

/// A file of the file system.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct File {
    /// Its path from the root, `/`-separated, without a leading `/`.
    pub path: String,
    /// Its size, the bytes past `valid` reading as zeros.
    pub size: u64,
    /// How many of its bytes its clusters hold.
    pub valid: u64,
    /// Where its `valid` bytes lie, as `(offset, length)` from the start of
    /// the file system, in order.
    pub extents: Vec<(u64, u64)>,
}

/// A file and the locations needed to rewrite it without moving clusters.
/// All offsets are relative to the partition, as in [`File`].
pub struct Allocation {
    pub file: File,
    /// The file entry and stream entry may straddle a directory cluster boundary.
    pub primary: u64,
    pub stream: u64,
    /// The complete set, including the name, for its checksum.
    pub entries: Vec<u8>,
    pub cluster: u64,
    /// All allocated bytes, including those past the valid data.
    pub runs: Vec<(u64, u64)>,
}

struct Volume {
    /// The file system's size, which no file may exceed.
    size: u64,
    cluster: u64,
    heap: u64,
    count: u32,
    fat: Vec<u32>,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn read_at<R: Read + Seek>(reader: &mut R, at: u64, buf: &mut [u8]) -> io::Result<()> {
    reader.seek(SeekFrom::Start(at))?;
    reader.read_exact(buf)
}

impl Volume {
    /// The clusters of a chain of `length` bytes, or of the whole chain when
    /// `length` is `None`, as a directory's is followed.
    fn clusters(&self, first: u32, contiguous: bool, length: Option<u64>) -> io::Result<Vec<u32>> {
        let needed = length.map(|length| length.div_ceil(self.cluster));
        if first == 0 || needed == Some(0) {
            return Ok(vec![]);
        }
        let valid = |cluster: u32| cluster >= 2 && cluster - 2 < self.count;
        let mut clusters = vec![];
        if contiguous {
            let needed = needed.ok_or_else(|| invalid("a contiguous chain needs its length"))?;
            for i in 0..needed {
                let cluster = u32::try_from(first as u64 + i)
                    .ok()
                    .filter(|&cluster| valid(cluster))
                    .ok_or_else(|| invalid("a file runs past the cluster heap"))?;
                clusters.push(cluster);
            }
            return Ok(clusters);
        }
        let mut cluster = first;
        let mut visited = HashSet::new();
        loop {
            if !valid(cluster) {
                return Err(invalid(format!("cluster {cluster} is outside the heap")));
            }
            if !visited.insert(cluster) {
                return Err(invalid("a cluster chain loops"));
            }
            clusters.push(cluster);
            if needed.is_some_and(|needed| clusters.len() as u64 == needed) {
                return Ok(clusters);
            }
            let next = self.fat[cluster as usize];
            if next >= 0xFFFF_FFF8 {
                return match needed {
                    Some(_) => Err(invalid("a cluster chain ends before its file")),
                    None => Ok(clusters),
                };
            }
            cluster = next;
        }
    }

    fn offset(&self, cluster: u32) -> u64 {
        self.heap + (cluster as u64 - 2) * self.cluster
    }

    /// `length` bytes from `clusters`, as extents merging adjacent clusters.
    fn extents(&self, clusters: &[u32], length: u64) -> Vec<(u64, u64)> {
        let mut extents: Vec<(u64, u64)> = vec![];
        let mut left = length;
        for &cluster in clusters {
            if left == 0 {
                break;
            }
            let take = left.min(self.cluster);
            let offset = self.offset(cluster);
            match extents.last_mut() {
                Some((start, len)) if *start + *len == offset => *len += take,
                _ => extents.push((offset, take)),
            }
            left -= take;
        }
        extents
    }
}

/// Every file of the exFAT file system `size` bytes long at `offset` in
/// `reader`, in directory order, depth first.
pub fn files<R: Read + Seek>(reader: &mut R, offset: u64, size: u64) -> io::Result<Vec<File>> {
    Ok(list(reader, offset, size, false)?.files)
}

/// Like [`files`], also following uninitialised allocations and rejecting
/// shared clusters before a writer can overwrite another file or directory.
pub fn allocations<R: Read + Seek>(
    reader: &mut R,
    offset: u64,
    size: u64,
) -> io::Result<Vec<Allocation>> {
    Ok(list(reader, offset, size, true)?
        .allocations
        .expect("requested"))
}

fn list<R: Read + Seek>(
    reader: &mut R,
    offset: u64,
    size: u64,
    allocate: bool,
) -> io::Result<Walk> {
    let mut boot = [0u8; 512];
    read_at(reader, offset, &mut boot)?;
    if &boot[3..11] != b"EXFAT   " {
        return Err(invalid("not an exFAT file system"));
    }
    let u32_at = |at: usize| u32::from_le_bytes(boot[at..at + 4].try_into().unwrap());
    let (sector_shift, cluster_shift) = (boot[0x6C], boot[0x6D]);
    if !(9..=12).contains(&sector_shift) || sector_shift as u32 + cluster_shift as u32 > 25 {
        return Err(invalid("an exFAT sector or cluster size out of range"));
    }
    let sector = 1u64 << sector_shift;
    let cluster = sector << cluster_shift;
    let fat_offset = u32_at(0x50) as u64 * sector;
    let heap = u32_at(0x58) as u64 * sector;
    let count = u32_at(0x5C);
    let root = u32_at(0x60);
    let fat_bytes = (count as u64 + 2) * 4;
    if fat_offset + fat_bytes > size || heap + count as u64 * cluster > size {
        return Err(invalid("an exFAT FAT or cluster heap past its partition"));
    }
    if count > MAX_CLUSTERS {
        return Err(invalid("too many exFAT clusters"));
    }
    if allocate
        && (root < 2 || boot[0x6E] != 1 || fat_offset < sector || heap < fat_offset + fat_bytes)
    {
        return Err(invalid("unsupported exFAT allocation layout"));
    }
    let mut raw = vec![0u8; fat_bytes as usize];
    read_at(reader, offset + fat_offset, &mut raw)?;
    let fat = raw
        .as_chunks::<4>()
        .0
        .iter()
        .map(|entry| u32::from_le_bytes(*entry))
        .collect();
    let volume = Volume {
        size,
        cluster,
        heap,
        count,
        fat,
    };
    let mut walk_state = Walk {
        seen: HashSet::new(),
        directory_bytes_left: MAX_DIRECTORY_BYTES,
        listing_bytes_left: MAX_LISTING_BYTES,
        files: Vec::new(),
        allocations: allocate.then(Vec::new),
    };
    // the root alone has no stream entry: its chain is the FAT's
    let clusters = volume.clusters(root, false, None)?;
    walk(reader, offset, &volume, &clusters, "", 0, &mut walk_state)?;
    Ok(walk_state)
}

fn walk<R: Read + Seek>(
    reader: &mut R,
    offset: u64,
    volume: &Volume,
    clusters: &[u32],
    prefix: &str,
    depth: usize,
    state: &mut Walk,
) -> io::Result<()> {
    if depth > DEPTH
        || clusters
            .first()
            .is_some_and(|&first| !state.seen.insert(first))
    {
        return Err(invalid("exFAT directories loop"));
    }
    if state.allocations.is_some() && clusters.iter().skip(1).any(|&c| !state.seen.insert(c)) {
        return Err(invalid("overlapping exFAT directories"));
    }
    let position = |index: usize| {
        let byte = index * ENTRY;
        volume.offset(clusters[byte / volume.cluster as usize]) + (byte as u64 % volume.cluster)
    };
    // Both factors are bounded above, but their product may exceed usize
    // on a 32-bit host. Check it before narrowing or allocating.
    let bytes = clusters.len() as u64 * volume.cluster;
    state.directory_bytes_left = state
        .directory_bytes_left
        .checked_sub(bytes)
        .ok_or_else(|| invalid("exFAT directories too large"))?;
    let mut entries = vec![0u8; bytes as usize];
    for (i, &cluster) in clusters.iter().enumerate() {
        let at = i * volume.cluster as usize;
        read_at(
            reader,
            offset + volume.offset(cluster),
            &mut entries[at..at + volume.cluster as usize],
        )?;
    }
    let entry = |i: usize| &entries[i * ENTRY..(i + 1) * ENTRY];
    let total = entries.len() / ENTRY;
    let mut i = 0;
    while i < total {
        let kind = entry(i)[0];
        if kind == 0 {
            break;
        }
        // The root allocation bitmap and up-case table own clusters too.
        if state.allocations.is_some() && depth == 0 && matches!(kind, 0x81 | 0x82) {
            let first = u32::from_le_bytes(entry(i)[20..24].try_into().unwrap());
            let size = u64::from_le_bytes(entry(i)[24..32].try_into().unwrap());
            if first < 2
                || size == 0
                || size > volume.size
                || volume
                    .clusters(first, false, Some(size))?
                    .iter()
                    .any(|&c| !state.seen.insert(c))
            {
                return Err(invalid("invalid exFAT system file clusters"));
            }
        }
        if kind != FILE {
            i += 1;
            continue;
        }
        let secondary = entry(i)[1] as usize;
        let attributes = u16::from_le_bytes([entry(i)[4], entry(i)[5]]);
        if secondary < 2 || i + secondary >= total || entry(i + 1)[0] != STREAM {
            return Err(invalid(format!("a malformed exFAT entry in {prefix:?}")));
        }
        let stream = entry(i + 1);
        let contiguous = stream[1] & NO_FAT_CHAIN != 0;
        let name_length = stream[3] as usize;
        let valid = u64::from_le_bytes(stream[8..16].try_into().unwrap());
        let start = u32::from_le_bytes(stream[0x14..0x18].try_into().unwrap());
        let size = u64::from_le_bytes(stream[0x18..0x20].try_into().unwrap());
        let mut name = vec![];
        for j in i + 2..=i + secondary {
            if entry(j)[0] != NAME {
                return Err(invalid(format!("a malformed exFAT name in {prefix:?}")));
            }
            name.extend(
                entry(j)[2..]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|unit| u16::from_le_bytes(*unit)),
            );
        }
        name.truncate(name_length);
        let name = String::from_utf16(&name)
            .map_err(|_| invalid(format!("an exFAT name that is not UTF-16 in {prefix:?}")))?;
        if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\']) {
            return Err(invalid(format!(
                "an unsafe exFAT name {name:?} in {prefix:?}"
            )));
        }
        let path = if prefix.is_empty() {
            name
        } else {
            format!("{prefix}/{name}")
        };
        // Count directory paths too: the tree can retain every prefix.
        state.listing_bytes_left = state
            .listing_bytes_left
            .checked_sub(size_of::<File>() + path.len())
            .ok_or_else(|| invalid("exFAT file listing too large"))?;
        if attributes & DIRECTORY != 0 {
            let clusters = volume.clusters(start, contiguous, Some(size))?;
            walk(reader, offset, volume, &clusters, &path, depth + 1, state)?;
        } else {
            if valid > size || (valid > 0 && start == 0) {
                return Err(invalid(format!("{path:?} holds more than its clusters")));
            }
            // a file's zeros past its valid data are written out: bound them
            // by the partition, not by the field
            if size > volume.size {
                return Err(invalid(format!(
                    "{path:?} is {size} bytes, past its partition's {}",
                    volume.size
                )));
            }
            let length = if state.allocations.is_some() {
                size
            } else {
                valid
            };
            let chain = volume.clusters(start, contiguous, Some(length))?;
            let extents = volume.extents(&chain, valid);
            state.listing_bytes_left = state
                .listing_bytes_left
                .checked_sub(size_of_val(extents.as_slice()))
                .ok_or_else(|| invalid("exFAT file listing too large"))?;
            let file = File {
                extents,
                path,
                size,
                valid,
            };
            if let Some(allocations) = &mut state.allocations {
                if (size > 0 && chain.is_empty()) || chain.iter().any(|&c| !state.seen.insert(c)) {
                    return Err(invalid("missing or shared exFAT file clusters"));
                }
                let set = &entries[i * ENTRY..(i + 1 + secondary) * ENTRY];
                let runs = volume.extents(&chain, chain.len() as u64 * volume.cluster);
                state.listing_bytes_left = state
                    .listing_bytes_left
                    .checked_sub(size_of::<Allocation>() + set.len() + size_of_val(runs.as_slice()))
                    .ok_or_else(|| invalid("exFAT allocation listing too large"))?;
                allocations.push(Allocation {
                    file,
                    primary: position(i),
                    stream: position(i + 1),
                    entries: set.to_vec(),
                    cluster: volume.cluster,
                    runs,
                });
            } else {
                state.files.push(file);
            }
        }
        i += 1 + secondary;
    }
    state.directory_bytes_left += bytes;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn oversized_tables_and_directories_are_refused_before_reading_them() {
        let mut bytes = vec![0; 1024];
        bytes[3..11].copy_from_slice(b"EXFAT   ");
        bytes[0x6C] = 9;
        bytes[0x50..0x54].copy_from_slice(&1u32.to_le_bytes());
        bytes[0x5C..0x60].copy_from_slice(&(MAX_CLUSTERS + 1).to_le_bytes());
        let parse = |bytes: &[u8]| files(&mut io::Cursor::new(bytes), 0, 1 << 40).unwrap_err();
        assert_eq!(parse(&bytes).to_string(), "too many exFAT clusters");

        // Two 32 MiB clusters in the root, with only the boot sector and FAT present.
        bytes[0x6D] = 16;
        bytes[0x5C..0x60].copy_from_slice(&2u32.to_le_bytes());
        bytes[0x60..0x64].copy_from_slice(&2u32.to_le_bytes());
        bytes[520..524].copy_from_slice(&3u32.to_le_bytes());
        bytes[524..528].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(parse(&bytes).to_string(), "exFAT directories too large");
    }

    #[test]
    fn a_looping_chain_is_refused_before_its_length() {
        let mut fat = vec![0xFFFF_FFFF; 16];
        fat[9] = 11;
        fat[11] = 9;
        let volume = Volume {
            size: 16 * 512,
            cluster: 512,
            heap: 0,
            count: 14,
            fat,
        };
        // 9 → 11 → 9 reaches three clusters long before it outgrows the heap
        assert!(volume.clusters(9, false, Some(3 * 512)).is_err());
        assert_eq!(volume.clusters(9, false, Some(2 * 512)).unwrap(), [9, 11]);
    }
}
