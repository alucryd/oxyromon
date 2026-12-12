//! PlayStation Vita game cards, through the psv-rs crate.
//!
//! No-Intro lists a card two ways: its BlackFin DAT the whole card as a
//! BlackFin dumper writes it, a `.psv` imported as it is; its PSVgameSD DAT
//! the card's image alone, an `.img`. A PSVgameSD dump puts a 512-byte
//! `PSV\0` header before that image, and a VCI dump a `VCI\0` one, which hold
//! what the card needs to play: such a dump is kept whole, matched by the
//! image it holds, as a container is.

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
}

impl Check for PsvRomfile {
    async fn check(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        _header: &Option<Header>,
        roms: &[&Rom],
    ) -> Result<()> {
        print_action(progress_bar, &format!("Checking \"{}\"", self.romfile));
        let rom = roms[0];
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
/// its file system names without any key. None when the card holds no game.
pub fn title_id(path: &Path) -> psv_rs::Result<Option<String>> {
    Ok(psv_rs::files(path)?
        .iter()
        .find_map(|file| app_title_id(&file.path)))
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
