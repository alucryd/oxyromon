//! Nintendo Switch NSP/NSZ handling backed by the [`nsz_rs`] crate.
//!
//! This replaces the external `nsz` subprocess. Everything the crate does is
//! synchronous and CPU bound, so each entry point hands its work to the blocking
//! pool rather than occupying a runtime worker for the length of a (de)compression.
//!
//! Keys are handed over as a loader that only runs when needed: decompression
//! is unverified so never needs them, and compression only does for NSPs
//! holding NCAs. Homebrew NSPs, for instance, need no `prod.keys` at all.
//!
//! The keys are those `import-keys` stored in the data directory, `prod.keys`
//! and `title.keys` merged, or else nsz's own `~/.switch/prod.keys`.
//!
//! The flag mapping from the old subprocess calls:
//! - `to_nsp` ran `nsz -D -F` → [`decompress_nsz`] with `fix_padding = false`,
//!   `verify = false`, `strict = false`: the NSP comes back as it went in, its
//!   header as its dumper padded it, where `-F` re-padded it to 0x20 as
//!   nxdumptool does, changing the hashes of every other dump.
//! - `to_nsz` ran `nsz -C -K -L -P` → [`compress_nsp`] with a solid stream
//!   (`block_size_exponent = None`), long-distance matching (`ldm = true`) at the
//!   nsz default level 18, and `fix_padding = false`. The `-K` (keep) behaviour
//!   is inherent to the crate: members it cannot compress are copied verbatim, and
//!   `-P` (always-parse-cnmt) is only needed by the Python tool for metadata.

use super::common::*;
use super::config::*;
use super::import_keys::SWITCH_KEYS_FILE;
use super::mimetype::*;
use super::model::*;
use super::progress::*;
use super::util::*;
use anyhow::{Context, Result, bail};
use indicatif::ProgressBar;
use nsz_rs::keys::Keys;
use nsz_rs::pipeline::{Compression, compress_nsp, decompress_nsz};
use sqlx::SqliteConnection;
use std::io;
use std::path::{Path, PathBuf};

/// zstd level nsz compresses at by default.
const COMPRESSION_LEVEL: i32 = 18;

/// The Switch keys `import-keys` stored, and whether they are those: else
/// `~/.switch/prod.keys`, where nsz keeps them.
pub(crate) fn keys_path() -> Option<(PathBuf, bool)> {
    if let Ok(path) = get_data_directory().map(|directory| directory.join(SWITCH_KEYS_FILE))
        && path.is_file()
    {
        return Some((path, true));
    }
    home_keys_path().map(|path| (path, false))
}

/// `~/.switch/prod.keys`, where nsz keeps the Switch keys.
fn home_keys_path() -> Option<PathBuf> {
    dirs::home_dir().map(|home| home.join(".switch").join("prod.keys"))
}

/// The keys the imported file derives from when it holds only title keys.
fn fallback_keys_path(imported: bool) -> Option<PathBuf> {
    home_keys_path().filter(|fallback| imported && fallback.is_file())
}

/// Load and derive the Switch key set.
///
/// Keys are CRC-verified, matching the external tool's own sanity check: a
/// tampered `prod.keys` is rejected rather than producing garbage output. The
/// imported file holds `title.keys` too, and when it holds nothing else, the
/// keys derive from `~/.switch/prod.keys`.
pub fn load_keys() -> nsz_rs::Result<Keys> {
    let (path, imported) = keys_path().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::NotFound,
            "no Switch keys imported, run import-keys",
        )
    })?;
    let fallback = fallback_keys_path(imported);
    let mut keys = match (Keys::load(&path, true), fallback) {
        (Err(nsz_rs::Error::MissingKey(_)), Some(fallback)) => Keys::load(fallback, true)?,
        (result, _) => result?,
    };
    if imported {
        keys.load_title_keys(&path)?;
    }
    Ok(keys)
}

/// The Switch keys ORE decrypts a game card's or an NSP's NCAs with, found
/// as [`load_keys`] finds them, or `None` without any: its NCAs then go in
/// encrypted. Keys that are there but fail to load are an error.
pub fn load_ore_keys() -> ore_rs::Result<Option<ore_rs::SwitchKeys>> {
    let Some((path, imported)) = keys_path().filter(|(path, _)| path.is_file()) else {
        return Ok(None);
    };
    let mut keys = match (
        ore_rs::SwitchKeys::load(&path),
        fallback_keys_path(imported),
    ) {
        (Err(ore_rs::Error::MissingKey(_)), Some(fallback)) => ore_rs::SwitchKeys::load(&fallback)?,
        (result, _) => result?,
    };
    if imported {
        keys.load_title_keys(&path)?;
    }
    Ok(Some(keys))
}

/// The Switch keys an alloy is built with, found as [`load_keys`] finds them.
pub fn load_alloy_keys() -> Result<alloy::hac::Keys> {
    let (path, imported) = keys_path().context("No Switch keys imported: run import-keys")?;
    alloy::hac::load_keys(&path, fallback_keys_path(imported).as_deref())
        .with_context(|| format!("Failed to read \"{}\"", path.display()))
}

pub struct NspRomfile {
    pub romfile: CommonRomfile,
}

impl GetRomfile for NspRomfile {
    fn romfile(&self) -> &CommonRomfile {
        &self.romfile
    }
}

pub struct NszRomfile {
    pub romfile: CommonRomfile,
}

impl GetRomfile for NszRomfile {
    fn romfile(&self) -> &CommonRomfile {
        &self.romfile
    }
}

impl HashAndSize for NszRomfile {
    async fn get_hash_and_size(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        position: usize,
        total: usize,
        hash_algorithm: &HashAlgorithm,
    ) -> Result<(String, u64)> {
        let tmp_directory = create_tmp_directory(connection).await?;
        let nsp_romfile = self.to_nsp(progress_bar, &tmp_directory).await?;
        let (hash, size) = nsp_romfile
            .romfile
            .get_hash_and_size(connection, progress_bar, position, total, hash_algorithm)
            .await?;
        nsp_romfile.romfile.delete(progress_bar, true).await?;
        Ok((hash, size))
    }
}

impl Check for NszRomfile {
    async fn check(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        header: &Option<Header>,
        roms: &[&Rom],
    ) -> Result<()> {
        print_action(progress_bar, &format!("Checking \"{}\"", self.romfile));
        let tmp_directory = create_tmp_directory(connection).await?;
        let nsp_romfile = self.to_nsp(progress_bar, &tmp_directory).await?;
        nsp_romfile
            .romfile
            .check(connection, progress_bar, header, roms)
            .await?;
        Ok(())
    }
}

pub trait ToNsp {
    async fn to_nsp<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<NspRomfile>;
}

impl ToNsp for NszRomfile {
    async fn to_nsp<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<NspRomfile> {
        start_action(progress_bar, Some("Extracting nsz"));

        print_action(
            progress_bar,
            &format!(
                "Extracting \"{}\"",
                self.romfile.path.file_name().unwrap().to_string_lossy()
            ),
        );

        let path = destination_directory
            .as_ref()
            .join(self.romfile.path.file_name().unwrap())
            .with_extension(NSP_EXTENSION);
        let (input, output) = (self.romfile.path.clone(), path.clone());
        run_blocking(progress_bar, input.metadata()?.len(), move |progress| {
            decompress_nsz(&input, &output, load_keys, false, false, false, progress)
        })
        .await
        .with_context(|| format!("Failed to decompress \"{}\"", self.romfile.path.display()))?;

        stop_action(progress_bar);

        CommonRomfile::from_path(&path)?.as_nsp()
    }
}

pub trait ToNsz {
    async fn to_nsz<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<NszRomfile>;
}

impl ToNsz for NspRomfile {
    async fn to_nsz<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<NszRomfile> {
        start_action(progress_bar, Some("Creating nsz"));

        let path = destination_directory
            .as_ref()
            .join(self.romfile.path.file_name().unwrap())
            .with_extension(NSZ_EXTENSION);

        print_action(
            progress_bar,
            &format!(
                "Creating \"{}\"",
                path.file_name().unwrap().to_string_lossy()
            ),
        );

        let (input, output) = (self.romfile.path.clone(), path.clone());
        let compression = Compression {
            level: COMPRESSION_LEVEL,
            ldm: true,
            block_size_exponent: None,
        };
        run_blocking(progress_bar, input.metadata()?.len(), move |progress| {
            compress_nsp(&input, &output, load_keys, &compression, false, progress)
        })
        .await
        .with_context(|| format!("Failed to compress \"{}\"", self.romfile.path.display()))?;

        stop_action(progress_bar);

        CommonRomfile::from_path(&path)?.as_nsz()
    }
}

pub trait AsNsp {
    fn as_nsp(self) -> Result<NspRomfile>;
}

impl AsNsp for CommonRomfile {
    fn as_nsp(self) -> Result<NspRomfile> {
        if self
            .path
            .extension()
            .unwrap()
            .to_str()
            .unwrap()
            .to_lowercase()
            != NSP_EXTENSION
        {
            bail!("Not a valid nsp");
        }
        Ok(NspRomfile { romfile: self })
    }
}

pub trait AsNsz {
    fn as_nsz(self) -> Result<NszRomfile>;
}

impl AsNsz for CommonRomfile {
    fn as_nsz(self) -> Result<NszRomfile> {
        if self
            .path
            .extension()
            .unwrap()
            .to_str()
            .unwrap()
            .to_lowercase()
            != NSZ_EXTENSION
        {
            bail!("Not a valid nsz");
        }
        Ok(NszRomfile { romfile: self })
    }
}

/// Reported by `info`. A linked library has no version to query at runtime. It never fails, since only compressing NCAs needs keys, but says
/// when they are missing so that isn't first discovered mid-compression.
pub async fn get_version() -> Result<String> {
    Ok(match keys_path().is_some_and(|(path, _)| path.is_file()) {
        true => String::from("built-in"),
        false => String::from("built-in, no Switch keys imported"),
    })
}

#[cfg(test)]
mod tests;
