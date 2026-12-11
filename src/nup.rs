//! NUP containers of decrypted Switch and Switch 2 dumps, through the nup-rs
//! crate. A NUP is a ROM of its own, hashed as it is: no official DAT lists
//! one, as it is a decrypted repack, and repacking it changes its hash. What
//! it holds checks itself, each file against its SHA-256.

use super::common::*;
use super::config::HashAlgorithm;
use super::model::*;
use super::progress::*;
use anyhow::{Result, bail};
use indicatif::ProgressBar;
use nup_rs::{Kind, Nup, Package};
use sqlx::SqliteConnection;

pub struct NupRomfile {
    pub romfile: CommonRomfile,
}

impl GetRomfile for NupRomfile {
    fn romfile(&self) -> &CommonRomfile {
        &self.romfile
    }
}

// a NUP is its own ROM, sized and hashed as it is
impl Size for NupRomfile {
    async fn get_size(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
    ) -> Result<u64> {
        self.romfile.get_size(connection, progress_bar).await
    }
}

impl HashAndSize for NupRomfile {
    async fn get_hash_and_size(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        position: usize,
        total: usize,
        hash_algorithm: &HashAlgorithm,
    ) -> Result<(String, u64)> {
        self.romfile
            .get_hash_and_size(connection, progress_bar, position, total, hash_algorithm)
            .await
    }
}

impl Check for NupRomfile {
    async fn check(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        header: &Option<Header>,
        roms: &[&Rom],
    ) -> Result<()> {
        self.romfile
            .check(connection, progress_bar, header, roms)
            .await?;
        print_action(progress_bar, &format!("Verifying \"{}\"", self.romfile));
        let path = self.romfile.path.clone();
        let size = std::fs::metadata(&path)?.len();
        run_blocking(progress_bar, size, move |progress| {
            Nup::open(&path)?.verify(progress)
        })
        .await
    }
}

pub trait AsNup {
    fn as_nup(self) -> Result<NupRomfile>;
}

impl AsNup for CommonRomfile {
    fn as_nup(self) -> Result<NupRomfile> {
        if !self
            .path
            .extension()
            .and_then(|extension| extension.to_str())
            .is_some_and(|extension| extension.eq_ignore_ascii_case(super::mimetype::NUP_EXTENSION))
        {
            bail!("Not a valid nup");
        }
        Ok(NupRomfile { romfile: self })
    }
}

pub async fn get_version() -> Result<String> {
    Ok(String::from("built-in"))
}

/// A container's game, as create-dats lists it: `<Name> [<title ID>]
/// (v<display version>)`, the name and title ID the base package's, the
/// version its newest update's that records one, else its own, and a description naming the
/// updates and DLC it bundles. None without a title name, when the game is
/// named after its file.
pub fn game_name(packages: &[Package]) -> Option<(String, String, String, Option<String>)> {
    // application metadata rides on the base, or on the first package
    let main = packages
        .iter()
        .find(|package| package.kind == Kind::Base)
        .unwrap_or(&packages[0]);
    let name = super::create_dats::switch_name(main.meta.name.as_deref()?);
    let serial = format!("{:016X}", main.title_id);
    let mut updates: Vec<&Package> = packages
        .iter()
        .filter(|package| package.kind == Kind::Update)
        .collect();
    updates.sort_by_key(|package| std::cmp::Reverse(package.version));
    let version = updates
        .iter()
        .find_map(|package| package.meta.display_version.clone())
        .or_else(|| main.meta.display_version.clone());
    let name = match &version {
        Some(version) => format!("{name} [{serial}] (v{version})"),
        None => format!("{name} [{serial}]"),
    };
    let mut bundled: Vec<String> = updates
        .iter()
        .rev()
        .map(|package| match &package.meta.display_version {
            Some(version) => format!("Update v{version}"),
            None => format!("Update {}", package.version),
        })
        .collect();
    bundled.extend(
        packages
            .iter()
            .filter(|package| package.kind == Kind::Addon)
            .map(|package| format!("DLC [{:016X}]", package.title_id)),
    );
    let description = match bundled.is_empty() {
        true => name.clone(),
        false => format!("{name} + {}", bundled.join(" + ")),
    };
    Some((name, description, serial, version))
}

#[cfg(test)]
mod tests;
