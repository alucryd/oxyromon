// SPDX-License-Identifier: GPL-3.0-or-later
//! What decrypting a PS Vita game card's files takes: the title's data key,
//! from the card's license and the secret its CMD56 handshake keys make,
//! and each file's tweak mask, from its table in the game's `unicv.db`,
//! which the file is matched to by the ICV of its first sector. The keys
//! all come from the user, none ship.

use std::collections::HashMap;
use std::path::Path;

use aes::Aes128;
use aes::cipher::{Array, BlockCipherDecrypt, BlockCipherEncrypt, KeyInit};
use hmac::digest::block_api::BlockSizeUser;
use hmac::{Mac, SimpleHmac};
use sha1::Sha1;
use sha2::{Digest, Sha256};

use super::super::crypto::{Key, cbc_decrypt, cbc_encrypt};
use super::super::error::{Error, Result};
use super::super::vita_pfs::SECTOR;

/// The keys, by the names they are imported under.
const NAMES: [&str; 5] = [
    "vita_bind_key",
    "vita_contract_key0",
    "vita_pfs_hmac_key0",
    "vita_pfs_hmac_key1",
    "vita_pfs_iv0",
];

/// The keys decrypting a PS Vita card's game takes: the one binding a
/// card's license to it, the one F00D encrypts a title's key with for its
/// data, and the PFS's own two HMAC keys and IV.
#[derive(Clone)]
pub struct VitaKeys {
    bind: Key,
    contract: Key,
    hmac0: [u8; 20],
    hmac1: [u8; 20],
    iv0: [u8; 16],
}

// Keys are never printed, in an `Options` logged or anywhere else
impl std::fmt::Debug for VitaKeys {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("VitaKeys(..)")
    }
}

impl VitaKeys {
    /// The keys of a text file of `name = hex` lines.
    pub fn load(path: &Path) -> Result<Self> {
        Self::parse(&std::fs::read_to_string(path)?)
    }

    /// The keys of `name = hex` lines, each of [`NAMES`] once, of its size;
    /// other lines are ignored.
    pub fn parse(text: &str) -> Result<Self> {
        let found: HashMap<&str, &str> = text
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(name, value)| (name.trim(), value.trim()))
            .collect();
        fn key<const N: usize>(found: &HashMap<&str, &str>, name: &str) -> Result<[u8; N]> {
            let value = found
                .get(name)
                .ok_or_else(|| Error::MissingKey(name.into()))?;
            hex::decode(value)
                .ok()
                .and_then(|bytes| bytes.try_into().ok())
                .ok_or_else(|| Error::Corrupt(format!("{name} is not {N} bytes of hex")))
        }
        Ok(Self {
            bind: key(&found, NAMES[0])?,
            contract: key(&found, NAMES[1])?,
            hmac0: key(&found, NAMES[2])?,
            hmac1: key(&found, NAMES[3])?,
            iv0: key(&found, NAMES[4])?,
        })
    }
}

/// HMAC of `parts` under `key`, over SHA-1 or SHA-256.
fn hmac<D: Digest + BlockSizeUser>(key: &[u8], parts: &[&[u8]]) -> Vec<u8> {
    let mut mac = SimpleHmac::<D>::new_from_slice(key).expect("HMAC takes keys of any size");
    for part in parts {
        Mac::update(&mut mac, part);
    }
    mac.finalize().into_bytes().to_vec()
}

/// The secret a card's CMD56 handshake keys make, from a PSV or VCI
/// header: a VCI header holds the 64 key bytes, at 0x10, a PSV header their
/// SHA-256 already, at 0x0C.
pub fn cart_secret(header: &[u8]) -> Option<[u8; 32]> {
    match header.get(..4)? {
        b"VCI\0" => Some(Sha256::digest(header.get(0x10..0x50)?).into()),
        b"PSV\0" => header.get(0x0C..0x2C)?.try_into().ok(),
        _ => None,
    }
}

/// The title's data key: its klicensee, decrypted from the card's license,
/// `rif`, under a key bound to the card's secret, then encrypted as the
/// F00D processor does for game data.
pub fn data_key(keys: &VitaKeys, cart_secret: &[u8; 32], rif: &[u8]) -> Result<Key> {
    let license = rif
        .get(..0xC0)
        .ok_or_else(|| Error::Corrupt("a PS Vita license under 192 bytes".into()))?;
    let bound = hmac::<Sha256>(&keys.bind, &[cart_secret, &license[..0x70]]);
    let mut klicensee: [u8; 16] = license[0xA0..0xB0].try_into().unwrap();
    cbc_decrypt(
        bound[..16].try_into().unwrap(),
        bound[16..].try_into().unwrap(),
        &mut klicensee,
    );
    let mut key = Array::from(klicensee);
    Aes128::new((&keys.contract).into()).decrypt_block(&mut key);
    Ok(key.into())
}

/// The key of the ICV of a file's first sector, its table's on `page` of
/// `unicv.db`: the table's secret, from its page and the files' salt, HMAC
/// of sector 0.
fn icv_key(keys: &VitaKeys, key: &Key, files_salt: u32, page: u32) -> [u8; 20] {
    // salted with the files' salt too, if they have one
    let salts = match files_salt {
        0 => page.to_le_bytes().to_vec(),
        _ => [files_salt.to_le_bytes(), page.to_le_bytes()].concat(),
    };
    let combo = hmac::<Sha1>(&keys.hmac1, &[&salts]);
    // CBC, the short tail XORed with the last block encrypted
    let mut secret = [0; 20];
    secret.copy_from_slice(&combo);
    cbc_encrypt(key, &keys.iv0, &mut secret[..16]);
    let mut pad = Array::from(<[u8; 16]>::try_from(&secret[..16]).unwrap());
    Aes128::new(key.into()).encrypt_block(&mut pad);
    for (byte, pad) in secret[16..].iter_mut().zip(pad.iter()) {
        *byte ^= pad;
    }
    hmac::<Sha1>(&secret, &[&0u32.to_le_bytes()])
        .try_into()
        .unwrap()
}

/// The mask of a file whose table holds `seed`.
fn file_mask(keys: &VitaKeys, seed: &[u8]) -> [u8; 16] {
    hmac::<Sha1>(&keys.hmac0, &[seed])[..16].try_into().unwrap()
}

/// A file's table in `unicv.db`: what matches the file to it, and its mask.
struct Table {
    sectors: u64,
    /// The key of its first sector's ICV, and that ICV.
    icv_key: [u8; 20],
    icv: [u8; 20],
    mask: [u8; 16],
}

/// A game's PFS: what tells its files' masks.
pub struct Pfs {
    key: Key,
    tables: Vec<Table>,
    /// The paths of the files it lists, from the title's folder, and
    /// whether it leaves each plain.
    files: Vec<(String, bool)>,
}

fn u32_at(bytes: &[u8], at: usize) -> Result<u32> {
    bytes
        .get(at..at + 4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .ok_or_else(|| Error::Corrupt("a PFS database cut short".into()))
}

impl Pfs {
    /// The PFS of a game whose data key is `key`, from its `files.db` and
    /// `unicv.db`, or `None` if it is not a game's read-only PFS with a
    /// seed for each file, which is what this reads.
    pub fn open(
        keys: &VitaKeys,
        key: Key,
        files_db: &[u8],
        unicv_db: &[u8],
    ) -> Result<Option<Self>> {
        if !files_db.starts_with(b"SCENGPFS")
            || !unicv_db.starts_with(b"SCEIRODB")
            // image spec 1: game data, its key F00D's
            || u32_at(files_db, 0x0C)? & 0xFFFF != 1
        {
            return Ok(None);
        }
        let files_salt = u32_at(files_db, 0x1C)?;
        let page = u32_at(unicv_db, 0x0C)? as usize;
        if page < 0x60 {
            return Err(Error::Corrupt("a unicv.db of tiny pages".into()));
        }
        let mut tables = Vec::new();
        for at in (page..unicv_db.len()).step_by(page) {
            let table = &unicv_db[at..];
            if !table.starts_with(b"SCEIFTBL") {
                continue;
            }
            let (version, sectors, sector) = (
                u32_at(table, 8)?,
                u32_at(table, 0x14)?,
                u32_at(table, 0x18)?,
            );
            if sectors == 0 {
                continue;
            }
            if version < 2 || sector as u64 != SECTOR {
                return Ok(None);
            }
            let seed = table
                .get(0x34..0x48)
                .ok_or_else(|| Error::Corrupt("a unicv.db table without its seed".into()))?;
            let icv = table
                .get(page + 16..page + 36)
                .ok_or_else(|| Error::Corrupt("a unicv.db table without its hashes".into()))?;
            tables.push(Table {
                sectors: sectors as u64,
                icv_key: icv_key(keys, &key, files_salt, (at / page) as u32),
                icv: icv.try_into().unwrap(),
                mask: file_mask(keys, seed),
            });
        }
        Ok(Some(Self {
            key,
            tables,
            files: listed_files(files_db)?,
        }))
    }

    pub fn key(&self) -> Key {
        self.key
    }

    /// Whether the PFS leaves the file at `path` in the title's folder plain:
    /// flagged so, or not listed at all, as the package files beside it in
    /// `sce_sys/package` on a card.
    pub fn is_plain(&self, path: &str) -> bool {
        self.files
            .iter()
            .find(|(listed, _)| listed == path)
            .is_none_or(|&(_, plain)| plain)
    }

    /// The mask of the file at `path` in the title's folder, of `size`
    /// bytes and its first sector `first`, or `None` if the PFS leaves it
    /// plain or no table's ICV matches it.
    pub fn mask(&self, path: &str, size: u64, first: &[u8]) -> Option<[u8; 16]> {
        if self.is_plain(path) {
            return None;
        }
        self.tables
            .iter()
            .find(|table| {
                table.sectors == size.div_ceil(SECTOR)
                    && hmac::<Sha1>(&table.icv_key, &[first]) == table.icv
            })
            .map(|table| table.mask)
    }
}

/// The files `files.db` lists, by their paths from the title's folder, and
/// whether it says each is left plain. Its pages after the first each list up to 9 entries:
/// their parent directory's index and name, 72 bytes each, then each one's
/// index, type and size, 16 bytes each. Directories and files are indexed
/// apart, the root being directory 0.
fn listed_files(files_db: &[u8]) -> Result<Vec<(String, bool)>> {
    const DIRECTORY: u32 = 0x8000;
    const PLAIN: u32 = 0x4000;
    let page = u32_at(files_db, 0x10)? as usize;
    if page < 16 + 9 * 72 + 10 * 16 {
        return Err(Error::Corrupt("a files.db of tiny pages".into()));
    }
    let mut directories = HashMap::new();
    let mut files = Vec::new();
    for at in (page..files_db.len().saturating_sub(page - 1)).step_by(page) {
        let block = &files_db[at..at + page];
        for i in 0..(u32_at(block, 8)? as usize).min(9) {
            let parent = u32_at(block, 16 + i * 72)?;
            let name = &block[20 + i * 72..16 + (i + 1) * 72];
            let name = String::from_utf8_lossy(
                &name[..name.iter().position(|&b| b == 0).unwrap_or(name.len())],
            )
            .into_owned();
            let info = 16 + 9 * 72 + i * 16;
            let (index, kind) = (u32_at(block, info)?, u32_at(block, info + 4)? & 0xFFFF);
            if kind & DIRECTORY != 0 {
                directories.insert(index, (parent, name));
            } else {
                files.push((parent, name, kind & PLAIN != 0));
            }
        }
    }
    files
        .into_iter()
        .map(|(mut parent, name, plain)| {
            let mut parts = vec![name];
            // a directory's chain ends at the root, unless it loops
            for _ in 0..=directories.len() {
                if parent == 0 {
                    parts.reverse();
                    return Ok((parts.join("/"), plain));
                }
                let (up, name) = directories
                    .get(&parent)
                    .ok_or_else(|| Error::Corrupt("a files.db entry in no directory".into()))?;
                parts.push(name.clone());
                parent = *up;
            }
            Err(Error::Corrupt("a files.db directory in a loop".into()))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_matches_rfc_vectors() {
        // RFC 2202, test 2, and RFC 4231, test 2
        let sha1 = hmac::<Sha1>(b"Jefe", &[b"what do ya want ", b"for nothing?"]);
        assert_eq!(
            hex::encode(sha1),
            "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79"
        );
        let sha256 = hmac::<Sha256>(b"Jefe", &[b"what do ya want for nothing?"]);
        assert_eq!(
            hex::encode(sha256),
            "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
        );
        // a key longer than a block is hashed first: RFC 4231, test 6
        let long = hmac::<Sha256>(
            &[0xAA; 131],
            &[b"Test Using Larger Than Block-Size Key - Hash Key First"],
        );
        assert_eq!(
            hex::encode(long),
            "60e431591ee0b67f0d8a26aacbf5b77f8e0bc6213728c5140546040f0ee37f54"
        );
    }

    #[test]
    fn keys_need_all_their_names() {
        let text = NAMES
            .iter()
            .map(|name| {
                let len = if name.contains("hmac") { 20 } else { 16 };
                format!("{name} = {}\n", "ab".repeat(len))
            })
            .collect::<String>();
        assert!(VitaKeys::parse(&format!("# a comment\n{text}")).is_ok());
        let missing = text.lines().skip(1).collect::<Vec<_>>().join("\n");
        assert!(
            matches!(VitaKeys::parse(&missing), Err(Error::MissingKey(name)) if name == NAMES[0])
        );
        let short = text.replacen(&"ab".repeat(16), "ab", 1);
        assert!(matches!(VitaKeys::parse(&short), Err(Error::Corrupt(_))));
        assert_eq!(
            format!("{:?}", VitaKeys::parse(&text).unwrap()),
            "VitaKeys(..)"
        );
    }

    #[test]
    fn the_cart_secret_comes_from_either_header() {
        let mut vci = vec![0; 512];
        vci[..4].copy_from_slice(b"VCI\0");
        vci[0x10..0x50].fill(7);
        let secret: [u8; 32] = Sha256::digest([7; 64]).into();
        assert_eq!(cart_secret(&vci), Some(secret));
        let mut psv = vec![0; 512];
        psv[..4].copy_from_slice(b"PSV\0");
        psv[0x0C..0x2C].copy_from_slice(&secret);
        assert_eq!(cart_secret(&psv), Some(secret));
        assert_eq!(cart_secret(&[0; 512]), None);
    }

    /// Known answers from an implementation apart from this one, checked
    /// on a real card (every table's ICV matched, every PNG's end found),
    /// run on dummy keys and inputs.
    #[test]
    fn the_pfs_crypto_matches_known_answers() {
        let text = format!(
            "vita_bind_key = {}\nvita_contract_key0 = {}\nvita_pfs_hmac_key0 = {}\n\
             vita_pfs_hmac_key1 = {}\nvita_pfs_iv0 = {}\n",
            "01".repeat(16),
            "02".repeat(16),
            "03".repeat(20),
            "04".repeat(20),
            "05".repeat(16),
        );
        let keys = VitaKeys::parse(&text).unwrap();
        let rif: Vec<u8> = (0..0xC0).collect();
        let key = data_key(&keys, &[6; 32], &rif).unwrap();
        assert_eq!(hex::encode(key), "4414e4309267ab37308613513a3a34b6");
        let mask = file_mask(&keys, &[7; 20]);
        assert_eq!(hex::encode(mask), "c2dd3ac1a7f3daee2ea72624d16785d1");
        let icv_key = icv_key(&keys, &key, 0x12345678, 3);
        assert_eq!(
            hex::encode(icv_key),
            "d7404a717b34a5ecbb9775782f1f5c7c75d30a68"
        );
        // two whole sectors, then one ending in a partial block
        let mut file: Vec<u8> = (0..2 * SECTOR as usize + 37)
            .map(|i| (i % 251) as u8)
            .collect();
        crate::vita_pfs::encrypt(&key, &mask, 0, &mut file);
        assert_eq!(
            hex::encode(hmac::<Sha1>(&icv_key, &[&file[..SECTOR as usize]])),
            "6c953c505175e44df4dce5566043a19ce56a0ca2"
        );
        assert_eq!(
            hex::encode(Sha1::digest(&file)),
            "895e2c1cbe0bdffba09dd09d2b5a10dfcb41194f"
        );
        assert_eq!(
            hex::encode(&file[file.len() - 21..]),
            "2dfbf7402c20fbc9f71fde5620dddfbdadd551ac6b"
        );
        // a file shorter than a block, keyed by its IV alone
        let mut short = [0, 1, 2, 3, 4];
        crate::vita_pfs::encrypt(&key, &mask, 0, &mut short);
        assert_eq!(hex::encode(short), "a0d7bb40a0");
    }

    #[test]
    fn a_table_cut_short_is_corrupt() {
        let text: String = NAMES
            .iter()
            .map(|name| {
                format!(
                    "{name} = {}\n",
                    "ab".repeat(if name.contains("hmac") { 20 } else { 16 })
                )
            })
            .collect();
        let keys = VitaKeys::parse(&text).unwrap();
        let mut files_db = vec![0; 0x20];
        files_db[..8].copy_from_slice(b"SCENGPFS");
        files_db[0x0C] = 1;
        // a header page, then a table's fields but not its seed
        let mut unicv_db = vec![0; 0x60 + 0x1C];
        unicv_db[..8].copy_from_slice(b"SCEIRODB");
        unicv_db[0x0C] = 0x60;
        let table = &mut unicv_db[0x60..];
        table[..8].copy_from_slice(b"SCEIFTBL");
        table[8] = 2;
        table[0x14] = 1;
        table[0x18..0x1C].copy_from_slice(&(SECTOR as u32).to_le_bytes());
        assert!(matches!(
            Pfs::open(&keys, [0; 16], &files_db, &unicv_db),
            Err(Error::Corrupt(_))
        ));
    }

    /// `len` bytes of noise.
    fn noise(seed: u32, len: usize) -> Vec<u8> {
        let mut x = seed.wrapping_mul(2_654_435_761) | 1;
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x as u8
            })
            .collect()
    }

    /// A card's game PFS-encrypted under made-up keys, as a VCI dump, and
    /// its files as they are decrypted, by their paths in the title, a
    /// package file the PFS does not list among them; with `stray`, a file
    /// it lists that no table matches besides.
    fn encrypted_card(keys: &VitaKeys, stray: bool) -> (Vec<u8>, Vec<(&'static str, Vec<u8>)>) {
        use crate::vita_pfs::encrypt;
        use test_support::vita;

        let title = format!("app/{}", vita::TITLE_ID);
        // the card's secret, from the VCI header it is dumped behind
        let header = vita::vci(&[], 0);
        let secret = cart_secret(&header).unwrap();
        // its license: the title's klicensee, bound to the card
        let mut rif = noise(9, 512);
        let bound = hmac::<Sha256>(&keys.bind, &[&secret, &rif[..0x70]]);
        let mut sealed = [0x66; 16];
        cbc_encrypt(
            bound[..16].try_into().unwrap(),
            bound[16..].try_into().unwrap(),
            &mut sealed,
        );
        rif[0xA0..0xB0].copy_from_slice(&sealed);
        let key = data_key(keys, &secret, &rif).unwrap();
        // whole sectors, a short tail, a file shorter than a block, and a
        // file the PFS leaves plain
        let plain = vec![
            ("eboot.bin", noise(1, 40000)),
            ("data.bin", noise(2, 70001)),
            ("tiny.bin", noise(3, 5)),
            ("sce_sys/param.sfo", noise(4, 300)),
        ];
        let files_salt = 0x1234u32;
        let mut unicv = vec![0; 0x400];
        unicv[..8].copy_from_slice(b"SCEIRODB");
        unicv[0x0C..0x10].copy_from_slice(&0x400u32.to_le_bytes());
        let mut files = vec![];
        for (i, (path, bytes)) in plain.iter().enumerate() {
            let page = (unicv.len() / 0x400) as u32;
            let seed = [0x40 + i as u8; 20];
            let mut stored = bytes.clone();
            if !path.ends_with("param.sfo") {
                encrypt(&key, &file_mask(keys, &seed), 0, &mut stored);
            }
            // its table's page, then its hashes', the first sector's first
            let mut table = vec![0; 0x800];
            table[..8].copy_from_slice(b"SCEIFTBL");
            table[8..12].copy_from_slice(&2u32.to_le_bytes());
            let sectors = (bytes.len() as u64).div_ceil(SECTOR) as u32;
            table[0x14..0x18].copy_from_slice(&sectors.to_le_bytes());
            table[0x18..0x1C].copy_from_slice(&(SECTOR as u32).to_le_bytes());
            table[0x34..0x48].copy_from_slice(&seed);
            let first = &stored[..stored.len().min(SECTOR as usize)];
            let icv = hmac::<Sha1>(&icv_key(keys, &key, files_salt, page), &[first]);
            table[0x410..0x424].copy_from_slice(&icv);
            unicv.extend(table);
            files.push((format!("{title}/{path}"), stored));
        }
        // a header page, then a block listing the directory and the files
        let mut files_db = vec![0; 0x800];
        files_db[..8].copy_from_slice(b"SCENGPFS");
        files_db[0x0C..0x10].copy_from_slice(&1u32.to_le_bytes());
        files_db[0x10..0x14].copy_from_slice(&0x400u32.to_le_bytes());
        files_db[0x1C..0x20].copy_from_slice(&files_salt.to_le_bytes());
        let mut entries = vec![
            (0u32, "sce_sys", 1u32, 0x8006u32, 0u32),
            (0, "eboot.bin", 1, 6, 40000),
            (0, "data.bin", 2, 6, 70001),
            (0, "tiny.bin", 3, 6, 5),
            (1, "param.sfo", 4, 0x4006, 300),
        ];
        if stray {
            entries.push((0, "stray.bin", 5, 6, 1000));
        }
        let block = &mut files_db[0x400..];
        block[8..12].copy_from_slice(&(entries.len() as u32).to_le_bytes());
        for (i, (parent, name, index, kind, size)) in entries.into_iter().enumerate() {
            block[16 + i * 72..20 + i * 72].copy_from_slice(&parent.to_le_bytes());
            block[20 + i * 72..20 + i * 72 + name.len()].copy_from_slice(name.as_bytes());
            let info = 16 + 9 * 72 + i * 16;
            for (j, value) in [index, kind, size].into_iter().enumerate() {
                block[info + 4 * j..info + 4 * j + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        files.push((format!("{title}/sce_pfs/files.db"), files_db));
        files.push((format!("{title}/sce_pfs/unicv.db"), unicv));
        files.push((format!("license/{title}/0123.rif"), rif));
        if stray {
            files.push((format!("{title}/stray.bin"), noise(5, 1000)));
        }
        let mut plain = plain;
        let package = ("sce_sys/package/body.bin", noise(6, 2000));
        files.push((format!("{title}/{}", package.0), package.1.clone()));
        plain.push(package);
        let mut dump = header[..512].to_vec();
        dump.extend(vita::game_card(&files).img);
        (dump, plain)
    }

    /// Whether `encrypted_card` holds the file at `path` plain: the PFS
    /// leaves param.sfo so, and does not list the package file.
    fn stored_plain(path: &str) -> bool {
        path.ends_with("param.sfo") || path.contains("sce_sys/package/")
    }

    /// Made-up keys, each of its length.
    fn made_up_keys() -> VitaKeys {
        VitaKeys::parse(
            &NAMES
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    let len = if name.contains("hmac") { 20 } else { 16 };
                    format!("{name} = {}\n", hex::encode(vec![i as u8 + 1; len]))
                })
                .collect::<String>(),
        )
        .unwrap()
    }

    #[test]
    fn a_card_s_game_is_stored_decrypted_and_comes_back() {
        use std::sync::Arc;

        use crate::format::DecryptPolicy;
        use crate::{Options, Reader};

        let keys = made_up_keys();
        let (dump, plain) = encrypted_card(&keys, false);
        let dir = tempfile::TempDir::new().unwrap();
        let input = dir.path().join("card.vci");
        std::fs::write(&input, &dump).unwrap();
        for with_keys in [true, false] {
            let ore = dir.path().join(format!("{with_keys}.ore"));
            let options = Options {
                vita_keys: with_keys.then(|| Arc::new(keys.clone())),
                ..Options::default()
            };
            crate::compress(&input, &ore, &options, &[], &mut |_| {}).unwrap();
            let back = dir.path().join("back.vci");
            crate::decompress(&ore, &back, &mut |_| {}).unwrap();
            assert!(
                std::fs::read(&back).unwrap() == dump,
                "with keys: {with_keys}"
            );

            let mut reader = Reader::open(&ore).unwrap();
            assert_eq!(
                reader.decrypt_policy(),
                with_keys.then_some(DecryptPolicy::StoredDecrypted)
            );
            // reads anywhere, across a sector's end and a file's, agree
            for at in (0..dump.len()).step_by(4093) {
                let mut buf = vec![0; 300.min(dump.len() - at)];
                reader.read_at(at as u64, &mut buf).unwrap();
                assert!(buf == dump[at..at + buf.len()], "at {at}");
            }
            // read decrypted, the game's files are there as they are
            reader.set_decrypted(true);
            let mut all = vec![0; dump.len()];
            reader.read_at(0, &mut all).unwrap();
            for (path, bytes) in &plain {
                let found = all.windows(bytes.len()).any(|window| window == bytes);
                assert_eq!(
                    found,
                    with_keys || stored_plain(path),
                    "{path}, with keys: {with_keys}"
                );
            }
        }
    }

    #[test]
    fn a_game_one_file_of_which_cannot_be_decrypted_is_stored_as_the_card_holds_it() {
        use std::sync::Arc;

        use crate::{Options, Reader};

        let keys = made_up_keys();
        let (dump, plain) = encrypted_card(&keys, true);
        let dir = tempfile::TempDir::new().unwrap();
        let input = dir.path().join("card.vci");
        std::fs::write(&input, &dump).unwrap();
        let ore = dir.path().join("card.ore");
        let options = Options {
            vita_keys: Some(Arc::new(keys)),
            ..Options::default()
        };
        crate::compress(&input, &ore, &options, &[], &mut |_| {}).unwrap();

        // none of it decrypted, not even the files that could be
        let mut reader = Reader::open(&ore).unwrap();
        assert_eq!(reader.decrypt_policy(), None);
        reader.set_decrypted(true);
        let mut all = vec![0; dump.len()];
        reader.read_at(0, &mut all).unwrap();
        assert!(all == dump);
        for (path, bytes) in &plain {
            let found = all.windows(bytes.len()).any(|window| window == bytes);
            assert_eq!(found, stored_plain(path), "{path}");
        }
    }

    #[test]
    fn without_a_whole_game_marker_the_tree_matches_the_original_card() {
        use crate::format::{from_cbor, to_cbor};
        use crate::{Options, Reader};

        let keys = made_up_keys();
        let (dump, _) = encrypted_card(&keys, false);
        let dir = tempfile::TempDir::new().unwrap();
        let input = dir.path().join("card.vci");
        std::fs::write(&input, &dump).unwrap();
        let open = |name: &str, vita_keys| {
            let ore = dir.path().join(name);
            let options = Options {
                vita_keys,
                ..Options::default()
            };
            crate::compress(&input, &ore, &options, &[], &mut |_| {}).unwrap();
            Reader::open(&ore).unwrap()
        };
        let mut original = open("original.ore", None);
        let mut legacy = open("legacy.ore", Some(keys.into()));
        // Round-trip the old metadata shape: no marker, even though there
        // are vita-pfs areas and provenance says stored-decrypted.
        assert!(legacy.meta.media.vita_decrypted);
        legacy.meta.media.vita_decrypted = false;
        legacy.meta = from_cbor(&to_cbor(&legacy.meta)).unwrap();
        legacy.set_decrypted(true);
        let expected = original.tree().unwrap();
        let actual = legacy.tree().unwrap();
        assert_eq!(actual.len(), expected.len());
        for (entry, other) in actual.iter().zip(&expected) {
            assert_eq!(entry.path, other.path);
            if !entry.dir {
                let mut bytes = vec![0; entry.size as usize];
                let mut card = vec![0; other.size as usize];
                legacy.read_tree(entry, 0, &mut bytes).unwrap();
                original.read_tree(other, 0, &mut card).unwrap();
                assert!(bytes == card, "{}", entry.path);
                assert!(legacy.decrypted());
            }
        }
    }

    #[test]
    fn a_game_partition_past_the_dump_is_refused_before_reading_exfat() {
        let (dump, _) = encrypted_card(&made_up_keys(), false);
        let dir = tempfile::TempDir::new().unwrap();
        let input = dir.path().join("card.vci");
        let ore = dir.path().join("card.ore");
        std::fs::write(&input, dump).unwrap();
        crate::compress(&input, &ore, &crate::Options::default(), &[], &mut |_| {}).unwrap();
        let mut reader = crate::Reader::open(&ore).unwrap();
        reader.header.logical_size = 1024;
        assert!(matches!(reader.tree(), Err(crate::Error::Corrupt(message))
            if message == "game partition past the Vita dump"));
    }

    #[test]
    fn a_card_s_tree_is_its_game_decrypted_with_keys_and_as_the_card_holds_it_without() {
        use std::sync::Arc;

        use crate::{Options, Reader};
        use test_support::vita;

        let keys = made_up_keys();
        let (dump, plain) = encrypted_card(&keys, false);
        let title = format!("app/{}", vita::TITLE_ID);
        let dir = tempfile::TempDir::new().unwrap();
        let input = dir.path().join("card.vci");
        std::fs::write(&input, &dump).unwrap();
        for with_keys in [true, false] {
            let ore = dir.path().join(format!("{with_keys}.ore"));
            let options = Options {
                vita_keys: with_keys.then(|| Arc::new(keys.clone())),
                ..Options::default()
            };
            crate::compress(&input, &ore, &options, &[], &mut |_| {}).unwrap();
            let mut reader = Reader::open(&ore).unwrap();
            let tree = reader.tree().unwrap();
            let paths: Vec<&str> = tree.iter().map(|entry| entry.path.as_str()).collect();
            // a directory before what it holds
            for (i, entry) in tree.iter().enumerate() {
                if let Some((parent, _)) = entry.path.rsplit_once('/') {
                    let at = paths.iter().position(|path| *path == parent).unwrap();
                    assert!(at < i && tree[at].dir, "{}", entry.path);
                }
            }
            assert!(paths.contains(&format!("license/{title}/0123.rif").as_str()));
            assert_eq!(
                paths.contains(&format!("{title}/sce_pfs/files.db").as_str()),
                !with_keys
            );
            for (path, bytes) in &plain {
                let path = format!("{title}/{path}");
                let entry = tree.iter().find(|entry| entry.path == path).unwrap();
                assert_eq!(entry.size, bytes.len() as u64);
                let mut read = vec![0; bytes.len()];
                reader.read_tree(entry, 0, &mut read).unwrap();
                // decrypted with keys; without, as the card holds it
                let decrypted = read == *bytes;
                assert_eq!(decrypted, with_keys || stored_plain(&path), "{path}");
                // a read from within agrees with the whole
                if bytes.len() > 10 {
                    let mut tail = vec![0; bytes.len() - 10];
                    reader.read_tree(entry, 10, &mut tail).unwrap();
                    assert_eq!(tail, read[10..]);
                }
            }
            // the reader reads as it did
            let mut head = vec![0; 1024];
            reader.read_at(0, &mut head).unwrap();
            assert_eq!(head, dump[..1024]);
        }
    }
}
