//! Import the keys oxyromon needs but does not ship into its data directory,
//! so that a headless install needs no emulator alongside it:
//!
//! - The Wii U's and the Wii's: disc keys and common keys, in the format of
//!   Cemu's `keys.txt`, the Wii U, vWii and Wii common keys from a Wii U's OTP
//!   dump, and the Wii common key from a Wii's OTP dump or a BootMii
//!   `keys.bin`. They all go to one file, as every key is tried.
//! - The Switch's, from `prod.keys` and `title.keys`, merged by name into a
//!   file of the same format.
//! - The 3DS's, from Azahar's `aes_keys.txt`, merged by name into a file of
//!   the same format, and the title keys GodMode9 exports from a console's
//!   `ticket.db` as `encTitleKeys.bin`, with the XS certificate from its
//!   `certs.db`, that a CIA's generic ticket is built from, and the seeds of
//!   a console's `seeddb.bin`, as `seed_<title ID>` lines among the keys.
//! - The PS3's disc keys, from Redump's `.dkey` files, one hex key a line,
//!   as every key is tried against a disc: an ISO with no IRD needs one.
//! - The PS Vita's, `vita_*` names in `name = HEX` lines, merged by name
//!   into a file of the same format: what decrypting a game card's files
//!   into an ORE takes.

use super::common::to_hex;
use super::config::*;
use super::progress::*;
use anyhow::{Context, Result, bail};
use clap::{Arg, ArgMatches, Command, value_parser};
use indexmap::{IndexMap, IndexSet};
use indicatif::ProgressBar;
use sqlx::sqlite::SqliteConnection;
use std::io::Write;
use std::path::{Path, PathBuf};

/// The Wii U and Wii keys in the data directory, one hex key per line.
pub const WIIU_KEYS_FILE: &str = "wiiu_keys.txt";
/// The Switch keys in the data directory, `name = HEX` lines as in `prod.keys`.
pub const SWITCH_KEYS_FILE: &str = "switch_keys.txt";
/// The 3DS keys in the data directory, `name=HEX` lines as in Azahar's
/// `aes_keys.txt`.
pub const N3DS_KEYS_FILE: &str = "3ds_keys.txt";
/// The 3DS title keys in the data directory, `TITLE_ID = HEX` lines, the
/// common key index's byte then the encrypted title key, beside the XS
/// certificate as `XS0000000c = HEX`.
pub const N3DS_TITLE_KEYS_FILE: &str = "3ds_title_keys.txt";
/// The name of the XS certificate's line in [`N3DS_TITLE_KEYS_FILE`].
const XS_CERT_NAME: &str = "XS0000000c";
/// The SHA-256 of the retail XS certificate, `XS0000000c` issued by
/// `Root-CA00000003`, which retail tickets claim to be signed by.
const XS_CERT_SHA256: &str = "65a4cf5bee3dcb60c8fe3a9f15e7a240f83764e74d172cbebd4881611621cc75";
/// The PS3 disc keys in the data directory, one hex key per line.
pub const PS3_KEYS_FILE: &str = "ps3_keys.txt";
/// The PS Vita keys in the data directory, `name = HEX` lines.
pub const VITA_KEYS_FILE: &str = "vita_keys.txt";

pub fn subcommand() -> Command {
    Command::new("import-keys")
        .about("Import Wii, Wii U, Switch, 3DS, PS3 and PS Vita keys into oxyromon")
        .arg(
            Arg::new("KEYS")
                .help("Set the key files to import, as Cemu's keys.txt, a Wii's or a Wii U's otp.bin, BootMii's keys.bin, or the Switch's prod.keys or title.keys, or Azahar's aes_keys.txt, or a 3DS's encTitleKeys.bin from GodMode9, certs.db and seeddb.bin, or Redump's PS3 .dkey files, or PS Vita keys as vita_* = HEX lines")
                .required(true)
                .num_args(1..)
                .index(1)
                .value_parser(value_parser!(PathBuf)),
        )
}

pub async fn main(
    _connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<()> {
    let paths: Vec<&PathBuf> = matches.get_many::<PathBuf>("KEYS").unwrap().collect();
    import_keys(progress_bar, &paths, &get_data_directory()?)
}

/// Merge the keys in `paths` into the key files in `data_directory`: the Wii U
/// and Wii keys keeping each key once, in the order first seen, the Switch and
/// 3DS keys by name, a newer value replacing an older one. Nothing is written
/// unless every file was read.
fn import_keys(
    progress_bar: &ProgressBar,
    paths: &[&PathBuf],
    data_directory: &Path,
) -> Result<()> {
    let destination = data_directory.join(WIIU_KEYS_FILE);
    let switch_destination = data_directory.join(SWITCH_KEYS_FILE);
    let n3ds_destination = data_directory.join(N3DS_KEYS_FILE);
    let mut keys: IndexSet<wux_rs::Key> = IndexSet::new();
    if destination.is_file() {
        keys.extend(
            wux_rs::load_keys(&destination)
                .with_context(|| format!("Failed to read \"{}\"", destination.display()))?,
        );
    }
    let mut switch_keys: IndexMap<String, String> = IndexMap::new();
    if switch_destination.is_file() {
        switch_keys.extend(read_named_keys(&switch_destination)?);
    }
    let mut n3ds_keys: IndexMap<String, String> = IndexMap::new();
    if n3ds_destination.is_file() {
        n3ds_keys.extend(
            read_named_keys(&n3ds_destination)?
                .into_iter()
                .map(|(name, value)| (canonical_3ds_name(name), value)),
        );
    }
    let before = keys.len();
    let switch_before = switch_keys.clone();
    let n3ds_before = n3ds_keys.clone();
    let ps3_destination = data_directory.join(PS3_KEYS_FILE);
    let mut ps3_keys: IndexSet<[u8; 16]> = IndexSet::new();
    if ps3_destination.is_file() {
        ps3_keys.extend(load_ps3_keys(&ps3_destination)?);
    }
    let ps3_before = ps3_keys.len();
    let vita_destination = data_directory.join(VITA_KEYS_FILE);
    let mut vita_keys: IndexMap<String, String> = IndexMap::new();
    if vita_destination.is_file() {
        vita_keys.extend(read_named_keys(&vita_destination)?);
    }
    let vita_before = vita_keys.clone();
    let title_keys_destination = data_directory.join(N3DS_TITLE_KEYS_FILE);
    let mut title_keys: IndexMap<String, String> = IndexMap::new();
    if title_keys_destination.is_file() {
        title_keys.extend(read_named_keys(&title_keys_destination)?);
    }
    let title_keys_before = title_keys.clone();
    for path in paths {
        print_action(progress_bar, &format!("Reading \"{}\"", path.display()));
        // a .dkey is one bare hex key, as a line of Cemu's keys.txt: only its
        // extension tells it apart
        if path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("dkey"))
        {
            let text = std::fs::read_to_string(path)
                .with_context(|| format!("Failed to read \"{}\"", path.display()))?;
            match parse_key(text.trim()) {
                Some(key) => ps3_keys.insert(key),
                None => bail!(
                    "Failed to read \"{}\": a .dkey holds one 32-digit hex key",
                    path.display()
                ),
            };
            continue;
        }
        // a 3DS's title keys, seeds and certificates, binary
        let bytes = std::fs::read(path)
            .with_context(|| format!("Failed to read \"{}\"", path.display()))?;
        if let Some(seeds) = seed_db(&bytes) {
            for (title_id, seed) in seeds {
                n3ds_keys.insert(
                    format!("seed_{title_id:016X}"),
                    to_hex(&seed).to_uppercase(),
                );
            }
            continue;
        }
        if let Some(entries) = enc_title_keys(&bytes) {
            // GodMode9 writes decrypted ones in the same layout
            if path
                .file_name()
                .is_some_and(|name| name.to_string_lossy().to_lowercase().starts_with("dec"))
            {
                bail!(
                    "Failed to read \"{}\": decrypted title keys, import GodMode9's encTitleKeys.bin instead",
                    path.display()
                );
            }
            let skipped = entries.iter().filter(|entry| entry.is_none()).count();
            if skipped > 0 {
                print_warning(
                    progress_bar,
                    &format!(
                        "Skipped {skipped} title keys of an unknown common key in \"{}\"",
                        path.display()
                    ),
                );
            }
            for (title_id, common_key_index, title_key) in entries.into_iter().flatten() {
                title_keys.insert(
                    format!("{title_id:016X}"),
                    format!(
                        "{common_key_index:02X}{}",
                        to_hex(&title_key).to_uppercase()
                    ),
                );
            }
            continue;
        }
        if let Some(cert) = find_xs_cert(&bytes) {
            title_keys.insert(XS_CERT_NAME.to_string(), to_hex(cert).to_uppercase());
            continue;
        }
        let found = read_named_keys(path)?;
        // oxyromon's own names for the PS Vita's keys
        if found.iter().any(|(name, _)| name.starts_with("vita_")) {
            if let Some((name, _)) = found.iter().find(|(name, value)| {
                vita_key_size(name).is_some_and(|size| value.len() != size * 2)
            }) {
                bail!(
                    "Failed to read \"{}\": {} is not a {}-byte key",
                    path.display(),
                    name,
                    vita_key_size(name).unwrap()
                );
            }
            vita_keys.extend(found);
            continue;
        }
        // Azahar's names, which no prod.keys has
        if found.iter().any(|(name, _)| is_3ds_name(name)) {
            if let Some((name, _)) = found
                .iter()
                .find(|(name, value)| is_3ds_aes_key(name) && value.len() != 32)
            {
                bail!(
                    "Failed to read \"{}\": {} is not a 16-byte key",
                    path.display(),
                    name
                );
            }
            n3ds_keys.extend(
                found
                    .into_iter()
                    .map(|(name, value)| (canonical_3ds_name(name), value)),
            );
            continue;
        }
        if !found.is_empty() {
            switch_keys.extend(found);
            continue;
        }
        // Both read text alike; from binary dumps, wux-rs takes the Wii U and
        // vWii common keys, rvz-rs the Wii's, from a BootMii keys.bin too
        let found: Vec<wux_rs::Key> = match (wux_rs::load_keys(path), rvz_rs::load_keys(path)) {
            (Err(_), Err(error @ rvz_rs::Error::Io(_))) => {
                return Err(error)
                    .with_context(|| format!("Failed to read \"{}\"", path.display()));
            }
            (Err(_), Err(_)) => bail!(
                "Failed to read \"{}\": expected Cemu's keys.txt, a Wii U's or a Wii's otp.bin, BootMii's keys.bin, or the Switch's prod.keys or title.keys, or Azahar's aes_keys.txt, or a 3DS's encTitleKeys.bin, certs.db or seeddb.bin, or PS Vita keys",
                path.display()
            ),
            (wiiu, wii) => wiiu
                .unwrap_or_default()
                .into_iter()
                .chain(wii.unwrap_or_default())
                .collect(),
        };
        if found.is_empty() {
            print_warning(
                progress_bar,
                &format!(
                    "No keys found in \"{}\": expected Cemu's keys.txt, a Wii U's or a Wii's otp.bin, BootMii's keys.bin, or the Switch's prod.keys or title.keys, or Azahar's aes_keys.txt, or a 3DS's encTitleKeys.bin, certs.db or seeddb.bin, or PS Vita keys",
                    path.display()
                ),
            );
        }
        keys.extend(found);
    }

    let switch_added = switch_keys
        .iter()
        .filter(|(name, value)| switch_before.get(*name) != Some(*value))
        .count();
    let switch_lines: Vec<String> = switch_keys
        .iter()
        .map(|(name, value)| format!("{} = {}", name, value))
        .collect();
    // A tampered or incomplete prod.keys would only fail the next compression:
    // check it as nsz-rs will read it. title.keys alone has nothing to check.
    if switch_added > 0 && switch_keys.keys().any(|name| !is_rights_id(name)) {
        nsz_rs::keys::Keys::from_str(&switch_lines.join("\n"), true)
            .context("Failed to import the Switch keys")?;
    }

    let n3ds_added = n3ds_keys
        .iter()
        .filter(|(name, value)| n3ds_before.get(*name) != Some(*value))
        .count();

    let vita_added = vita_keys
        .iter()
        .filter(|(name, value)| vita_before.get(*name) != Some(*value))
        .count();

    let title_keys_added = title_keys
        .iter()
        .filter(|(name, value)| title_keys_before.get(*name) != Some(*value))
        .count();

    let added = keys.len() - before;
    let ps3_added = ps3_keys.len() - ps3_before;
    if added == 0
        && switch_added == 0
        && n3ds_added == 0
        && title_keys_added == 0
        && ps3_added == 0
        && vita_added == 0
    {
        print_skip(progress_bar, "No new keys");
        return Ok(());
    }
    if added > 0 {
        write_lines(keys.iter().map(|key| to_hex(key)), &destination)
            .with_context(|| format!("Failed to write \"{}\"", destination.display()))?;
        print_success(
            progress_bar,
            &format!(
                "Imported {} new Wii U and Wii keys, {} in all",
                added,
                keys.len()
            ),
        );
    }
    if switch_added > 0 {
        write_lines(switch_lines.into_iter(), &switch_destination)
            .with_context(|| format!("Failed to write \"{}\"", switch_destination.display()))?;
        print_success(
            progress_bar,
            &format!(
                "Imported {} new Switch keys, {} in all",
                switch_added,
                switch_keys.len()
            ),
        );
    }
    if n3ds_added > 0 {
        write_lines(
            n3ds_keys
                .iter()
                .map(|(name, value)| format!("{}={}", name, value)),
            &n3ds_destination,
        )
        .with_context(|| format!("Failed to write \"{}\"", n3ds_destination.display()))?;
        print_success(
            progress_bar,
            &format!(
                "Imported {} new 3DS keys, {} in all",
                n3ds_added,
                n3ds_keys.len()
            ),
        );
    }
    if title_keys_added > 0 {
        write_lines(
            title_keys
                .iter()
                .map(|(name, value)| format!("{} = {}", name, value)),
            &title_keys_destination,
        )
        .with_context(|| format!("Failed to write \"{}\"", title_keys_destination.display()))?;
        let count = |keys: &IndexMap<String, String>| {
            keys.keys().filter(|name| *name != XS_CERT_NAME).count()
        };
        print_success(
            progress_bar,
            &format!(
                "Imported {} new 3DS title keys, {} in all",
                count(&title_keys) - count(&title_keys_before),
                count(&title_keys)
            ),
        );
        if !title_keys.contains_key(XS_CERT_NAME) {
            print_warning(
                progress_bar,
                "CIAs need the XS certificate too: import your console's certs.db",
            );
        }
    }
    if ps3_added > 0 {
        write_lines(ps3_keys.iter().map(|key| to_hex(key)), &ps3_destination)
            .with_context(|| format!("Failed to write \"{}\"", ps3_destination.display()))?;
        print_success(
            progress_bar,
            &format!(
                "Imported {} new PS3 disc keys, {} in all",
                ps3_added,
                ps3_keys.len()
            ),
        );
    }
    if vita_added > 0 {
        write_lines(
            vita_keys
                .iter()
                .map(|(name, value)| format!("{} = {}", name, value)),
            &vita_destination,
        )
        .with_context(|| format!("Failed to write \"{}\"", vita_destination.display()))?;
        print_success(
            progress_bar,
            &format!(
                "Imported {} new PS Vita keys, {} in all",
                vita_added,
                vita_keys.len()
            ),
        );
        let missing: Vec<&str> = VITA_KEYS
            .iter()
            .map(|(name, _)| *name)
            .filter(|name| !vita_keys.contains_key(*name))
            .collect();
        if !missing.is_empty() {
            print_warning(
                progress_bar,
                &format!(
                    "PS Vita game cards are stored encrypted until {} are imported too",
                    missing.join(", ")
                ),
            );
        }
    }
    Ok(())
}

/// The PS Vita keys a game card's files are decrypted with, and their sizes.
const VITA_KEYS: [(&str, usize); 5] = [
    ("vita_bind_key", 16),
    ("vita_contract_key0", 16),
    ("vita_pfs_hmac_key0", 20),
    ("vita_pfs_hmac_key1", 20),
    ("vita_pfs_iv0", 16),
];

/// A title's ID, common key index and encrypted title key.
type TitleKey = (u64, u8, [u8; 16]);

/// The entries of GodMode9's `encTitleKeys.bin`: a count, 12 reserved
/// bytes, then 32 bytes a title, its common key index, 4 reserved bytes, its
/// title ID and its encrypted title key, an entry naming none of the six
/// common keys left out. None for any other file.
fn enc_title_keys(bytes: &[u8]) -> Option<Vec<Option<TitleKey>>> {
    let count = u32::from_le_bytes(bytes.get(..4)?.try_into().unwrap()) as usize;
    if count == 0 || bytes.len() != 16 + 32 * count || bytes[4..16].iter().any(|&b| b != 0) {
        return None;
    }
    Some(
        bytes[16..]
            .as_chunks::<32>()
            .0
            .iter()
            .map(|entry| {
                let common_key_index = u32::from_le_bytes(entry[..4].try_into().unwrap());
                // the six common keys
                (common_key_index < 6).then(|| {
                    (
                        u64::from_be_bytes(entry[8..16].try_into().unwrap()),
                        common_key_index as u8,
                        entry[16..32].try_into().unwrap(),
                    )
                })
            })
            .collect(),
    )
}

/// The seeds of a console's `seeddb.bin`: a count, 12 reserved bytes, then
/// 32 bytes a title, its title ID, little endian, its seed and 8 reserved
/// bytes. Laid out as `encTitleKeys.bin` is, but a 3DS title ID where that
/// has reserved bytes tells them apart. None for any other file.
fn seed_db(bytes: &[u8]) -> Option<Vec<(u64, [u8; 16])>> {
    let count = u32::from_le_bytes(bytes.get(..4)?.try_into().unwrap()) as usize;
    if count == 0 || bytes.len() != 16 + 32 * count || bytes[4..16].iter().any(|&b| b != 0) {
        return None;
    }
    bytes[16..]
        .as_chunks::<32>()
        .0
        .iter()
        .map(|entry| {
            let title_id = u64::from_le_bytes(entry[..8].try_into().unwrap());
            (title_id >> 48 == 0x0004 && entry[24..].iter().all(|&b| b == 0))
                .then(|| (title_id, entry[8..24].try_into().unwrap()))
        })
        .collect()
}

/// The retail XS certificate in a console's `certs.db`, found by its name and
/// checked by its hash, the container around it left unread.
fn find_xs_cert(bytes: &[u8]) -> Option<&[u8]> {
    // the name follows an RSA-2048 signature, the issuer and the key type
    const NAME_OFFSET: usize = 0x184;
    bytes
        .windows(XS_CERT_NAME.len())
        .enumerate()
        .filter(|(at, window)| *at >= NAME_OFFSET && *window == XS_CERT_NAME.as_bytes())
        .filter_map(|(at, _)| bytes.get(at - NAME_OFFSET..at - NAME_OFFSET + 0x300))
        .find(|cert| to_hex(&<sha2::Sha256 as sha2::Digest>::digest(cert)) == XS_CERT_SHA256)
}

/// What packing a 3DS title without its ticket into a CIA needs: the
/// generic ticket built from its imported title key and the XS certificate.
/// None when either is missing.
pub fn load_3ds_generic_ticket(
    data_directory: &Path,
    title_id: u64,
) -> Result<Option<cia_rs::Ticket>> {
    let path = data_directory.join(N3DS_TITLE_KEYS_FILE);
    if !path.is_file() {
        return Ok(None);
    }
    let keys: IndexMap<String, String> = read_named_keys(&path)?.into_iter().collect();
    let (Some(entry), Some(cert)) = (
        keys.get(&format!("{title_id:016X}")),
        keys.get(XS_CERT_NAME),
    ) else {
        return Ok(None);
    };
    let bytes = |hex: &str| -> Option<Vec<u8>> {
        (0..hex.len())
            .step_by(2)
            .map(|at| u8::from_str_radix(hex.get(at..at + 2)?, 16).ok())
            .collect()
    };
    let invalid = || format!("Failed to read \"{}\"", path.display());
    let entry = bytes(entry)
        .filter(|entry| entry.len() == 17)
        .with_context(invalid)?;
    // the XS certificate import-keys checked, as cia-rs expects it
    let xs_cert = bytes(cert)
        .filter(|cert| cert.len() == 0x300 && cert[..4] == [0x00, 0x01, 0x00, 0x04])
        .with_context(|| format!("{}: {XS_CERT_NAME} is no XS certificate", invalid()))?;
    Ok(Some(cia_rs::Ticket::Generic {
        title_key: entry[1..].try_into().unwrap(),
        common_key_index: entry[0],
        xs_cert,
    }))
}

/// The size of the PS Vita key `name`, if it is one oxyromon uses.
fn vita_key_size(name: &str) -> Option<usize> {
    VITA_KEYS
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, size)| *size)
}

/// A 16-byte key, as 32 hex digits.
pub(crate) fn parse_key(hex: &str) -> Option<[u8; 16]> {
    if hex.len() != 32 || !hex.is_ascii() {
        return None;
    }
    let mut key = [0u8; 16];
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(key)
}

/// Add `keys` to the PS3 disc keys kept in `data_directory`, each once, as
/// importing an IRD does with its disc's: how many were new.
pub fn save_ps3_keys(data_directory: &Path, keys: &[[u8; 16]]) -> Result<usize> {
    let path = data_directory.join(PS3_KEYS_FILE);
    let mut all: IndexSet<[u8; 16]> = IndexSet::new();
    if path.is_file() {
        all.extend(load_ps3_keys(&path)?);
    }
    let before = all.len();
    all.extend(keys.iter().copied());
    let added = all.len() - before;
    if added > 0 {
        std::fs::create_dir_all(data_directory)?;
        write_lines(all.iter().map(|key| to_hex(key)), &path)
            .with_context(|| format!("Failed to write \"{}\"", path.display()))?;
    }
    Ok(added)
}

/// The PS3 disc keys `import-keys` keeps, one hex key a line.
pub fn load_ps3_keys(path: &Path) -> Result<Vec<[u8; 16]>> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("Failed to read \"{}\"", path.display()))?;
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| {
            parse_key(line)
                .with_context(|| format!("Failed to read \"{}\": {line} is no key", path.display()))
        })
        .collect()
}

/// The `name = HEX` lines of a Switch or 3DS keys file, as nsz-rs and Azahar
/// read them; none when `path` is not text, or holds keys of another kind.
pub fn read_named_keys(path: &Path) -> Result<Vec<(String, String)>> {
    let bytes =
        std::fs::read(path).with_context(|| format!("Failed to read \"{}\"", path.display()))?;
    let Ok(text) = std::str::from_utf8(&bytes) else {
        return Ok(Vec::new());
    };
    Ok(text
        .lines()
        .filter_map(|line| {
            let (name, value) = line.split_once('=')?;
            let (name, value) = (name.trim(), value.trim());
            (!name.is_empty()
                && !value.is_empty()
                && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                && value.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| (name.to_string(), value.to_uppercase()))
        })
        .collect())
}

/// Whether `name` is one of Azahar's `aes_keys.txt`: a key slot's
/// (`slot0x2CKeyX`), or the key scrambler's generator constant; or a title's
/// seed, `seed_<title ID>`.
fn is_3ds_name(name: &str) -> bool {
    seed_title_id(name).is_some()
        || name == "generatorConstant"
        || name.strip_prefix("slot0x").is_some_and(|rest| {
            rest.len() == 6
                && rest[..2].chars().all(|c| c.is_ascii_hexdigit())
                && matches!(&rest[2..], "KeyX" | "KeyY" | "KeyN")
        })
}

/// The title ID of a `seed_<title ID>` name.
fn seed_title_id(name: &str) -> Option<u64> {
    let id = name.strip_prefix("seed_")?;
    (id.len() == 16)
        .then(|| u64::from_str_radix(id, 16).ok())
        .flatten()
}

/// `name` with a seed's title ID upper case, as `seeddb.bin`'s are written,
/// so that a seed imported again replaces the one before.
fn canonical_3ds_name(name: String) -> String {
    match seed_title_id(&name) {
        Some(title_id) => format!("seed_{title_id:016X}"),
        None => name,
    }
}

/// Whether the 3DS key `name` is an AES key, 16 bytes, rather than an RSA
/// modulus or exponent or an NFC secret.
fn is_3ds_aes_key(name: &str) -> bool {
    is_3ds_name(name)
        || name
            .strip_prefix("common")
            .is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
}

/// Whether `name` is a `title.keys` rights ID rather than a `prod.keys` name.
fn is_rights_id(name: &str) -> bool {
    name.len() == 32 && name.chars().all(|c| c.is_ascii_hexdigit())
}

/// Write `lines` next to `destination`, readable by its owner only, then move
/// them into place, so a failed write leaves the keys as they were.
fn write_lines(lines: impl Iterator<Item = String>, destination: &Path) -> Result<()> {
    let part = destination.with_extension("txt.part");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&part)?;
    for line in lines {
        writeln!(file, "{}", line)?;
    }
    file.sync_all()?;
    std::fs::rename(&part, destination)?;
    Ok(())
}

#[cfg(test)]
mod tests;
