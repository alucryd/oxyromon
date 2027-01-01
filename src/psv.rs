//! PlayStation Vita game cards, through the psv-rs crate.
//!
//! No-Intro lists a card two ways: its BlackFin DAT the whole card as a
//! BlackFin dumper writes it, a `.psv` imported as it is; its PSVgameSD DAT
//! the card's image alone, an `.img`. A PSVgameSD dump puts a 512-byte
//! `PSV\0` header before that image, and a VCI dump a `VCI\0` one, which hold
//! what the card needs to play: such a dump is kept whole, matched by the
//! image it holds, as a container is, or whole when its DAT lists it so.

use super::common::*;
use super::config::HashAlgorithm;
use super::model::*;
use super::progress::*;
use anyhow::{Context, Result, bail};
use indicatif::ProgressBar;
use sqlx::SqliteConnection;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use tokio::task::spawn_blocking;

/// A dump holding a card's image behind a PSV or VCI header.
pub struct PsvRomfile {
    pub romfile: CommonRomfile,
}

impl GetRomfile for PsvRomfile {
    fn romfile(&self) -> &CommonRomfile {
        &self.romfile
    }
}

impl HashAndSize for PsvRomfile {
    async fn get_hash_and_size(
        &self,
        _connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        position: usize,
        total: usize,
        hash_algorithm: &HashAlgorithm,
    ) -> Result<(String, u64)> {
        progress_bar.reset();
        progress_bar.set_message(format!(
            "Computing {} ({}/{})",
            hash_algorithm, position, total
        ));

        // the image alone, as the DAT lists it
        let path = self.romfile.path.clone();
        let hash_algorithm = *hash_algorithm;
        let bar = progress_bar.clone();
        let (hash, size) = spawn_blocking(move || {
            let image = psv_rs::Image::open(&path)?;
            let mut file = std::fs::File::open(&path)?;
            file.seek(SeekFrom::Start(image.offset))?;
            bar.set_style(get_bytes_progress_style());
            bar.set_length(image.card.size);
            hash_reader(&mut file.take(image.card.size), &bar, &hash_algorithm)
        })
        .await
        .context("PSV reader task failed")??;

        progress_bar.set_message("");

        Ok((hash, size))
    }

    async fn get_whole_hash_and_size(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        position: usize,
        total: usize,
        hash_algorithm: &HashAlgorithm,
    ) -> Result<Option<(String, u64)>> {
        self.romfile
            .get_hash_and_size(connection, progress_bar, position, total, hash_algorithm)
            .await
            .map(Some)
    }
}

impl Check for PsvRomfile {
    async fn check(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        header: &Option<Header>,
        roms: &[&Rom],
    ) -> Result<()> {
        let rom = roms[0];
        // a DAT can also list the dump whole, its header included
        if self.romfile.get_size(connection, progress_bar).await? == rom.size as u64 {
            return self
                .romfile
                .check(connection, progress_bar, header, roms)
                .await;
        }

        print_action(progress_bar, &format!("Checking \"{}\"", self.romfile));
        let hash_algorithm = get_hash_algorithm(rom)?;
        let (hash, size) = self
            .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
            .await?;
        compare_hash_and_size(rom, &hash, size, &hash_algorithm)
    }
}

pub trait AsPsv {
    fn as_psv(self) -> Result<PsvRomfile>;
}

impl AsPsv for CommonRomfile {
    fn as_psv(self) -> Result<PsvRomfile> {
        let image = psv_rs::Image::open(&self.path)?;
        if image.header.is_none() {
            bail!("\"{}\" has no PSV or VCI header", self);
        }
        Ok(PsvRomfile { romfile: self })
    }
}

/// A card's title ID, the folder its game lies in, `app/<title ID>`, which
/// its file system names without any key, and its game's title, from the
/// `sce_sys/param.sfo` there, which the card's PFS leaves plain. None when
/// the card holds no game, or no title is readable.
pub fn title(path: &Path) -> psv_rs::Result<(Option<String>, Option<String>)> {
    let files = psv_rs::files(path)?;
    let Some(title_id) = files.iter().find_map(|file| app_title_id(&file.path)) else {
        return Ok((None, None));
    };
    let param = files.iter().find(|file| {
        file.path.ends_with("/sce_sys/param.sfo")
            && app_title_id(&file.path).as_deref() == Some(title_id.as_str())
    });
    let title = match param {
        // a few KiB at most: a bigger one is not a param.sfo
        Some(file) if file.size <= 1 << 16 => {
            let mut bytes = vec![0; file.size as usize];
            let mut reader = std::fs::File::open(path)?;
            let mut at = 0;
            for &(offset, length) in &file.extents {
                let length = (length as usize).min(bytes.len() - at);
                reader.seek(SeekFrom::Start(offset))?;
                reader.read_exact(&mut bytes[at..at + length])?;
                at += length;
            }
            sfo_title(&bytes)
        }
        _ => None,
    };
    Ok((Some(title_id), title))
}

/// The `TITLE` of a PSF, a `param.sfo`: its header gives where its keys and
/// its values lie and how many entries it has, each 16 bytes from 0x14, the
/// key's offset (u16), the value's format (u16), length, room and offset
/// (u32). None if it is no PSF, or has no title as UTF-8 text.
fn sfo_title(bytes: &[u8]) -> Option<String> {
    let u16_at = |at: usize| Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?));
    let u32_at = |at: usize| Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    if !bytes.starts_with(b"\0PSF") {
        return None;
    }
    let (keys, values, count) = (
        u32_at(0x08)? as usize,
        u32_at(0x0C)? as usize,
        u32_at(0x10)?,
    );
    // no more entries than the bytes hold, whatever the header says
    let count = (count as usize).min(bytes.len().saturating_sub(0x14) / 16);
    (0..count).find_map(|i| {
        let entry = 0x14 + i * 16;
        let key = bytes.get(keys.checked_add(u16_at(entry)? as usize)?..)?;
        let key = &key[..key.iter().position(|&b| b == 0)?];
        // UTF-8, NUL-terminated
        if key != b"TITLE" || u16_at(entry + 2)? != 0x0204 {
            return None;
        }
        let start = values.checked_add(u32_at(entry + 12)? as usize)?;
        let value = bytes.get(start..start.checked_add(u32_at(entry + 4)? as usize)?)?;
        let value = &value[..value.iter().position(|&b| b == 0).unwrap_or(value.len())];
        let title = std::str::from_utf8(value).ok()?.trim();
        (!title.is_empty()).then(|| title.to_string())
    })
}

/// The title ID of a file under `app/<title ID>/`, which a card of several
/// partitions puts under its partition's device, such as `gro0/`.
fn app_title_id(path: &str) -> Option<String> {
    let components: Vec<&str> = path.split('/').collect();
    let app = components.iter().take(2).position(|c| *c == "app")?;
    match components.get(app + 1..)? {
        [title_id, _, ..] => Some(title_id.to_string()),
        _ => None,
    }
}

/// The PS Vita bind key imported with `import-keys` into `data_directory`,
/// which a card's NoNpDrm license is made with.
pub fn bind_key(data_directory: &Path) -> Result<[u8; 16]> {
    let path = data_directory.join(super::import_keys::VITA_KEYS_FILE);
    if !path.is_file() {
        bail!("No PS Vita keys imported, import them with import-keys first");
    }
    let keys = super::import_keys::read_named_keys(&path)?;
    let (_, hex) = keys
        .iter()
        .find(|(name, _)| name == "vita_bind_key")
        .context("The imported PS Vita keys lack vita_bind_key")?;
    let bytes: Option<Vec<u8>> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(hex.get(i..i + 2)?, 16).ok())
        .collect();
    bytes
        .and_then(|bytes| bytes.try_into().ok())
        .context("The imported vita_bind_key is not 16 bytes of hex")
}

/// The region a title ID's prefix stands for, as No-Intro names it: Sony's
/// own titles and others' each have one per region.
pub fn title_id_region(title_id: &str) -> Option<&'static str> {
    match title_id.get(..4)? {
        "PCSA" | "PCSE" => Some("USA"),
        "PCSB" | "PCSF" => Some("Europe"),
        "PCSC" | "PCSG" => Some("Japan"),
        "PCSD" | "PCSH" => Some("Asia"),
        _ => None,
    }
}

pub async fn get_version() -> Result<String> {
    Ok(String::from("built-in"))
}

#[cfg(test)]
mod tests;
