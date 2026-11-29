// SPDX-License-Identifier: MIT OR Apache-2.0
//! A PlayStation 3 PKG as the PlayStation Network serves it: a raw header,
//! a data region encrypted with AES-128-CTR under a constant key of the
//! format and the IV the header carries, and a raw trailer. Decrypting the
//! region and encrypting it back is the identity, CTR being its own inverse,
//! and a read need not start where a block does: the keystream at any offset
//! follows from the IV and the offset alone.

use std::io::{Error, ErrorKind, Result};

use aes::Aes128;
use aes::cipher::{Block, BlockCipherEncrypt, KeyInit};

fn invalid(what: String) -> Error {
    Error::new(ErrorKind::InvalidData, what)
}

/// What a PKG starts with.
pub const MAGIC: [u8; 4] = [0x7F, b'P', b'K', b'G'];
/// The revision every retail package carries.
pub const REVISION_RETAIL: u16 = 0x8000;
/// The package type of a PlayStation 3 one.
pub const TYPE_PS3: u16 = 1;
/// The digests a package ends with, after its data region and whatever
/// filler its packer put between the two.
pub const TRAILER: usize = 96;
/// The name the key of a retail package goes by, which a reader resolves
/// from its built-in constants: `keyreq` in an ORE names it, the object
/// carries no key.
pub const KEY_NAME: &str = "ps3-pkg-retail";

/// The key of every retail PlayStation 3 package: a constant of the format,
/// in the public domain, the same for all of them. Published as
/// `ps3_gpkg_key` (extracted from `nas_plugin.sprx`), RPCS3's `PKG_AES_KEY`
/// and webMAN's `NP_gpkg_key`.
pub const RETAIL_KEY: [u8; 16] = [
    0x2E, 0x7B, 0x71, 0xD7, 0xC9, 0xC9, 0xA1, 0x4E, 0xA3, 0x22, 0x1F, 0x18, 0x88, 0x28, 0xB8, 0xF8,
];

/// The constant a `keyreq` name resolves to, from the constants of the
/// format the code ships: the retail PKG key, and nothing else. A reader
/// resolves these before any keyring.
pub fn built_in(name: &str) -> Result<[u8; 16]> {
    match name {
        KEY_NAME => Ok(RETAIL_KEY),
        other => Err(invalid(format!("no built-in key named {other}"))),
    }
}

/// The first bytes of a package, as its header lays them out: everything
/// up to the data offset, which lies raw in the ORE, and the IV its data
/// region is decrypted with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// 0x8000 retail, 0x0000 debug.
    pub revision: u16,
    /// 1 for a PlayStation 3 package.
    pub ptype: u16,
    /// Where the metadata entries lie, in the header, and how many.
    pub metadata_offset: u32,
    pub metadata_count: u32,
    pub metadata_size: u32,
    /// The items of the data region.
    pub item_count: u32,
    /// The size of the whole package.
    pub total_size: u64,
    /// The data region: where it starts, how long it is, encrypted as is.
    pub data_offset: u64,
    pub data_size: u64,
    /// The content ID, as the CDN named the entry, zero-padded.
    pub content_id: [u8; 36],
    /// The package's digest, beside the IV.
    pub digest: [u8; 16],
    /// The IV of the data region, at 0x70.
    pub iv: [u8; 16],
}

impl Header {
    /// The header of `bytes`, the first bytes of a package: at least to
    /// 0x80. Refuses anything that is not one, or whose fields do not add
    /// up, which is how an unknown revision or type, a debug package among
    /// them, is told: those are stored raw.
    pub fn parse(bytes: &[u8]) -> Result<Header> {
        if bytes.len() < 0x80 {
            return Err(invalid("a package shorter than its header".into()));
        }
        if bytes[..4] != MAGIC {
            return Err(invalid(format!("a package starting {:02x?}", &bytes[..4])));
        }
        let be16 = |at: usize| u16::from_be_bytes(bytes[at..at + 2].try_into().unwrap());
        let be32 = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
        let be64 = |at: usize| u64::from_be_bytes(bytes[at..at + 8].try_into().unwrap());
        let header = Header {
            revision: be16(4),
            ptype: be16(6),
            metadata_offset: be32(0x08),
            metadata_count: be32(0x0C),
            metadata_size: be32(0x10),
            item_count: be32(0x14),
            total_size: be64(0x18),
            data_offset: be64(0x20),
            data_size: be64(0x28),
            content_id: bytes[0x30..0x54].try_into().unwrap(),
            digest: bytes[0x60..0x70].try_into().unwrap(),
            iv: bytes[0x70..0x80].try_into().unwrap(),
        };
        let metadata_end = u64::from(header.metadata_offset) + u64::from(header.metadata_size);
        if header.data_offset < 0x80
            || metadata_end > header.data_offset
            || header
                .data_offset
                .checked_add(header.data_size)
                .and_then(|end| end.checked_add(TRAILER as u64))
                .filter(|end| *end <= header.total_size)
                .is_none()
        {
            return Err(invalid(
                "a package header whose fields do not add up".into(),
            ));
        }
        Ok(header)
    }

    /// Whether the data region opens with the retail key: a retail
    /// revision, a PlayStation 3 package. Anything else, a debug package
    /// among them, is stored as it is.
    pub fn retail(&self) -> bool {
        self.revision == REVISION_RETAIL && self.ptype == TYPE_PS3
    }

    /// The content ID, as text: the zero-padded name the CDN gave it.
    pub fn content_id(&self) -> &str {
        let end = self
            .content_id
            .iter()
            .position(|&b| b == 0)
            .unwrap_or(self.content_id.len());
        std::str::from_utf8(&self.content_id[..end]).unwrap_or("")
    }
}

/// The metadata entries of a header region, as the header counts them: each
/// an id and a size, 8 bytes, then its data inline, as a PUP's are and as
/// every working PKG reader parses them. Ids 1, 2 and 3 are the DRM type,
/// the content type and the flags. Neither they nor the items take part in
/// how the ORE stores a package: the item table lies in the stored stream,
/// where chunking finds it wherever it goes. The inner layer, when it
/// opens, is what will want them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Metadata<'a> {
    pub id: u32,
    pub bytes: &'a [u8],
}

pub fn metadata<'a>(header: &Header, region: &'a [u8]) -> Result<Vec<Metadata<'a>>> {
    let be32 = |bytes: &[u8], at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    let mut at = header.metadata_offset as usize;
    // each entry takes 8 bytes at least: a count the region cannot hold
    // fails at its first missing entry, not at the allocation
    let mut out = Vec::with_capacity((header.metadata_count as usize).min(region.len() / 8));
    for i in 0..header.metadata_count as usize {
        if at + 8 > region.len() {
            return Err(invalid(format!(
                "metadata entry {i} starts past a header region of {}",
                region.len()
            )));
        }
        let size = be32(region, at + 4) as usize;
        let range = at + 8..at + 8 + size;
        let bytes = region
            .get(range.clone())
            .ok_or_else(|| invalid(format!("metadata entry {} points at {range:?}", i + 1)))?;
        out.push(Metadata {
            id: be32(region, at),
            bytes,
        });
        at += 8 + size;
    }
    Ok(out)
}

/// One item of the data region: where its name and its bytes lie within
/// the region, and its flags.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub name: String,
    pub offset: u64,
    pub size: u64,
    pub flags: u32,
}

/// The item table of a decrypted data region, as the header counts its
/// items: 32 bytes an item, the offsets relative to the region.
pub fn items(header: &Header, region: &[u8]) -> Result<Vec<Item>> {
    let count = header.item_count as usize;
    if count * 32 > region.len() {
        return Err(invalid(format!(
            "{count} items past a data region of {}",
            region.len()
        )));
    }
    let be32 = |bytes: &[u8], at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
    let be64 = |bytes: &[u8], at: usize| u64::from_be_bytes(bytes[at..at + 8].try_into().unwrap());
    (0..count)
        .map(|i| {
            let entry = &region[i * 32..(i + 1) * 32];
            let (name_at, name_size) = (be32(entry, 0) as usize, be32(entry, 4) as usize);
            let (offset, size) = (be64(entry, 8), be64(entry, 16));
            let name = region
                .get(name_at..name_at + name_size)
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
                .ok_or_else(|| invalid(format!("item {} names itself past the region", i + 1)))?;
            region
                .get(offset as usize..offset as usize + size as usize)
                .ok_or_else(|| invalid(format!("item {} lies past the region", i + 1)))?;
            Ok(Item {
                name: name.trim_end_matches('\0').to_string(),
                offset,
                size,
                flags: be32(entry, 24),
            })
        })
        .collect()
}

/// Whether `key` opens the data region whose first bytes, as served, are
/// `served`: its first item, decrypted, names itself after the item table
/// and lies within the region, which another key's keystream leaves it
/// doing but by chance. Decrypting and encrypting back proves nothing, CTR
/// being its own inverse under any key: the item table is what tells. A
/// region of no items has nothing to tell by and is taken as opened.
pub fn opens(header: &Header, key: &[u8; 16], served: &[u8]) -> bool {
    if header.item_count == 0 {
        return true;
    }
    let Some(entry) = served.first_chunk::<32>() else {
        return false;
    };
    let mut entry = *entry;
    Crypt::new(key, &header.iv).crypt(0, &mut entry);
    let be32 = |at: usize| u64::from(u32::from_be_bytes(entry[at..at + 4].try_into().unwrap()));
    let be64 = |at: usize| u64::from_be_bytes(entry[at..at + 8].try_into().unwrap());
    let within = |at: u64, len: u64| {
        at.checked_add(len)
            .is_some_and(|end| end <= header.data_size)
    };
    be32(0) >= u64::from(header.item_count) * 32
        && within(be32(0), be32(4))
        && within(be64(8), be64(16))
}

/// The outer layer of a retail package: AES-128-CTR, the counter at offset
/// *o* of the region the IV plus *o*/16 as a 128-bit big-endian integer.
/// Decryption and encryption are one operation: the keystream depends on
/// the key, the IV and the offset alone, so a reader puts the encryption
/// back from wherever a read starts.
pub struct Crypt {
    cipher: Aes128,
    iv: u128,
}

/// Keystream blocks generated at a time, as the disc's CBC does its sector.
const BATCH: usize = 64;

impl Crypt {
    pub fn new(key: &[u8; 16], iv: &[u8; 16]) -> Crypt {
        Crypt {
            cipher: Aes128::new(key.into()),
            iv: u128::from_be_bytes(*iv),
        }
    }

    /// The keystream block of the region's bytes `block` and on: its
    /// counter, the IV plus `block`, big endian.
    fn counter(&self, block: u128) -> [u8; 16] {
        (self.iv.wrapping_add(block)).to_be_bytes()
    }

    /// XOR `buf`, the region's bytes from `offset`, with its keystream:
    /// decrypted where it was encrypted, and the other way round.
    pub fn crypt(&self, offset: u64, buf: &mut [u8]) {
        let mut at = 0usize;
        let mut block = (offset / 16) as u128;
        // a read that starts mid-block takes what is left of that one first
        let mid = (offset % 16) as usize;
        if mid > 0 && !buf.is_empty() {
            let n = (16 - mid).min(buf.len());
            let mut counter = Block::<Aes128>::from(self.counter(block));
            self.cipher.encrypt_block(&mut counter);
            for i in 0..n {
                buf[i] ^= counter[mid + i];
            }
            at += n;
            block += 1;
        }
        // the whole blocks in batches: counters to a scratch, encrypted
        // there, XORed across; the destination keeps its bytes meanwhile
        let mut batch = [Block::<Aes128>::default(); BATCH];
        let (blocks, tail) = buf[at..].as_chunks_mut::<16>();
        for chunk in blocks.chunks_mut(BATCH) {
            let n = chunk.len();
            for (i, counter) in batch[..n].iter_mut().enumerate() {
                *counter = self.counter(block + i as u128).into();
            }
            self.cipher.encrypt_blocks(&mut batch[..n]);
            for (bytes, key) in chunk.iter_mut().zip(&batch[..n]) {
                for (byte, key) in bytes.iter_mut().zip(key) {
                    *byte ^= key;
                }
            }
            block += chunk.len() as u128;
        }
        // and one block more, if the read ends mid-block too
        if !tail.is_empty() {
            let mut counter = Block::<Aes128>::from(self.counter(block));
            self.cipher.encrypt_block(&mut counter);
            tail.iter_mut()
                .zip(counter)
                .for_each(|(byte, key)| *byte ^= key);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header_bytes(revision: u16, ptype: u16) -> Vec<u8> {
        let mut bytes = vec![0; 0x80];
        bytes[..4].copy_from_slice(&MAGIC);
        bytes[4..6].copy_from_slice(&revision.to_be_bytes());
        bytes[6..8].copy_from_slice(&ptype.to_be_bytes());
        // three items, for the item table's sake
        bytes[0x14..0x18].copy_from_slice(&3u32.to_be_bytes());
        bytes[0x18..0x20].copy_from_slice(&1072u64.to_be_bytes());
        bytes[0x20..0x28].copy_from_slice(&0x80u64.to_be_bytes());
        bytes[0x28..0x30].copy_from_slice(&848u64.to_be_bytes());
        bytes
    }

    #[test]
    fn a_retail_header_reads_and_says_retail() {
        let header = Header::parse(&header_bytes(REVISION_RETAIL, TYPE_PS3)).unwrap();
        assert!(header.retail());
        assert_eq!(header.data_offset, 0x80);
        assert_eq!(header.data_size, 848);
        // 848 of data, a 96-byte trailer, 1024 in all
        assert_eq!(
            header.total_size,
            header.data_offset + header.data_size + 96
        );
    }

    #[test]
    fn a_debug_or_unknown_package_is_not_retail() {
        assert!(
            !Header::parse(&header_bytes(0x0000, TYPE_PS3))
                .unwrap()
                .retail()
        );
        assert!(
            !Header::parse(&header_bytes(REVISION_RETAIL, 2))
                .unwrap()
                .retail()
        );
    }

    #[test]
    fn headers_that_are_not_ones_are_refused() {
        assert!(Header::parse(&[0; 0x80]).is_err());
        assert!(Header::parse(&header_bytes(REVISION_RETAIL, TYPE_PS3)[..0x7F]).is_err());
        // a data region that runs past the package with its trailer
        let mut bytes = header_bytes(REVISION_RETAIL, TYPE_PS3);
        bytes[0x28..0x30].copy_from_slice(&900u64.to_be_bytes());
        assert!(Header::parse(&bytes).is_err());
    }

    #[test]
    fn the_keystream_crypts_back_to_what_it_crypts_from() {
        let crypt = Crypt::new(&[7; 16], &[0x0F; 16]);
        let plain: Vec<u8> = (0..4200).map(|i| (i * 31 % 251) as u8).collect();
        let mut crypted = plain.clone();
        crypt.crypt(0, &mut crypted);
        assert_ne!(crypted, plain);
        crypt.crypt(0, &mut crypted);
        assert_eq!(crypted, plain);
    }

    #[test]
    fn the_keystream_at_an_offset_is_the_keystream_at_that_offset() {
        // reading from anywhere, whole, mid-block or past a batch, gives
        // the same bytes as reading the lot: the counter is IV plus offset
        let crypt = Crypt::new(
            &[1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16],
            &[0; 16],
        );
        let whole: Vec<u8> = (0..(BATCH * 16 + 300)).map(|i| (i % 253) as u8).collect();
        let mut baseline = whole.clone();
        crypt.crypt(0, &mut baseline);
        for (offset, len) in [
            (0usize, 16usize),
            (1, 15),
            (15, 1),
            (16, 16),
            (3, 40),
            (100, BATCH * 16),
            (BATCH * 16 - 1, 33),
        ] {
            let mut part = whole[offset..offset + len].to_vec();
            crypt.crypt(offset as u64, &mut part);
            assert_eq!(part, &baseline[offset..offset + len], "at {offset}+{len}");
        }
    }

    #[test]
    fn a_keystream_block_follows_the_counter_it_promises() {
        // the block at offset 0 is AES of the IV itself, and at 16 of the
        // IV plus one, big endian: checked against a lone AES block
        let key = [0x2B; 16];
        let iv = [
            0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF,
            0xFF, 0xF0,
        ];
        let crypt = Crypt::new(&key, &iv);
        let mut at_zero = [0u8; 16];
        crypt.crypt(0, &mut at_zero);
        let cipher = Aes128::new((&key).into());
        let expect = |counter: u128| {
            let mut block = Block::<Aes128>::from(counter.to_be_bytes());
            cipher.encrypt_block(&mut block);
            block
        };
        assert_eq!(at_zero, *expect(u128::from_be_bytes(iv)));
        // and the one past it wraps the whole 128-bit counter
        let mut at_16 = [0u8; 16];
        crypt.crypt(16, &mut at_16);
        assert_eq!(at_16, *expect(u128::from_be_bytes(iv) + 1));
    }

    #[test]
    fn items_and_metadata_read_back_what_was_written() {
        let header = Header::parse(&header_bytes(REVISION_RETAIL, TYPE_PS3)).unwrap();
        // three items and two names in a region, each item's bytes after
        let mut region = vec![0; 32 * 3];
        region.extend_from_slice(b"PARAM.SFO\0");
        region.extend_from_slice(b"USRDIR/EBOOT.BIN\0");
        let names = 32 * 3;
        let (a, b) = (names + 27, names + 91);
        region.extend_from_slice(&[1; 64]);
        region.extend_from_slice(&[2; 96]);
        let mut entry = |i: usize, name_at: usize, name_len: usize, at: usize, size: usize| {
            region[i * 32..i * 32 + 4].copy_from_slice(&(name_at as u32).to_be_bytes());
            region[i * 32 + 4..i * 32 + 8].copy_from_slice(&(name_len as u32).to_be_bytes());
            region[i * 32 + 8..i * 32 + 16].copy_from_slice(&(at as u64).to_be_bytes());
            region[i * 32 + 16..i * 32 + 24].copy_from_slice(&(size as u64).to_be_bytes());
            region[i * 32 + 24..i * 32 + 28].copy_from_slice(&0x40000000u32.to_be_bytes());
        };
        entry(0, names, 10, a, 64);
        entry(1, names + 10, 17, b, 96);
        entry(2, names, 10, a + 32, 16);
        let parsed = items(&header, &region).unwrap();
        assert_eq!(parsed[0].name, "PARAM.SFO");
        assert_eq!(parsed[1].name, "USRDIR/EBOOT.BIN");
        assert_eq!(parsed[2].offset, (a + 32) as u64);
        assert_eq!(parsed[1].flags, 0x40000000);
        // an item past the region is refused
        assert!(items(&header, &region[..200]).is_err());
        // metadata: two TLV entries at 0x80, each an id and a size with
        // its data inline; the data region moves past them and the
        // package with it
        let mut head = header_bytes(REVISION_RETAIL, TYPE_PS3);
        head[0x08..0x0C].copy_from_slice(&0x80u32.to_be_bytes());
        head[0x0C..0x10].copy_from_slice(&2u32.to_be_bytes());
        head[0x10..0x14].copy_from_slice(&0x18u32.to_be_bytes());
        head[0x18..0x20].copy_from_slice(&1100u64.to_be_bytes());
        head[0x20..0x28].copy_from_slice(&0x98u64.to_be_bytes());
        head.resize(0x98, 0);
        head[0x80..0x84].copy_from_slice(&1u32.to_be_bytes());
        head[0x84..0x88].copy_from_slice(&4u32.to_be_bytes());
        head[0x88..0x8C].copy_from_slice(&[0, 0, 0, 3]);
        head[0x8C..0x90].copy_from_slice(&2u32.to_be_bytes());
        head[0x90..0x94].copy_from_slice(&4u32.to_be_bytes());
        head[0x94..0x98].copy_from_slice(&[0, 0, 0, 5]);
        let header = Header::parse(&head).unwrap();
        let entries = metadata(&header, &head).unwrap();
        assert_eq!(entries[0].id, 1);
        assert_eq!(entries[0].bytes, [0, 0, 0, 3]);
        assert_eq!(entries[1].id, 2);
        assert_eq!(entries[1].bytes, [0, 0, 0, 5]);
        // an entry whose data runs past the region is refused
        head[0x84..0x88].copy_from_slice(&8u32.to_be_bytes());
        let header = Header::parse(&head).unwrap();
        assert!(metadata(&header, &head).is_err());
    }

    #[test]
    fn a_region_ending_near_the_top_of_u64_is_refused_not_wrapped() {
        // offset and size add up without overflowing, the trailer after
        // them would not
        let mut bytes = header_bytes(REVISION_RETAIL, TYPE_PS3);
        bytes[0x18..0x20].copy_from_slice(&u64::MAX.to_be_bytes());
        bytes[0x28..0x30].copy_from_slice(&(u64::MAX - 0x80 - 10).to_be_bytes());
        assert!(Header::parse(&bytes).is_err());
    }

    #[test]
    fn a_metadata_count_the_region_cannot_hold_fails_without_allocating_it() {
        let mut head = header_bytes(REVISION_RETAIL, TYPE_PS3);
        head[0x08..0x0C].copy_from_slice(&0x80u32.to_be_bytes());
        head[0x0C..0x10].copy_from_slice(&u32::MAX.to_be_bytes());
        let header = Header::parse(&head).unwrap();
        assert!(metadata(&header, &head).is_err());
    }

    #[test]
    fn only_the_right_key_opens_a_region() {
        let header = Header::parse(&header_bytes(REVISION_RETAIL, TYPE_PS3)).unwrap();
        // a first item named right after the table of three, lying inside
        // the 848 bytes of the region
        let mut region = vec![0; 32];
        region[0..4].copy_from_slice(&96u32.to_be_bytes());
        region[4..8].copy_from_slice(&10u32.to_be_bytes());
        region[8..16].copy_from_slice(&128u64.to_be_bytes());
        region[16..24].copy_from_slice(&64u64.to_be_bytes());
        Crypt::new(&RETAIL_KEY, &header.iv).crypt(0, &mut region);
        assert!(opens(&header, &RETAIL_KEY, &region));
        assert!(!opens(&header, &[0x11; 16], &region));
        // too few bytes to tell by
        assert!(!opens(&header, &RETAIL_KEY, &region[..31]));
    }
}
