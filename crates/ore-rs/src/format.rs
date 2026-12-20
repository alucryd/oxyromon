// SPDX-License-Identifier: MIT OR Apache-2.0
//! The container: header, chunk envelope, index records and metadata, as
//! the format specification lays them out and its GameCube and Wii profile
//! specialises them.
//!
//! Integers are big endian; `uvarint` is unsigned LEB128.

use serde::{Deserialize, Serialize};

use super::error::{Error, Result};

pub const MAGIC: [u8; 4] = *b"ORE1";
pub const SPEC_VERSION: u16 = 1;
pub const HEADER_LEN: usize = 192;
pub const ENVELOPE_MAGIC: [u8; 2] = *b"OC";

pub const REQ_VARIABLE_CHUNKS: u32 = 1 << 0;
/// The object's chunks lie in a store, which its metadata names.
pub const REQ_LIBRARY: u32 = 1 << 1;
pub const REQ_SOLID_GROUPS: u32 = 1 << 5;
/// Every required flag this reader understands.
const REQ_KNOWN: u32 = REQ_VARIABLE_CHUNKS | REQ_LIBRARY | REQ_SOLID_GROUPS;

pub const INDEX_FLAT: u8 = 0;
pub const INDEX_LIBRARY: u8 = 2;

/// A file taken whole, as a DAT hashes it: a floppy's image, an FDS
/// disk's or an IPF.
pub const MEDIA_ROM_FLAT: u16 = 16;
/// A cartridge's ROM, as a ROM dump holds it.
pub const MEDIA_ROM_CARTRIDGE: u16 = 17;
pub const MEDIA_CD_2352: u16 = 32;
pub const MEDIA_CD_MIXED: u16 = 33;
/// A GD-ROM: a CD's single-density area, then its high-density area at
/// sector 45,000, of 2352-byte sectors as a CD's.
pub const MEDIA_GD_ROM: u16 = 48;
pub const MEDIA_DVD_2048: u16 = 64;
/// A game card's dump, as its DAT lists it: a PS Vita card whole, its image
/// alone, or its image behind a PSV or VCI header.
pub const MEDIA_GAMECARD: u16 = 96;
/// A title as a CDN delivers it, its files: a Wii U eShop game, update or
/// DLC as a NUS folder.
pub const MEDIA_CDN_TITLE: u16 = 97;
/// A PlayStation Network package: a PKG with its data region stored
/// decrypted, and its license as a second member when there is one.
pub const MEDIA_PSN_PACKAGE: u16 = 98;

/// Index record kinds.
pub const KIND_ZERO: u8 = 2;
pub const KIND_GENERATED: u8 = 4;
pub const KIND_DEDUP: u8 = 5;
pub const KIND_SOLID: u8 = 7;
/// A chunk of the store, by its id.
pub const KIND_STORE: u8 = 9;

/// The GameCube and Wii padding generator.
pub const GEN_GC_WII_FILLER: u8 = 4;
/// One byte repeated, the byte its payload: a ROM's padding.
pub const GEN_FILL: u8 = 5;
/// The filler of an Xbox disc mastered before layout tool 4831.
pub const GEN_XBOX_FILLER: u8 = 7;

/// Bounds a hostile file cannot push a reader past.
pub const GROUP_MAX: u64 = 16 << 20;
pub const META_MAX: u64 = 16 << 20;

/// The codec a group is compressed with, by its spec id.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    /// Zstandard, level 19, its window the group's size.
    #[default]
    Zstd,
    /// LZMA2, preset 9, its dictionary the group's size.
    Lzma2,
    /// FLAC, level 8, for CD audio: a group is its PCM, 16-bit stereo at
    /// 44.1 kHz, in frames of 4,704 samples, 8 sectors.
    Flac,
    /// XA ADPCM, for CD-ROM XA audio sectors: a group is records of a
    /// sector's subheader and data, coded as `xa.rs` says.
    Xa,
    /// STR video, for CD-ROM XA video sectors: a group is video sectors'
    /// data, coded as `video.rs` says.
    Str,
    /// SPU ADPCM, for PlayStation 2 `VAGp` audio: a group is 16-byte
    /// blocks, coded as `vag.rs` says.
    Vag,
    /// 16-bit PCM, for PlayStation 2 audio: a group is its samples, mono,
    /// stereo, or stereo interleaved 512 bytes a channel, de-interleaved
    /// into FLAC frames.
    Pcm,
}

impl Codec {
    pub fn id(self) -> u8 {
        match self {
            Self::Zstd => 2,
            Self::Lzma2 => 8,
            Self::Flac => 6,
            Self::Xa => 9,
            Self::Str => 10,
            Self::Vag => 11,
            Self::Pcm => 12,
        }
    }

    pub fn from_id(id: u8) -> Result<Self> {
        match id {
            2 => Ok(Self::Zstd),
            8 => Ok(Self::Lzma2),
            6 => Ok(Self::Flac),
            9 => Ok(Self::Xa),
            10 => Ok(Self::Str),
            11 => Ok(Self::Vag),
            12 => Ok(Self::Pcm),
            _ => Err(Error::Unsupported(format!("codec {id}"))),
        }
    }
}

/// What an encode is for, which sets the group size.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Profile {
    /// 1 MiB groups: a read decodes little.
    #[default]
    Stream,
    /// 4 MiB groups: smaller, to keep rather than play from.
    Archive,
}

impl Profile {
    pub fn id(self) -> u8 {
        match self {
            Self::Stream => 0,
            Self::Archive => 1,
        }
    }

    pub fn from_id(id: u8) -> Result<Self> {
        match id {
            0 => Ok(Self::Stream),
            1 => Ok(Self::Archive),
            _ => Err(Error::Unsupported(format!("profile {id}"))),
        }
    }

    pub fn group_size(self) -> usize {
        match self {
            Self::Stream => 1 << 20,
            Self::Archive => 4 << 20,
        }
    }
}

/// The fixed header, at offset 0.
#[derive(Debug, Default, Clone)]
pub struct Header {
    /// What a read header declares, the first group following it; a
    /// written one is [`HEADER_LEN`]
    pub header_len: u16,
    pub flags_required: u32,
    pub flags_optional: u32,
    pub profile: u8,
    pub fidelity: u8,
    pub media_class: u16,
    pub index_kind: u8,
    pub logical_size: u64,
    pub chunk_nominal: u32,
    pub chunk_max: u32,
    pub chunk_count: u32,
    pub object_count: u32,
    pub index_offset: u64,
    pub index_len: u64,
    pub index_crc: u32,
    pub meta_offset: u64,
    pub meta_len: u32,
    pub meta_crc: u32,
    pub logical_hash: [u8; 32],
    pub merkle_root: [u8; 32],
    pub params_digest: [u8; 8],
}

impl Header {
    pub fn write(&self) -> [u8; HEADER_LEN] {
        let mut out = [0; HEADER_LEN];
        out[0..4].copy_from_slice(&MAGIC);
        out[4..6].copy_from_slice(&SPEC_VERSION.to_be_bytes());
        out[6..8].copy_from_slice(&(HEADER_LEN as u16).to_be_bytes());
        out[8..12].copy_from_slice(&self.flags_required.to_be_bytes());
        out[12..16].copy_from_slice(&self.flags_optional.to_be_bytes());
        out[16] = self.profile;
        out[17] = self.fidelity;
        out[18..20].copy_from_slice(&self.media_class.to_be_bytes());
        out[20] = self.index_kind;
        out[24..32].copy_from_slice(&self.logical_size.to_be_bytes());
        out[32..36].copy_from_slice(&self.chunk_nominal.to_be_bytes());
        out[36..40].copy_from_slice(&self.chunk_max.to_be_bytes());
        out[40..44].copy_from_slice(&self.chunk_count.to_be_bytes());
        out[44..48].copy_from_slice(&self.object_count.to_be_bytes());
        out[48..56].copy_from_slice(&self.index_offset.to_be_bytes());
        out[56..64].copy_from_slice(&self.index_len.to_be_bytes());
        out[64..68].copy_from_slice(&self.index_crc.to_be_bytes());
        out[72..80].copy_from_slice(&self.meta_offset.to_be_bytes());
        out[80..84].copy_from_slice(&self.meta_len.to_be_bytes());
        out[84..88].copy_from_slice(&self.meta_crc.to_be_bytes());
        out[88..120].copy_from_slice(&self.logical_hash);
        out[120..152].copy_from_slice(&self.merkle_root);
        // Fixity and AUX regions: absent
        out[184..192].copy_from_slice(&self.params_digest);
        out
    }

    pub fn read(bytes: &[u8; HEADER_LEN]) -> Result<Self> {
        // A layout this build does not know changes the magic's digit;
        // additions to this one raise spec_version, which it reads
        if bytes[0..3] == MAGIC[0..3] && bytes[3].is_ascii_digit() && bytes[3] > MAGIC[3] {
            return Err(Error::Unsupported(format!(
                "an ORE of layout {}, newer than this build reads",
                bytes[3] as char
            )));
        }
        if bytes[0..4] != MAGIC {
            return Err(Error::BadMagic {
                expected: "ORE1".into(),
                found: String::from_utf8_lossy(&bytes[0..4]).into_owned(),
            });
        }
        let u16_at = |at: usize| u16::from_be_bytes(bytes[at..at + 2].try_into().unwrap());
        let u32_at = |at: usize| u32::from_be_bytes(bytes[at..at + 4].try_into().unwrap());
        let u64_at = |at: usize| u64::from_be_bytes(bytes[at..at + 8].try_into().unwrap());
        // A later header may be longer: its regions are found by their
        // offsets, its groups after it, and the bytes past these 192 skipped
        if (u16_at(6) as usize) < HEADER_LEN {
            return Err(Error::Unsupported(format!("header of {} bytes", u16_at(6))));
        }
        let header = Self {
            header_len: u16_at(6),
            flags_required: u32_at(8),
            flags_optional: u32_at(12),
            profile: bytes[16],
            fidelity: bytes[17],
            media_class: u16_at(18),
            index_kind: bytes[20],
            logical_size: u64_at(24),
            chunk_nominal: u32_at(32),
            chunk_max: u32_at(36),
            chunk_count: u32_at(40),
            object_count: u32_at(44),
            index_offset: u64_at(48),
            index_len: u64_at(56),
            index_crc: u32_at(64),
            meta_offset: u64_at(72),
            meta_len: u32_at(80),
            meta_crc: u32_at(84),
            logical_hash: bytes[88..120].try_into().unwrap(),
            merkle_root: bytes[120..152].try_into().unwrap(),
            params_digest: bytes[184..192].try_into().unwrap(),
        };
        let unknown = header.flags_required & !REQ_KNOWN;
        if unknown != 0 {
            return Err(Error::Unsupported(format!("required flags {unknown:#x}")));
        }
        if ![
            MEDIA_ROM_FLAT,
            MEDIA_ROM_CARTRIDGE,
            MEDIA_CD_2352,
            MEDIA_CD_MIXED,
            MEDIA_GD_ROM,
            MEDIA_DVD_2048,
            MEDIA_GAMECARD,
            MEDIA_CDN_TITLE,
            MEDIA_PSN_PACKAGE,
        ]
        .contains(&header.media_class)
        {
            return Err(Error::Unsupported(format!(
                "media class {}",
                header.media_class
            )));
        }
        let thin = header.flags_required & REQ_LIBRARY != 0;
        if header.index_kind != if thin { INDEX_LIBRARY } else { INDEX_FLAT }
            || header.object_count != 1
        {
            return Err(Error::Unsupported("files of several objects".into()));
        }
        Ok(header)
    }
}

pub fn put_uvarint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push(value as u8 | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// A signed difference as an unsigned integer small for small differences.
pub fn zigzag(value: i64) -> u64 {
    ((value << 1) ^ (value >> 63)) as u64
}

pub fn unzigzag(value: u64) -> i64 {
    (value >> 1) as i64 ^ -((value & 1) as i64)
}

/// Bytes being read, each read failing past the end as corrupt.
pub struct Cursor<'a> {
    bytes: &'a [u8],
    pub at: usize,
}

impl<'a> Cursor<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, at: 0 }
    }

    pub fn is_empty(&self) -> bool {
        self.at == self.bytes.len()
    }

    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let bytes = self
            .bytes
            .get(self.at..self.at.checked_add(n).ok_or_else(truncated)?)
            .ok_or_else(truncated)?;
        self.at += n;
        Ok(bytes)
    }

    /// `N` bytes, as a big-endian integer's.
    pub fn be<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.take(N)?.try_into().unwrap())
    }

    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.take(1)?[0])
    }

    pub fn uvarint(&mut self) -> Result<u64> {
        let mut value = 0u64;
        for shift in (0..64).step_by(7) {
            let byte = self.u8()?;
            value |= ((byte & 0x7F) as u64) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
        }
        Err(Error::Corrupt("uvarint longer than 64 bits".into()))
    }
}

fn truncated() -> Error {
    Error::Corrupt("truncated structure".into())
}

/// The envelope before a stored group: its kind, codec, where it starts
/// among the stored chunks, its stored length, and the CRC-32C of what it
/// decodes to.
pub fn envelope(codec: Codec, logical_offset: u64, stored_len: u64, crc: u32) -> Vec<u8> {
    let mut out = Vec::with_capacity(24);
    out.extend_from_slice(&ENVELOPE_MAGIC);
    out.push(KIND_SOLID);
    out.push(codec.id() << 4);
    put_uvarint(&mut out, logical_offset);
    put_uvarint(&mut out, stored_len);
    out.extend_from_slice(&crc.to_be_bytes());
    out
}

pub fn envelope_len(logical_offset: u64, stored_len: u64) -> u64 {
    let mut scratch = Vec::new();
    put_uvarint(&mut scratch, logical_offset);
    put_uvarint(&mut scratch, stored_len);
    (8 + scratch.len()) as u64
}

/// A stored group, as the index's group table lists it.
#[derive(Debug, Clone, Copy)]
pub struct Group {
    pub codec: Codec,
    pub chunks: u64,
    pub logical_len: u64,
    pub stored_len: u64,
}

// The metadata, as CBOR, each map's keys written in the RFC 8949 §4.2.1
// core deterministic order — text keys shortest first, then bytewise —
// which SPEC.md §7 lists; readers take them in any order and skip those
// they do not know. The fields below are therefore declared in that order:
// ciborium writes a struct's fields as its map writes its keys, integers
// in their shortest form, lengths definite and no tags, so the output is
// canonical. A field added to one of these structs goes where its name
// sorts, not where it is handiest; the test at the bottom of this file
// says when it does not.

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Meta {
    pub media: Media,
    /// The store a thin object's chunks lie in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub store: Option<StoreRef>,
    pub ledger: Vec<Step>,
    pub identity: Vec<Identity>,
    pub provenance: Provenance,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoreRef {
    #[serde(with = "serde_bytes")]
    pub uuid: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Media {
    /// A CD's cue sheet, as the dump has it.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub cue: Option<Vec<u8>>,
    /// A CD's SBI, its Q-channel sectors that differ from the generated
    /// ones, as the dump has it.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub sbi: Option<Vec<u8>>,
    pub size: u64,
    pub areas: Vec<Area>,
    pub class: u16,
    /// An eShop title's ticket, as its folder has it: what opens its
    /// contents, which no DAT lists.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticket: Option<Sidecar>,
    pub platform: String,
}

/// A file kept beside a title's own, under its name.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Sidecar {
    pub name: String,
    #[serde(with = "serde_bytes")]
    pub bytes: Vec<u8>,
}

/// A stretch of the disc, the areas tiling it, listed in the order their
/// records come: a PlayStation 2 DVD's audio after the rest.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Area {
    /// The IV of a `ctr` area, 16 bytes, the one its package header
    /// carries: the counter at offset *o* of the stored stream is this plus
    /// *o*/16, a 128-bit big-endian integer. A `vita-pfs` area's tweak
    /// mask, 16 bytes, which each of its sectors' IVs is XORed with.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub iv: Option<Vec<u8>>,
    /// Bytes of disc it covers.
    pub len: u64,
    /// A CD track's file, as the cue sheet names it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Source of a Switch section's computed hash table.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hash: Option<HashSource>,
    pub kind: AreaKind,
    /// A 3DS NCCH's encryption, its bytes stored decrypted: its CTR
    /// regions, the pieces, and the CDN's CBC chain around them, the
    /// outer layer, laid out as a Wii U region's are.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ncch: Option<Wiiu>,
    /// A Wii U region's encryption, its bytes stored decrypted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wiiu: Option<Wiiu>,
    /// The codec its chunks' groups take, when not the ORE's own: a
    /// PlayStation 2 DVD's audio streams.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub codec: Option<Codec>,
    /// A CD track's first sector, in frames from 00:00:00.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame: Option<u64>,
    pub start: u64,
    /// The name of a key this area needs and does not carry: a `ctr` area
    /// names `ps3-pkg-retail`, which every reader resolves from its
    /// built-in constants before any keyring.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyreq: Option<String>,
    /// A repeat's period: the disc as it is this many bytes before, a
    /// whole number of Wii U sectors. A `sha256-blocks` area's: where the
    /// blocks it hashes start, this many bytes before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<u64>,
    /// Index records it takes, in order after the previous area's.
    pub records: u64,
    /// A CD data track's sectors: their kinds and subheaders, Zstandard
    /// compressed (see [`super::cdtrack`]).
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub sectors: Option<Vec<u8>>,
    /// A Wii partition's title key, a PS3 region's disc key, or a PS Vita
    /// game's data key, or a Switch NCA's 32-byte header key.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub title_key: Option<Vec<u8>>,
    /// A partition's hash blocks recomputing does not give back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub exceptions: Vec<Exception>,
}

/// A Wii U disc's sector, which its repeats count in.
pub const WIIU_SECTOR: u64 = 0x8000;

/// How a Wii U region is encrypted: by the disc key, the whole region, and
/// by title keys, the titles' contents within it, the latter first.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Wiiu {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outer: Option<Layer>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pieces: Vec<Piece>,
}

/// A title's content within a region, from `offset` in it, `len` long.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Piece {
    pub len: u64,
    pub layer: Layer,
    pub offset: u64,
}

impl Piece {
    /// CTR counter at a byte offset relative to the start of this piece.
    pub(crate) fn counter_at(&self, within: u64) -> Option<[u8; 16]> {
        let iv = u128::from_be_bytes(self.layer.iv.as_deref()?.try_into().ok()?);
        let blocks = (self.offset % 16 + within) / 16;
        Some(iv.wrapping_add(u128::from(blocks)).to_be_bytes())
    }
}

/// One AES-128 encryption: its key, how it chains, and the cluster or
/// content index its IVs start from; or, a CTR piece of an `ncch` area,
/// its key and counter.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Layer {
    /// A `ctr` piece's counter at the AES block its first byte lies in,
    /// counting the area's blocks from its start.
    #[serde(default, skip_serializing_if = "Option::is_none", with = "serde_bytes")]
    pub iv: Option<Vec<u8>>,
    /// A chain's IV at each 64 KiB from its start but the first: the
    /// ciphertext block before it, so a read starts at any of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty", with = "serde_bytes")]
    pub ivs: Vec<u8>,
    #[serde(with = "serde_bytes")]
    pub key: Vec<u8>,
    pub mode: LayerMode,
    pub index: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum LayerMode {
    /// One chain, from the index's IV.
    Chain,
    /// 64 KiB blocks, each a chain of its own from its IV.
    Blocks,
    /// 64 KiB blocks of 1 KiB of hashes, a chain from a zero IV, then data,
    /// a chain from the block's own hash.
    Hashed,
    /// AES-128-CTR, from the layer's `iv`: an `ncch` area's pieces only.
    Ctr,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum AreaKind {
    /// The disc's bytes as they are.
    Raw,
    /// A Wii partition's data: stored decrypted and without its hashes,
    /// 31 KiB a 32 KiB block.
    WiiPartition,
    /// A CD data track: what is left of its sectors once their sync,
    /// header, EDC and ECC are generated.
    CdData,
    /// A CD audio track: its PCM.
    CdAudio,
    /// A Wii U region, stored decrypted: its `wiiu` encrypts it back.
    Wiiu,
    /// The disc as it is `period` bytes before: a Wii U disc's mastering
    /// fills a partition's free space with the region before it.
    Repeat,
    /// A PS3 disc's encrypted region, stored decrypted: each sector
    /// AES-128-CBC under its `title_key`, the disc key, IV the sector's
    /// number, big-endian.
    Ps3,
    /// A region stored decrypted and encrypted back on read, one
    /// AES-128-CTR stream: the counter at offset *o* the area's `iv` plus
    /// *o*/16, and a carried or named key.
    Ctr,
    /// A Switch NCA header, encrypted in six AES-XTS sectors.
    Xts,
    /// A PS Vita game's file, stored decrypted: each 32 KiB sector
    /// AES-128-CBC under its `title_key`, the game's data key, IV the
    /// sector's offset in the file XORed with its `iv`, the file's mask.
    VitaPfs,
    /// Hashes recomputed on read: the SHA-256 of each 4 KiB block of the
    /// disc from `period` bytes before, 32 bytes a block, as a 3DS RomFS's
    /// level 2 hashes its level 3.
    Sha256Blocks,
    /// SHA-256 of plaintext blocks, encrypted with the section's CTR stream.
    Sha256Ctr,
    /// A 3DS NCCH, stored decrypted: its `ncch` encrypts it back, its CTR
    /// regions first, then the CDN's CBC chain when it has one.
    Ncch,
}

/// The plaintext range hashed by a Switch NCA or 3DS RomFS hash level.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct HashSource {
    pub len: u64,
    pub pad: bool,
    pub block: u64,
    pub source: u64,
}

impl HashSource {
    pub fn valid_block(block: u64) -> bool {
        block.is_power_of_two() && (512..=1 << 20).contains(&block)
    }
}

/// The block a `sha256-blocks` area hashes each of.
pub const SHA256_BLOCK: u64 = 0x1000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Exception {
    /// The block, counted from the partition's data.
    pub block: u64,
    /// Its 1 KiB of hashes, decrypted, as the disc has them.
    #[serde(with = "serde_bytes")]
    pub hashes: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Step {
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    pub verified: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Identity {
    pub algo: String,
    pub view: String,
    #[serde(with = "serde_bytes")]
    pub value: Vec<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Provenance {
    pub tool: String,
    pub params: Params,
    /// Whether the stored stream is ciphertext (`stored-encrypted`), or
    /// plaintext the writer made with a key (`stored-decrypted`), when it
    /// differs from the plain answer: a PSN package that opened is the
    /// latter, one stored as served the former.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decrypt_policy: Option<DecryptPolicy>,
}

/// What `provenance.decrypt_policy` records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum DecryptPolicy {
    /// The stored stream is ciphertext: it neither compresses nor dedups.
    StoredEncrypted,
    /// The stored stream is plaintext, which the key named in the areas'
    /// `keyreq` encrypts back.
    StoredDecrypted,
}

/// What an encode was asked for, which `params_digest` digests.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Params {
    pub codec: Codec,
    pub group: u64,
    pub level: u32,
    pub chunker: Chunker,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chunker {
    pub max: u64,
    pub min: u64,
    pub name: String,
}

pub fn to_cbor<T: Serialize>(value: &T) -> Vec<u8> {
    let mut out = Vec::new();
    ciborium::into_writer(value, &mut out).expect("writing to memory does not fail");
    out
}

pub fn from_cbor<T: for<'de> Deserialize<'de>>(bytes: &[u8]) -> Result<T> {
    ciborium::from_reader(bytes).map_err(|e| Error::Corrupt(format!("metadata: {e}")))
}

use super::lfg::SEED_BYTES;
use super::xbox::STATE_BYTES;

/// The block padding is generated in.
pub const BLOCK: u64 = 0x8000;
/// No record covers more than this, as the spec bounds a chunk.
pub const RECORD_MAX: u64 = 16 << 20;

/// What an area is cut into: runs of zeros, of one byte, of padding, and
/// chunks.
#[derive(Debug, PartialEq)]
pub enum Run<'a> {
    Zero(u64),
    /// A run of one byte not zero: its length and the byte, as ROMs pad.
    Fill(u64, u8),
    /// Padding: its length and the seed, big endian.
    Padding(u64, [u8; SEED_BYTES]),
    /// An Xbox disc's filler: its length and the generator's state.
    XboxFiller(u64, [u8; STATE_BYTES]),
    Chunk(&'a [u8]),
}

#[cfg(test)]
mod canonical {
    //! The metadata writes as RFC 8949 §4.2.1 core deterministic CBOR:
    //! every map's keys shortest first, then bytewise. A field declared
    //! in the wrong place fails this test.

    use super::*;

    fn layer(mode: LayerMode) -> Layer {
        Layer {
            // only a CTR layer carries its counter
            iv: matches!(mode, LayerMode::Ctr).then(|| vec![0x55; 16]),
            ivs: vec![0x22; 32],
            key: vec![0x11; 16],
            mode,
            index: 3,
        }
    }

    fn area(kind: AreaKind) -> Area {
        Area {
            iv: Some(vec![0x22; 16]),
            len: 0x8000,
            file: Some("Vector (Track 1).bin".into()),
            kind,
            ncch: Some(Wiiu {
                outer: Some(layer(LayerMode::Chain)),
                pieces: vec![Piece {
                    len: 0x800,
                    layer: layer(LayerMode::Ctr),
                    offset: 0x200,
                }],
            }),
            wiiu: Some(Wiiu {
                outer: Some(layer(LayerMode::Chain)),
                pieces: vec![Piece {
                    len: 1 << 20,
                    layer: layer(LayerMode::Hashed),
                    offset: WIIU_SECTOR,
                }],
            }),
            codec: Some(Codec::Flac),
            frame: Some(45_000),
            start: 0,
            keyreq: Some("ps3-pkg-retail".into()),
            hash: Some(HashSource {
                len: 1,
                pad: true,
                block: 512,
                source: 0,
            }),
            period: Some(WIIU_SECTOR * 4),
            records: 4,
            sectors: Some(vec![0x01; 8]),
            title_key: Some(vec![0x33; 16]),
            exceptions: vec![Exception {
                block: 2,
                hashes: vec![0x44; 64],
            }],
        }
    }

    /// Every map's keys sorted by their encoded byte strings, which for
    /// text keys is shortest first, then bytewise.
    fn deterministic(value: &ciborium::Value, path: &str) {
        match value {
            ciborium::Value::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    deterministic(item, &format!("{path}[{i}]"));
                }
            }
            ciborium::Value::Map(entries) => {
                for pair in entries.windows(2) {
                    let (before, after) = (
                        pair[0].0.as_text().expect("every key is text"),
                        pair[1].0.as_text().expect("every key is text"),
                    );
                    assert!(
                        (before.len(), before.as_bytes()) < (after.len(), after.as_bytes()),
                        "{path}: {before:?} is written before {after:?}",
                    );
                }
                for (key, value) in entries {
                    let key = key.as_text().expect("every key is text");
                    deterministic(value, &format!("{path}.{key}"));
                }
            }
            _ => {}
        }
    }

    #[test]
    fn metadata_keys_sort_deterministically() {
        let meta = Meta {
            media: Media {
                cue: Some(b"FILE \"Vector.bin\" BINARY\r\n".to_vec()),
                sbi: Some(b"SBI\0\x00\x02\x10\x01".to_vec()),
                size: 1 << 24,
                areas: [
                    AreaKind::Raw,
                    AreaKind::WiiPartition,
                    AreaKind::CdData,
                    AreaKind::CdAudio,
                    AreaKind::Wiiu,
                    AreaKind::Repeat,
                    AreaKind::Ps3,
                    AreaKind::Ctr,
                    AreaKind::Xts,
                    AreaKind::VitaPfs,
                    AreaKind::Sha256Blocks,
                    AreaKind::Sha256Ctr,
                    AreaKind::Ncch,
                ]
                .into_iter()
                .map(area)
                .collect(),
                class: 64,
                ticket: Some(Sidecar {
                    name: "title.tik".into(),
                    bytes: vec![0x55; 64],
                }),
                platform: "wiiu".into(),
            },
            store: Some(StoreRef {
                uuid: vec![0x66; 16],
            }),
            ledger: vec![Step {
                id: "zero".into(),
                bytes: Some(4096),
                verified: true,
            }],
            identity: vec![Identity {
                algo: "blake3".into(),
                view: "logical".into(),
                value: vec![0x77; 32],
            }],
            provenance: Provenance {
                tool: "ore-rs 0.1.0".into(),
                params: Params {
                    codec: Codec::Zstd,
                    group: 1 << 20,
                    level: 19,
                    chunker: Chunker {
                        max: 24 << 10,
                        min: 8 << 10,
                        name: "mincdc".into(),
                    },
                },
                decrypt_policy: Some(DecryptPolicy::StoredDecrypted),
            },
        };
        let bytes = to_cbor(&meta);
        let value: ciborium::Value =
            ciborium::from_reader(&bytes[..]).expect("what was written reads back");
        deterministic(&value, "meta");
    }
}
