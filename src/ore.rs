//! ORE, oxyROMon's own compressed disc image, by way of ore-rs.
//!
//! An ORE holds a disc image, a cartridge's ROM under its name, or a CD as
//! its cue sheet and tracks: a CD's cue sheet is inside it, so the cue's ROM
//! points to the ORE as its tracks' do. Like RVZ, only writing one from a Wii ISO needs the Wii common
//! key, which `import-keys` stores; an ORE keeps its title keys, so reading
//! one needs none.

use super::common::*;
use super::config::*;
use super::mimetype::*;
use super::model::*;
use super::progress::*;
#[cfg(feature = "server")]
use super::query::StoreIndex;
use super::util::*;
use anyhow::{Context, Result, bail};
use indexmap::IndexMap;
use indicatif::{HumanBytes, ProgressBar};
use ore_rs::{Codec, Options, Profile, Reader, StoreBatch, StoreOptions};
use sqlx::SqliteConnection;
use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::Arc;
use strum::{Display, EnumString, VariantNames};
use tokio::task::spawn_blocking;

#[derive(Display, PartialEq, EnumString, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum OreCompressionAlgorithm {
    /// LZMA2 for a cartridge's ROM, small and read whole, Zstandard for a
    /// disc, the quicker to read
    Auto,
    Zstd,
    Lzma2,
}

#[derive(Display, PartialEq, EnumString, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum OreProfile {
    Stream,
    Archive,
}

impl From<&OreProfile> for Profile {
    fn from(profile: &OreProfile) -> Self {
        match profile {
            OreProfile::Stream => Profile::Stream,
            OreProfile::Archive => Profile::Archive,
        }
    }
}

/// Parity shards a store's segment gets against its 239 data shards: 16
/// adds 6.7% and rebuilds up to 16 damaged blocks in a row of 255, 0 adds
/// nothing and rebuilds nothing.
pub const ORE_STORE_PARITY_RANGE: [usize; 2] = [0, 16];

/// The ID of the system whose ORE store settings, `ORE_STORE`,
/// `ORE_STORE_PARITY`, `ORE_STORE_BATCH` and `ORE_PROFILE`, `system`
/// follows. With `GROUP_SUBSYSTEMS`, systems of separate DATs share their
/// directory, and so one store: its settings are the base system's, the one
/// named as the directory is, so that each system's run does not set the
/// store back to its own. Without a base system imported, or without
/// grouping, a system's settings are its own.
pub async fn store_settings_system_id(
    connection: &mut SqliteConnection,
    system: &System,
) -> Result<i64> {
    if !get_bool(connection, "GROUP_SUBSYSTEMS", Some(system.id)).await {
        return Ok(system.id);
    }
    let directory = get_system_directory(connection, system).await?;
    let base_name = directory.file_name().and_then(|name| name.to_str());
    for other in crate::database::find_systems(connection).await {
        let name = other.custom_name.as_deref().unwrap_or(other.name.trim());
        if Some(name) == base_name && get_system_directory(connection, &other).await? == directory {
            return Ok(other.id);
        }
    }
    Ok(system.id)
}

/// The settings `store_settings_system_id` reads from the base system.
pub const STORE_SETTINGS: [&str; 4] = [
    "ORE_STORE",
    "ORE_STORE_PARITY",
    "ORE_STORE_BATCH",
    "ORE_PROFILE",
];

/// The ID `key` is read from for `system_id`: the base system's for a
/// store setting, as [`store_settings_system_id`] says, so that the web UI
/// writes and shows what the store follows; `system_id` otherwise.
pub async fn settings_system_id(
    connection: &mut SqliteConnection,
    key: &str,
    system_id: Option<i64>,
) -> Result<Option<i64>> {
    if let Some(id) = system_id
        && STORE_SETTINGS.contains(&key)
        && let Some(system) = crate::database::find_system_by_id_opt(connection, id).await
    {
        return Ok(Some(store_settings_system_id(connection, &system).await?));
    }
    Ok(system_id)
}

/// The system's `ORE_STORE_PARITY`.
pub async fn store_parity(connection: &mut SqliteConnection, system_id: i64) -> u8 {
    get_integer(connection, "ORE_STORE_PARITY", Some(system_id))
        .await
        .map_or(16, |parity| parity.min(16) as u8)
}

/// Make the store at `store` with `parity` if missing, or set an existing
/// one's: a segment sealed from now on takes it, and the next compaction
/// seals those sealed otherwise again.
fn prepare_store(store: &Path, parity: u8) -> ore_rs::Result<()> {
    if store.is_dir() {
        return ore_rs::set_parity(store, parity).map(|_| ());
    }
    ore_rs::create_store(
        store,
        &StoreOptions {
            parity,
            ..StoreOptions::default()
        },
    )
}

/// How OREs go into a system's store: a run's at once, which writes the
/// least, or a game's at a time, each committed with its game.
#[derive(Display, PartialEq, EnumString, VariantNames)]
#[strum(serialize_all = "lowercase")]
pub enum OreStoreBatch {
    Run,
    Game,
}

pub struct OreRomfile {
    pub romfile: CommonRomfile,
}

impl GetRomfile for OreRomfile {
    fn romfile(&self) -> &CommonRomfile {
        &self.romfile
    }
}

impl HashAndSize for OreRomfile {
    async fn get_hash_and_size(
        &self,
        _connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        position: usize,
        total: usize,
        hash_algorithm: &HashAlgorithm,
    ) -> Result<(String, u64)> {
        self.hash(progress_bar, position, total, hash_algorithm, None)
            .await
    }

    async fn get_whole_hash_and_size(
        &self,
        _connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        position: usize,
        total: usize,
        hash_algorithm: &HashAlgorithm,
    ) -> Result<Option<(String, u64)>> {
        let reader = Reader::inspect(&self.romfile.path)?;
        if !holds_card_image(&reader) {
            return Ok(None);
        }
        self.hash(
            progress_bar,
            position,
            total,
            hash_algorithm,
            Some(reader.size()),
        )
        .await
        .map(Some)
    }
}

impl OreRomfile {
    /// Hashed as it decodes, with no ISO written out. `listed_size` is its ROM's, when known.
    async fn hash(
        &self,
        progress_bar: &ProgressBar,
        position: usize,
        total: usize,
        hash_algorithm: &HashAlgorithm,
        listed_size: Option<u64>,
    ) -> Result<(String, u64)> {
        progress_bar.reset();
        progress_bar.set_message(format!(
            "Computing {} ({}/{})",
            hash_algorithm, position, total
        ));

        let path = &self.romfile.path;
        let (hash, size) = hash_disc(path, progress_bar, hash_algorithm, listed_size).await?;

        progress_bar.set_message("");

        Ok((hash, size))
    }
}

impl Check for OreRomfile {
    async fn check(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        header: &Option<Header>,
        roms: &[&Rom],
    ) -> Result<()> {
        print_action(progress_bar, &format!("Checking \"{}\"", self.romfile));

        // A CD's files, written out and checked one by one
        if self.is_cd()? {
            let tmp_directory = create_tmp_directory(connection).await?;
            let cue_name = roms
                .iter()
                .find(|rom| rom.name.ends_with(CUE_EXTENSION))
                .map(|rom| rom.name.as_str());
            let cue_bin_romfile = self
                .to_cue_bin_files(progress_bar, &tmp_directory.path(), cue_name)
                .await?;
            let files = [
                std::slice::from_ref(&cue_bin_romfile.cue_romfile),
                cue_bin_romfile.bin_romfiles.as_slice(),
            ]
            .concat();
            for rom in roms {
                let file = files
                    .iter()
                    .find(|file| file.path.file_name().unwrap().to_str() == Some(&rom.name))
                    .with_context(|| format!("\"{}\" is not in \"{}\"", rom.name, self.romfile))?;
                file.check(connection, progress_bar, &None, &[rom]).await?;
            }
            return Ok(());
        }

        // A Wii U title's files, or a game's of several ROMs, written out
        // as its folder and checked one by one
        if self.is_folder()? {
            let tmp_directory = create_tmp_directory(connection).await?;
            let folder = tmp_directory.path().join("files");
            for (file, rom) in self
                .to_files(progress_bar, &folder, roms)
                .await?
                .iter()
                .zip(roms)
            {
                file.check(connection, progress_bar, &None, &[rom]).await?;
            }
            return Ok(());
        }

        // No GameCube or Wii DAT declares a header, but honour one the long
        // way round if one ever shows up
        if header.is_none() {
            let rom = roms[0];
            let hash_algorithm = get_hash_algorithm(rom)?;
            let listed_size = Some(rom.size as u64);
            let (hash, size) = self
                .hash(progress_bar, 1, 1, &hash_algorithm, listed_size)
                .await?;
            return compare_hash_and_size(rom, &hash, size, &hash_algorithm);
        }

        let tmp_directory = create_tmp_directory(connection).await?;
        let iso_romfile = self.to_iso(progress_bar, &tmp_directory.path()).await?;
        iso_romfile
            .romfile
            .check(connection, progress_bar, header, roms)
            .await?;
        Ok(())
    }
}

impl ToIso for OreRomfile {
    async fn to_iso<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<IsoRomfile> {
        progress_bar.set_message("Extracting ore");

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
            .with_extension(ISO_EXTENSION);

        let (input, output) = (self.romfile.path.clone(), path.clone());
        run_blocking(progress_bar, input.metadata()?.len(), move |progress| {
            ore_rs::decompress(&input, &output, progress)
        })
        .await
        .with_context(|| format!("Failed to extract \"{}\"", self.romfile.path.display()))?;

        stop_action(progress_bar);

        CommonRomfile::from_path(&path)?.as_iso()
    }
}

impl OreRomfile {
    /// Whether it holds a CD rather than a disc image.
    pub fn is_cd(&self) -> Result<bool> {
        Ok(cd_files(&self.romfile.path)?.is_some())
    }

    /// Whether it holds a Wii U eShop title, a NUS folder's files.
    pub fn is_title(&self) -> Result<bool> {
        Ok(Reader::inspect(&self.romfile.path)?.is_title())
    }

    /// Whether it holds a PlayStation Network package, its licence beside
    /// it when it has one.
    pub fn is_package(&self) -> Result<bool> {
        Ok(Reader::inspect(&self.romfile.path)?.is_package())
    }

    /// Whether it holds a game's ROMs, several, a floppy's disks or a
    /// cartridge's chips, each a file of its own.
    pub fn is_set(&self) -> Result<bool> {
        Ok(Reader::inspect(&self.romfile.path)?.is_set())
    }

    /// Whether it holds a folder of files: a title's or a set's.
    pub fn is_folder(&self) -> Result<bool> {
        let reader = Reader::inspect(&self.romfile.path)?;
        Ok(reader.is_folder())
    }

    /// Write a Wii U title's or a set's ORE out as its folder, `folder`, a
    /// title's ticket beside its files: the files `roms` name, in their
    /// order.
    pub async fn to_files(
        &self,
        progress_bar: &ProgressBar,
        folder: &Path,
        roms: &[&Rom],
    ) -> Result<Vec<CommonRomfile>> {
        self.extract_files(progress_bar, folder).await?;
        roms.iter()
            .map(|rom| {
                let path = folder.join(&rom.name);
                if !path.is_file() {
                    bail!("\"{}\" is not in \"{}\"", rom.name, self.romfile);
                }
                CommonRomfile::from_path(&path)
            })
            .collect()
    }

    /// Write a Wii U title's or a set's ORE out as its folder, `folder`,
    /// every file it holds, a title's ticket included.
    pub async fn extract_files(&self, progress_bar: &ProgressBar, folder: &Path) -> Result<()> {
        progress_bar.set_message("Extracting ore");
        print_action(
            progress_bar,
            &format!(
                "Extracting \"{}\"",
                self.romfile.path.file_name().unwrap().to_string_lossy()
            ),
        );
        let (input, output) = (self.romfile.path.clone(), folder.to_path_buf());
        run_blocking(progress_bar, input.metadata()?.len(), move |progress| {
            ore_rs::decompress(&input, &output, progress)
        })
        .await
        .with_context(|| format!("Failed to extract \"{}\"", self.romfile.path.display()))?;
        stop_action(progress_bar);
        Ok(())
    }

    /// The files [`Self::extract_files`] writes in `folder`, those no ROM names too, which
    /// the ORE alone may hold, as a title's ticket.
    pub fn files_in(&self, folder: &Path) -> Result<Vec<PathBuf>> {
        let reader = Reader::inspect(&self.romfile.path)?;
        let files = reader.files()?.into_iter().map(|(name, ..)| name);
        let ticket = reader.ticket().map(|(name, _)| name.to_owned());
        Ok(files.chain(ticket).map(|name| folder.join(name)).collect())
    }

    /// Whether the CD it holds has an SBI, which no ROM names and it alone may hold.
    pub fn has_sbi(&self) -> Result<bool> {
        let reader = Reader::inspect(&self.romfile.path)?;
        let mut views = reader.identity().map(|(view, ..)| Path::new(view));
        Ok(views.any(|view| has_extension(view, "sbi")))
    }

    /// Whether it holds a PS Vita game card's dump whose ROM, its image, lies
    /// behind a PSV or VCI header, which its `image` identity names.
    pub fn is_headered_card(&self) -> Result<bool> {
        Ok(holds_card_image(&Reader::inspect(&self.romfile.path)?))
    }

    /// Whether it holds a cartridge's ROM rather than a disc.
    pub fn is_rom(&self) -> Result<bool> {
        Ok(Reader::inspect(&self.romfile.path)?.file_name().is_some())
    }

    /// Write a cartridge's ORE out as its ROM, named `name`; a game card's
    /// dump holding its ROM, an image, behind a header under `name` with the
    /// dump's own extension, as it was imported.
    pub async fn to_rom<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        name: &str,
    ) -> Result<CommonRomfile> {
        let reader = Reader::inspect(&self.romfile.path)?;
        let extension = reader
            .file_name()
            .and_then(|file_name| Path::new(file_name).extension())
            .and_then(|extension| extension.to_str())
            // the file name comes from the ORE: only a card dump's own extensions
            .filter(|extension| [PSV_EXTENSION, VCI_EXTENSION].contains(extension));
        let name = match extension {
            Some(extension) if holds_card_image(&reader) => Path::new(name)
                .with_extension(extension)
                .to_string_lossy()
                .into_owned(),
            _ => name.to_owned(),
        };
        progress_bar.set_message("Extracting ore");
        print_action(progress_bar, &format!("Extracting \"{}\"", self.romfile));
        let path = destination_directory.as_ref().join(&name);
        let (input, output) = (self.romfile.path.clone(), path.clone());
        run_blocking(progress_bar, input.metadata()?.len(), move |progress| {
            ore_rs::decompress(&input, &output, progress)
        })
        .await
        .with_context(|| format!("Failed to extract \"{}\"", self.romfile.path.display()))?;
        stop_action(progress_bar);
        CommonRomfile::from_path(&path)
    }

    /// Write a CD ORE out as its cue sheet, named `cue_name` or as it was
    /// compressed, its tracks, under the names the cue sheet gives them, and
    /// an SBI it holds beside them.
    pub async fn to_cue_bin_files<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        cue_name: Option<&str>,
    ) -> Result<CueBinRomfile> {
        let Some(mut names) = cd_files(&self.romfile.path)? else {
            bail!("\"{}\" does not hold a CD", self.romfile);
        };
        progress_bar.set_message("Extracting ore");
        print_action(
            progress_bar,
            &format!(
                "Extracting \"{}\"",
                self.romfile.path.file_name().unwrap().to_string_lossy()
            ),
        );

        if let Some(cue_name) = cue_name {
            names[0] = cue_name.to_string();
        }
        let directory = destination_directory.as_ref();
        let (input, output) = (self.romfile.path.clone(), directory.join(&names[0]));
        run_blocking(progress_bar, input.metadata()?.len(), move |progress| {
            ore_rs::decompress(&input, &output, progress)
        })
        .await
        .with_context(|| format!("Failed to extract \"{}\"", self.romfile.path.display()))?;

        stop_action(progress_bar);

        let mut bin_romfiles = vec![];
        for name in &names[1..] {
            bin_romfiles.push(CommonRomfile::from_path(&directory.join(name))?);
        }
        CommonRomfile::from_path(&directory.join(&names[0]))?.as_cue_bin(bin_romfiles)
    }
}

impl OreRomfile {
    /// Put the cue sheet at `cue` in this CD ORE in place of its own, under
    /// `name`, writing its metadata alone again: the cue sheet must describe
    /// the tracks it holds.
    pub async fn replace_cue(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        cue: &Path,
        name: &str,
    ) -> Result<()> {
        // ore-rs names the cue sheet after its file
        let tmp_directory = create_tmp_directory(connection).await?;
        let named = tmp_directory.path().join(name);
        tokio::fs::copy(cue, &named).await?;

        print_action(
            progress_bar,
            &format!("Writing \"{}\" into \"{}\"", name, self.romfile),
        );
        let input = self.romfile.path.clone();
        run_blocking(progress_bar, input.metadata()?.len(), move |progress| {
            ore_rs::replace_cue(&input, &input, &named, progress)
        })
        .await
        .with_context(|| format!("Failed to write \"{}\" into \"{}\"", name, self.romfile))?;
        stop_action(progress_bar);
        Ok(())
    }
}

pub trait ToOre {
    async fn to_ore<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        compression_algorithm: &OreCompressionAlgorithm,
        profile: &OreProfile,
    ) -> Result<OreRomfile>;
}

impl ToOre for IsoRomfile {
    async fn to_ore<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        compression_algorithm: &OreCompressionAlgorithm,
        profile: &OreProfile,
    ) -> Result<OreRomfile> {
        let size = self.romfile.path.metadata()?.len();
        compress(
            progress_bar,
            &self.romfile.path,
            destination_directory.as_ref(),
            compression_algorithm,
            profile,
            size,
            None,
            None,
            None,
            Vec::new(),
        )
        .await
    }
}

impl IsoRomfile {
    /// [`ToOre::to_ore`], into `sink` when there is one: a thin ORE, landing
    /// when its batch is committed.
    pub async fn to_ore_into<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        compression_algorithm: &OreCompressionAlgorithm,
        profile: &OreProfile,
        sink: Option<&mut StoreSink>,
        disc_keys: Vec<ore_rs::Key>,
    ) -> Result<OreRomfile> {
        let size = self.romfile.path.metadata()?.len();
        compress(
            progress_bar,
            &self.romfile.path,
            destination_directory.as_ref(),
            compression_algorithm,
            profile,
            size,
            None,
            None,
            sink,
            disc_keys,
        )
        .await
    }
}

/// A cartridge's ROM: of `platform` when its system names one, which
/// ore-rs takes whole; otherwise if its header says it is one ore-rs knows.
/// Into `sink` when there is one, as [`IsoRomfile::to_ore_into`].
impl CommonRomfile {
    pub async fn to_ore_rom<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        compression_algorithm: &OreCompressionAlgorithm,
        profile: &OreProfile,
        platform: Option<&'static str>,
        sink: Option<&mut StoreSink>,
    ) -> Result<OreRomfile> {
        let size = self.path.metadata()?.len();
        compress(
            progress_bar,
            &self.path,
            destination_directory.as_ref(),
            compression_algorithm,
            profile,
            size,
            platform,
            None,
            sink,
            Vec::new(),
        )
        .await
    }
}

/// A game's ROMs, several, the files of `folder`, of `platform`, into one
/// ORE in `destination_directory` named after the folder; into `sink`'s
/// store when there is one, as [`IsoRomfile::to_ore_into`].
pub async fn rom_set_to_ore(
    progress_bar: &ProgressBar,
    folder: &Path,
    destination_directory: &Path,
    compression_algorithm: &OreCompressionAlgorithm,
    profile: &OreProfile,
    platform: &'static str,
    sink: Option<&mut StoreSink>,
) -> Result<OreRomfile> {
    let mut size = 0;
    for entry in std::fs::read_dir(folder)? {
        size += entry?.metadata()?.len();
    }
    compress(
        progress_bar,
        folder,
        destination_directory,
        compression_algorithm,
        profile,
        size,
        Some(platform),
        None,
        sink,
        Vec::new(),
    )
    .await
}

/// The ROMs of `games` by the ORE they are in, a game's ROMs together when
/// it is one ORE; a ROM not converted yet, as a failed run leaves it, is
/// left out.
pub fn by_ore(
    games: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: &HashMap<i64, Romfile>,
) -> IndexMap<i64, Vec<Rom>> {
    let mut ores: IndexMap<i64, Vec<Rom>> = IndexMap::new();
    for rom in games.into_values().flatten() {
        let id = rom.romfile_id.unwrap();
        if romfiles_by_id[&id].path.ends_with(ORE_EXTENSION) {
            ores.entry(id).or_default().push(rom);
        }
    }
    ores
}

/// The cartridge or floppy platform ore-rs knows a system's ROMs as, by
/// its DAT's name, any suffix such as `(Headered)` aside: its ROMs are then
/// taken whole, a game of several ROMs one ORE, the DAT vouching for them,
/// whether or not they carry a header.
pub fn cartridge_platform(system: &System) -> Option<&'static str> {
    let name = system.name.split(" (").next().unwrap_or_default();
    Some(match name {
        "Atari - Atari 2600" | "Atari - 2600" => "a2600",
        "Atari - Atari 5200" | "Atari - 5200" => "a5200",
        "Atari - Atari 7800" | "Atari - 7800" => "a7800",
        "Atari - Atari Jaguar" | "Atari - Jaguar" => "jaguar",
        "Atari - Atari Lynx" | "Atari - Lynx" => "lynx",
        "Atari - Atari ST" | "Atari - ST" => "st",
        "Bandai - WonderSwan" => "ws",
        "Bandai - WonderSwan Color" => "wsc",
        "Coleco - ColecoVision" => "colecovision",
        "Commodore - Amiga" => "amiga",
        "Magnavox - Odyssey 2" | "Magnavox - Odyssey2" => "odyssey2",
        "NEC - PC Engine - TurboGrafx-16" | "NEC - PC Engine - TurboGrafx 16" => "pce",
        "NEC - PC Engine SuperGrafx" => "sgx",
        "Nintendo - Family Computer Disk System" => "fds",
        "Nintendo - Game Boy" => "gb",
        "Nintendo - Game Boy Advance" => "gba",
        "Nintendo - Game Boy Color" => "gbc",
        "Nintendo - Nintendo 64" => "n64",
        "Nintendo - Nintendo 64DD" => "n64dd",
        // A card image; the eShop's DATs list CIAs' contents
        "Nintendo - Nintendo 3DS" | "Nintendo - New Nintendo 3DS"
            if !system.name.contains("(Digital)") =>
        {
            "3ds"
        }
        "Nintendo - Nintendo DS" => "nds",
        "Nintendo - Nintendo DSi" => "dsi",
        "Nintendo - Nintendo Entertainment System" => "nes",
        "Nintendo - Pokemon Mini" => "pokemini",
        "Nintendo - Satellaview" => "satellaview",
        "Nintendo - Sufami Turbo" => "sufami",
        "Nintendo - Super Nintendo Entertainment System" => "snes",
        "Nintendo - Virtual Boy" => "vb",
        "SNK - NeoGeo Pocket" => "ngp",
        "SNK - NeoGeo Pocket Color" => "ngpc",
        "Sega - 32X" => "32x",
        "Sega - Game Gear" => "gg",
        "Sega - Master System - Mark III" => "sms",
        "Sega - Mega Drive - Genesis" => "md",
        "Sega - SG-1000" | "Sega - SG-1000 - SC-3000" => "sg1000",
        // A game card's dump, which ore-rs tells by what it holds; a DAT of
        // VCI dumps, which No-Intro has none of, lists their images as the
        // PSVgameSD one does
        "Sony - PlayStation Vita"
            if ["(BlackFinPSV)", "(PSVgameSD)", "(VCI)"]
                .iter()
                .any(|tag| system.name.contains(tag)) =>
        {
            "vita"
        }
        _ => return None,
    })
}

/// The keys `import-keys` keeps in `file`, loaded by `load`, or `None`, told
/// why, without them: what they decrypt, `what`, then goes in encrypted.
fn load_keys<K>(
    progress_bar: &ProgressBar,
    file: &str,
    system: &str,
    what: &str,
    load: fn(&Path) -> ore_rs::Result<K>,
) -> Option<Arc<K>> {
    let path = get_data_directory().ok()?.join(file);
    if !path.is_file() {
        print_warning(
            progress_bar,
            &format!("No {system} keys imported, {what} go in encrypted"),
        );
        return None;
    }
    match load(&path) {
        Ok(keys) => Some(Arc::new(keys)),
        Err(error) => {
            print_warning(
                progress_bar,
                &format!("Failed to read the {system} keys, {what} go in encrypted: {error}"),
            );
            None
        }
    }
}

/// Ask for keys if any NCCH lacks NoCrypto, including manuals and updates.
fn is_encrypted_ctr_card(source: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut file) = std::fs::File::open(source) else {
        return false;
    };
    let mut ncsd = [0; 0x200];
    if file.read_exact(&mut ncsd).is_err() || &ncsd[0x100..0x104] != b"NCSD" {
        return false;
    }
    ncsd[0x120..0x160].as_chunks::<8>().0.iter().any(|entry| {
        let [a, b, c, d, ..] = *entry;
        let at = u64::from(u32::from_le_bytes([a, b, c, d])) * 0x200;
        let mut ncch = [0; 0x200];
        entry[4..] != [0; 4]
            && file.seek(SeekFrom::Start(at)).is_ok()
            && file.read_exact(&mut ncch).is_ok()
            && &ncch[0x100..0x104] == b"NCCH"
            && ncch[0x18F] & 4 == 0
    })
}

/// The Switch keys an ORE's NCAs are decrypted with, a warning telling when
/// there are none.
fn load_switch_keys(progress_bar: &ProgressBar) -> Option<Arc<ore_rs::SwitchKeys>> {
    match super::nsz::load_ore_keys() {
        Ok(Some(keys)) => Some(Arc::new(keys)),
        Ok(None) => {
            print_warning(
                progress_bar,
                "No Switch keys imported, its NCAs go in encrypted",
            );
            None
        }
        Err(error) => {
            print_warning(
                progress_bar,
                &format!("Failed to read the Switch keys, its NCAs go in encrypted: {error:#}"),
            );
            None
        }
    }
}

/// Warn of a ROM, or each of a set's, whose header disagrees with its system,
/// which it is taken whole as all the same.
fn warn_header_mismatch(progress_bar: &ProgressBar, source: &Path, platform: &str) -> Result<()> {
    let roms = match source.is_dir() {
        true => std::fs::read_dir(source)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<std::io::Result<Vec<PathBuf>>>()?,
        false => vec![source.to_path_buf()],
    };
    for rom in roms {
        if ore_rs::cartridge_header_matches(&rom, platform)? == Some(false) {
            print_warning(
                progress_bar,
                &format!(
                    "\"{}\" has no {} header, taken as its DAT says",
                    rom.file_name().unwrap().to_string_lossy(),
                    platform
                ),
            );
        }
    }
    Ok(())
}

/// Compress `source`, an ISO, a ROM or a cue sheet, into `destination_directory`,
/// `size` the input bytes the progress bar counts; into `sink`'s store when
/// there is one, the ORE landing once the sink is committed.
#[allow(clippy::too_many_arguments)]
async fn compress(
    progress_bar: &ProgressBar,
    source: &Path,
    destination_directory: &Path,
    compression_algorithm: &OreCompressionAlgorithm,
    profile: &OreProfile,
    size: u64,
    platform: Option<&'static str>,
    ctr_names: Option<HashMap<String, String>>,
    sink: Option<&mut StoreSink>,
    disc_keys: Vec<ore_rs::Key>,
) -> Result<OreRomfile> {
    progress_bar.set_message("Creating ore");

    // A folder's name may hold a dot, which is not an extension
    let path = match source.is_dir() {
        true => destination_directory.join(format!(
            "{}.{ORE_EXTENSION}",
            source.file_name().unwrap().to_string_lossy()
        )),
        false => destination_directory
            .join(source.file_name().unwrap())
            .with_extension(ORE_EXTENSION),
    };

    print_action(
        progress_bar,
        &format!(
            "Creating \"{}\"",
            path.file_name().unwrap().to_string_lossy()
        ),
    );

    let options = Options {
        profile: profile.into(),
        codec: match compression_algorithm {
            OreCompressionAlgorithm::Auto => ore_rs::default_codec(source, platform)?,
            OreCompressionAlgorithm::Zstd => Codec::Zstd,
            OreCompressionAlgorithm::Lzma2 => Codec::Lzma2,
        },
        platform,
        switch_keys: match has_extension(source, NSP_EXTENSION)
            || has_extension(source, XCI_EXTENSION)
        {
            true => load_switch_keys(progress_bar),
            false => None,
        },
        // a BlackFin dump has no header, and so no card secret: its files
        // stay encrypted, keys or not
        vita_keys: match has_extension(source, PSV_EXTENSION)
            || has_extension(source, VCI_EXTENSION)
        {
            true => load_keys(
                progress_bar,
                super::import_keys::VITA_KEYS_FILE,
                "PS Vita",
                "its files",
                ore_rs::VitaKeys::load,
            ),
            false => None,
        },
        ctr_names,
        ctr_keys: match ore_rs::is_ctr_title_folder(source)
            || (platform == Some("3ds") && is_encrypted_ctr_card(source))
        {
            true => load_keys(
                progress_bar,
                super::import_keys::N3DS_KEYS_FILE,
                "3DS",
                "its contents",
                ore_rs::CtrKeys::load,
            ),
            false => None,
        },
    };
    if let Some(platform) = platform {
        warn_header_mismatch(progress_bar, source, platform)?;
    }
    // a PS3 disc's key is told among them by what it decrypts
    let mut keys = load_wii_keys()?;
    keys.extend(disc_keys);
    let result = match sink {
        Some(sink) => {
            sink.compress(progress_bar, source, &path, options, keys, size)
                .await
        }
        None => {
            let (input, output) = (source.to_path_buf(), path.clone());
            run_blocking(progress_bar, size, move |progress| {
                ore_rs::compress(&input, &output, &options, &keys, progress)
            })
            .await
            .map(|_| ())
        }
    };
    result
        .map_err(|error| match error.downcast_ref() {
            Some(ore_rs::Error::MissingKey(_)) => error.context(
                "A Wii disc needs the Wii common key, a Wii U disc its disc key and the Wii U \
                 common key, a Wii U title the Wii U common key: run import-keys",
            ),
            _ => error,
        })
        .with_context(|| format!("Failed to create \"{}\"", path.display()))?;

    stop_action(progress_bar);

    CommonRomfile::from_path(&path)?.as_ore()
}

/// A Wii U WUX, or a NUS folder holding a title, an update or a DLC, into
/// an ORE in `destination_directory`, named after it; into `sink`'s store
/// when there is one.
pub async fn wiiu_to_ore(
    progress_bar: &ProgressBar,
    source: &Path,
    ctr_names: Option<HashMap<String, String>>,
    destination_directory: &Path,
    compression_algorithm: &OreCompressionAlgorithm,
    profile: &OreProfile,
    sink: Option<&mut StoreSink>,
) -> Result<OreRomfile> {
    let size = match source.is_dir() {
        // files only, as orers counts them
        true => std::fs::read_dir(source)?
            .map(|entry| entry.and_then(|entry| entry.metadata()))
            .filter(|metadata| metadata.as_ref().map_or(true, |m| m.is_file()))
            .map(|metadata| metadata.map(|m| m.len()))
            .sum::<std::io::Result<u64>>()?,
        false => source.metadata()?.len(),
    };
    compress(
        progress_bar,
        source,
        destination_directory,
        compression_algorithm,
        profile,
        size,
        None,
        ctr_names,
        sink,
        Vec::new(),
    )
    .await
}

/// A PlayStation Network entry, its staged folder holding the PKG and its
/// licence when the library has one, into an ORE in
/// `destination_directory`, named after it; into `sink`'s store when
/// there is one. ore-rs recognises the folder by its package.
pub async fn psn_to_ore(
    progress_bar: &ProgressBar,
    folder: &Path,
    destination_directory: &Path,
    compression_algorithm: &OreCompressionAlgorithm,
    profile: &OreProfile,
    sink: Option<&mut StoreSink>,
) -> Result<OreRomfile> {
    // files only, as orers counts them
    let size = std::fs::read_dir(folder)?
        .map(|entry| entry.and_then(|entry| entry.metadata()))
        .filter(|metadata| metadata.as_ref().map_or(true, |m| m.is_file()))
        .map(|metadata| metadata.map(|m| m.len()))
        .sum::<std::io::Result<u64>>()?;
    compress(
        progress_bar,
        folder,
        destination_directory,
        compression_algorithm,
        profile,
        size,
        None,
        None,
        sink,
        Vec::new(),
    )
    .await
}

impl ToOre for CueBinRomfile {
    async fn to_ore<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        compression_algorithm: &OreCompressionAlgorithm,
        profile: &OreProfile,
    ) -> Result<OreRomfile> {
        let size: u64 = self
            .bin_romfiles
            .iter()
            .map(|romfile| romfile.path.metadata().map(|metadata| metadata.len()))
            .sum::<std::io::Result<u64>>()?;
        // ore-rs reads the tracks the cue sheet names from beside it
        compress(
            progress_bar,
            &self.cue_romfile.path,
            destination_directory.as_ref(),
            compression_algorithm,
            profile,
            size,
            None,
            None,
            None,
            Vec::new(),
        )
        .await
    }
}

/// A run's OREs written straight into their system's store, as `ORE_STORE`
/// asks, rather than standalone and then attached: compressed once. A thin
/// ORE lands when its batch is committed, a run's or a game's as
/// `ORE_STORE_BATCH` says; until then neither it nor the database exists,
/// so a game is checked and persisted after [`StoreSink::commit`], and a
/// run that fails before leaves the originals and the database as they were.
pub struct StoreSink {
    store: PathBuf,
    parity: u8,
    pub per_game: bool,
    batch: Option<StoreBatch>,
}

impl StoreSink {
    /// The system's sink, or `None` when its `ORE_STORE` is off.
    pub async fn open(connection: &mut SqliteConnection, system: &System) -> Result<Option<Self>> {
        let settings_id = store_settings_system_id(connection, system).await?;
        if !get_bool(connection, "ORE_STORE", Some(settings_id)).await {
            return Ok(None);
        }
        let per_game = OreStoreBatch::from_str(
            &get_string(connection, "ORE_STORE_BATCH", Some(settings_id))
                .await
                .unwrap(),
        )
        .unwrap()
            == OreStoreBatch::Game;
        Ok(Some(Self {
            store: system_store(connection, system).await?,
            parity: store_parity(connection, settings_id).await,
            per_game,
            batch: None,
        }))
    }

    async fn compress(
        &mut self,
        progress_bar: &ProgressBar,
        input: &Path,
        output: &Path,
        options: Options,
        keys: Vec<ore_rs::Key>,
        size: u64,
    ) -> Result<()> {
        let (input, output) = (input.to_path_buf(), output.to_path_buf());
        self.write(
            progress_bar,
            size,
            options,
            move |batch, options, progress| {
                batch.compress(&input, &output, options, &keys, progress)?;
                Ok(())
            },
        )
        .await
    }

    /// Write a game into the batch with `work`, on the blocking pool, the
    /// batch opened with `options` for the first; `size` the bytes the
    /// progress bar counts. A game refused leaves the batch as it was, for
    /// the next.
    pub async fn write(
        &mut self,
        progress_bar: &ProgressBar,
        size: u64,
        options: Options,
        work: impl FnOnce(&mut StoreBatch, &Options, &mut dyn FnMut(u64)) -> Result<()> + Send + 'static,
    ) -> Result<()> {
        let (store, parity, batch) = (self.store.clone(), self.parity, self.batch.take());
        let (batch, result) = run_blocking(progress_bar, size, move |progress| {
            let mut batch = match batch {
                Some(batch) => batch,
                None => {
                    prepare_store(&store, parity)?;
                    StoreBatch::open(&store, &options)?
                }
            };
            let result = work(&mut batch, &options, progress);
            Ok::<_, ore_rs::Error>((batch, result))
        })
        .await?;
        self.batch = Some(batch);
        result
    }

    /// Commit what was written, landing its thin OREs.
    pub async fn commit(&mut self, progress_bar: &ProgressBar) -> Result<()> {
        let Some(batch) = self.batch.take() else {
            return Ok(());
        };
        print_action(
            progress_bar,
            &format!("Committing \"{}\"", self.store.display()),
        );
        run_blocking(progress_bar, batch.unsealed(), move |progress| {
            batch.commit(progress)
        })
        .await
        .context("Failed to commit the system's ORE store")?;
        stop_action(progress_bar);
        Ok(())
    }
}

/// Write `ore` to `destination` as a standalone ORE, for it to leave its
/// system: a thin one detached, its chunks out of its store, a standalone
/// one copied.
pub async fn export_ore(
    progress_bar: &ProgressBar,
    ore: &OreRomfile,
    destination: &Path,
) -> Result<()> {
    let reader = Reader::inspect(&ore.romfile.path)
        .with_context(|| format!("Failed to read \"{}\"", ore.romfile))?;
    if reader.store_uuid().is_none() {
        return copy_file(progress_bar, &ore.romfile.path, &destination, false).await;
    }
    print_action(
        progress_bar,
        &format!(
            "Detaching \"{}\" to \"{}\"",
            ore.romfile,
            destination.display()
        ),
    );
    let options = Options {
        profile: reader.profile()?,
        codec: reader.codec(),
        ..Options::default()
    };
    let (input, output) = (ore.romfile.path.clone(), destination.to_path_buf());
    run_blocking(progress_bar, input.metadata()?.len(), move |progress| {
        ore_rs::detach(&input, &output, &options, progress)
    })
    .await
    .with_context(|| format!("Failed to detach \"{}\"", ore.romfile))?;
    stop_action(progress_bar);
    Ok(())
}

/// Write a game's ORE out as the files it holds into `directory`, under the
/// names `roms` give them: a CD's cue sheet and tracks, a title's or a
/// set's files, a cartridge's ROM, or a disc's ISO. A thin ORE reads through its store, where it is.
pub async fn ore_to_files(
    progress_bar: &ProgressBar,
    ore: &OreRomfile,
    roms: &[Rom],
    directory: &Path,
) -> Result<Vec<CommonRomfile>> {
    if ore.is_cd()? {
        let cue_name = roms
            .iter()
            .find(|rom| rom.name.ends_with(CUE_EXTENSION))
            .map(|rom| rom.name.as_str());
        let cue_bin = ore
            .to_cue_bin_files(progress_bar, &directory, cue_name)
            .await?;
        return Ok([vec![cue_bin.cue_romfile], cue_bin.bin_romfiles].concat());
    }
    if ore.is_folder()? {
        let roms: Vec<&Rom> = roms.iter().collect();
        return ore.to_files(progress_bar, directory, &roms).await;
    }
    let name = &roms.first().context("A game with no ROM")?.name;
    if ore.is_rom()? {
        return Ok(vec![ore.to_rom(progress_bar, &directory, name).await?]);
    }
    let iso = ore.to_iso(progress_bar, &directory).await?.romfile;
    if iso
        .path
        .file_name()
        .and_then(|file_name| file_name.to_str())
        == Some(name)
    {
        return Ok(vec![iso]);
    }
    Ok(vec![
        iso.rename(progress_bar, &directory.join(name), true)
            .await?,
    ])
}

/// The store a system's thin OREs share: `.ore-store` in its directory,
/// which every folder beneath finds.
pub async fn system_store(connection: &mut SqliteConnection, system: &System) -> Result<PathBuf> {
    Ok(get_system_directory(connection, system)
        .await?
        .join(ore_rs::STORE_DIR))
}

/// Count `store`'s games again, and delete it once no ORE beneath it uses
/// it, as converting, detaching or purging a system's last thin OREs leaves
/// it: left there, it would still be checked and weighed. Whether it is
/// gone.
pub async fn recount_store(progress_bar: &ProgressBar, store: &Path) -> Result<bool> {
    if !store.is_dir() {
        return Ok(false);
    }
    let recounted = recount_games(progress_bar, store).await?;
    remove_unused_store(progress_bar, store, recounted).await
}

/// Count `store`'s games again, and keep it even when it has none.
pub async fn recount_games(progress_bar: &ProgressBar, store: &Path) -> Result<ore_rs::Recounted> {
    let path = store.to_path_buf();
    run_blocking_count(progress_bar, move |progress| {
        ore_rs::recount(&path, progress).map_err(anyhow::Error::from)
    })
    .await
    .with_context(|| format!("Failed to recount \"{}\"", store.display()))
}

/// Delete `store` when `recounted` found no game using it and no ORE it
/// could not read, which may: one unreadable keeps the store, its chunks
/// being all a damaged thin ORE has left. Whether it is gone.
async fn remove_unused_store(
    progress_bar: &ProgressBar,
    store: &Path,
    recounted: ore_rs::Recounted,
) -> Result<bool> {
    if recounted != ore_rs::Recounted::default() {
        return Ok(false);
    }
    remove_directory(progress_bar, &store, false).await?;
    Ok(true)
}

/// What the OREs of `romfiles` take from their stores and give them, all
/// together: each game's dedup saving and parity cost, summed. A store
/// shared with other systems, as `GROUP_SUBSYSTEMS` gives, is split by
/// game too, so each system counts only its own part: the parts of a
/// group add up to the whole `store_stats`, and no two systems show the
/// same two numbers. `None` when none of the romfiles lives in a readable
/// store: as the stats, the savings are an extra, no flow fails without.
#[cfg(any(feature = "mcp", test))]
pub async fn store_savings(
    connection: &mut SqliteConnection,
    romfiles: &[Romfile],
) -> Option<ore_rs::Savings> {
    store_savings_in(
        resolve_romfiles(connection, romfiles).await,
        weigh_from_disk,
    )
    .await
}

/// The same savings, with the system's store index already in hand —
/// asked of the request's loader by the field before it weighed anything,
/// as [`actual_size_loaded`] does for the sizes. Takes the files resolved
/// beforehand, as [`resolve_romfiles`] gives them, so no connection is
/// held while the OREs are read.
#[cfg(feature = "server")]
pub async fn store_savings_loaded(
    paths: Vec<(PathBuf, u64)>,
    store: Option<Arc<StoreIndex>>,
) -> Option<ore_rs::Savings> {
    store_savings_in(paths, |path, ores| async {
        match &store {
            Some(store) => store.sizes_for(&path, ores).await,
            None => weigh_from_disk(path, ores).await,
        }
    })
    .await
}

/// The savings of the files at `paths`, each store's OREs weighed by
/// `weigh`: every thin ORE asks its own store, as the sizes do, so a
/// grouped subsystem beneath another directory's store counts its games
/// into that store's numbers, and the index is read once per store.
#[cfg(any(feature = "mcp", test))]
async fn store_savings_in<F, Fut>(paths: Vec<(PathBuf, u64)>, weigh: F) -> Option<ore_rs::Savings>
where
    F: Fn(PathBuf, Vec<PathBuf>) -> Fut,
    Fut: Future<Output = Option<Vec<Option<ore_rs::Sizes>>>>,
{
    // the thin OREs, grouped by the store holding their chunks: what is
    // not an ORE, and what no store lies above, saves and pays nothing
    let ores = spawn_blocking(move || {
        let mut ores: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
        for (path, _) in paths {
            if path.extension().and_then(|extension| extension.to_str()) != Some(ORE_EXTENSION) {
                continue;
            }
            if let Some(store) = ore_rs::find_store(&path) {
                ores.entry(store).or_default().push(path);
            }
        }
        ores
    })
    .await
    .ok()?;
    let mut savings = ore_rs::Savings {
        dedup_saved: 0,
        parity: 0,
    };
    let mut some_store = false;
    for (store, paths) in ores {
        // a store that cannot be read neither pays nor is paid for
        let Some(games) = weigh(store, paths).await else {
            continue;
        };
        some_store = true;
        for game in games.into_iter().flatten() {
            savings.dedup_saved += game.standalone - game.share;
            savings.parity += game.parity;
        }
    }
    some_store.then_some(savings)
}

/// What `romfiles` weigh on disk: their files, with a thin ORE's share of
/// its store. A store shared with other systems, as `GROUP_SUBSYSTEMS` gives,
/// is split by game, so each system counts only its part. Reads every thin
/// ORE's header and its store's index.
#[cfg(any(feature = "mcp", test))]
pub async fn actual_size(connection: &mut SqliteConnection, romfiles: &[Romfile]) -> Result<u64> {
    actual_size_in(
        resolve_romfiles(connection, romfiles).await,
        weigh_from_disk,
    )
    .await
}

/// The absolute path of each of `romfiles`, with its size: what the sizes
/// and the savings weigh, resolved first so a caller can give its
/// connection back before any ORE is read.
#[cfg(any(feature = "mcp", test))]
pub async fn resolve_romfiles(
    connection: &mut SqliteConnection,
    romfiles: &[Romfile],
) -> Vec<(PathBuf, u64)> {
    let mut rom_directories = RomDirectories::default();
    let mut resolved = Vec::with_capacity(romfiles.len());
    for romfile in romfiles {
        resolved.push((
            rom_directories
                .resolve(connection, romfile.system_id, &romfile.path)
                .await,
            romfile.size as u64,
        ));
    }
    resolved
}

/// The same weight, with the system's store index already in hand — asked
/// of the request's loader by the field before it weighed anything. The
/// preload answers its own store; a thin ORE beneath a different one reads
/// that index itself, as a query reading several sizes of one system parses
/// each index once, whatever the number of fields that need it.
#[cfg(feature = "server")]
pub async fn actual_size_loaded(
    weighed: Vec<(PathBuf, u64)>,
    store: Option<Arc<StoreIndex>>,
) -> Result<u64> {
    actual_size_in(weighed, |path, ores| async {
        match &store {
            Some(store) => store.sizes_for(&path, ores).await,
            None => weigh_from_disk(path, ores).await,
        }
    })
    .await
}

/// The weight of the files `weighed`, each store's OREs weighed by `weigh`
/// — off disk for [`actual_size`], through the request's loader and the
/// server's cache for [`actual_size_loaded`].
#[cfg(any(feature = "mcp", test))]
async fn actual_size_in<F, Fut>(weighed: Vec<(PathBuf, u64)>, weigh: F) -> Result<u64>
where
    F: Fn(PathBuf, Vec<PathBuf>) -> Fut,
    Fut: Future<Output = Option<Vec<Option<ore_rs::Sizes>>>>,
{
    // what weighs alone and what shares a store: the thin OREs grouped by the
    // store holding their chunks
    let (alone, ores) = spawn_blocking(move || {
        let mut alone = 0;
        let mut ores: HashMap<PathBuf, Vec<(PathBuf, u64)>> = HashMap::new();
        for (path, file_size) in weighed {
            let extension = path.extension().and_then(|extension| extension.to_str());
            if extension == Some(ORE_EXTENSION)
                && let Some(store) = ore_rs::find_store(&path)
            {
                ores.entry(store).or_default().push((path, file_size));
                continue;
            }
            alone += file_size;
        }
        (alone, ores)
    })
    .await?;
    let mut size = alone;
    for (store, ores) in ores {
        // an unreadable store or ORE counts as its files, this is a size, not a check
        let paths = ores.iter().map(|(path, _)| path.clone()).collect();
        let sizes = weigh(store, paths).await.unwrap_or_default();
        for (i, (_, file_size)) in ores.iter().enumerate() {
            size += sizes
                .get(i)
                .copied()
                .flatten()
                .map_or(*file_size, |sizes| sizes.share);
        }
    }
    Ok(size)
}

/// The sizes of the thin OREs at `paths`, whose chunks lie in `store`,
/// read with its index loaded off disk; `None` when it cannot be read.
#[cfg(any(feature = "mcp", test))]
async fn weigh_from_disk(
    store: PathBuf,
    paths: Vec<PathBuf>,
) -> Option<Vec<Option<ore_rs::Sizes>>> {
    spawn_blocking(move || {
        let index = ore_rs::Index::load(&store).ok()?;
        let paths: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
        Some(index.game_sizes(&paths))
    })
    .await
    .ok()
    .flatten()
}

/// Bring the OREs among `romfiles` in line with the system's `ORE_STORE`:
/// standalone ones attached to its store when it is on, thin ones detached
/// when it is off. An ORE turns thin only once its batch is committed, a
/// run's or a game's as `ORE_STORE_BATCH` says, so it is whole at its path
/// throughout, and the database, which only knows its path, never changes.
pub async fn sync_store(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    romfiles: &[Romfile],
    compression_algorithm: &OreCompressionAlgorithm,
    profile: &OreProfile,
) -> Result<()> {
    let settings_id = store_settings_system_id(connection, system).await?;
    let store_on = get_bool(connection, "ORE_STORE", Some(settings_id)).await;
    let per_game = OreStoreBatch::from_str(
        &get_string(connection, "ORE_STORE_BATCH", Some(settings_id))
            .await
            .unwrap(),
    )
    .unwrap()
        == OreStoreBatch::Game;
    let profile = Profile::from(profile);

    let mut moving = Vec::new();
    for romfile in romfiles {
        let path = romfile.as_common(connection).await?.path;
        if path
            .extension()
            .is_none_or(|extension| extension != ORE_EXTENSION)
        {
            continue;
        }
        let reader = Reader::inspect(&path)
            .with_context(|| format!("Failed to read \"{}\"", path.display()))?;
        if reader.store_uuid().is_some() != store_on {
            // Left to ORE, the codec it was written with
            let codec = match compression_algorithm {
                OreCompressionAlgorithm::Auto => reader.codec(),
                OreCompressionAlgorithm::Zstd => Codec::Zstd,
                OreCompressionAlgorithm::Lzma2 => Codec::Lzma2,
            };
            moving.push((
                path,
                Options {
                    profile,
                    codec,
                    ..Options::default()
                },
            ));
        }
    }
    if moving.is_empty() {
        return Ok(());
    }

    let store = system_store(connection, system).await?;
    if store_on {
        prepare_store(&store, store_parity(connection, settings_id).await)
            .with_context(|| format!("Failed to set up \"{}\"", store.display()))?;
    }
    print_action(
        progress_bar,
        &format!(
            "{} {} ORE(s) {} \"{}\"",
            if store_on { "Moving" } else { "Taking" },
            moving.len(),
            if store_on { "into" } else { "out of" },
            store.display()
        ),
    );
    if !store_on {
        let size = moving
            .iter()
            .map(|(path, _)| path.metadata().map(|metadata| metadata.len()))
            .sum::<std::io::Result<u64>>()?;
        run_blocking(progress_bar, size, move |progress| -> ore_rs::Result<()> {
            for (path, options) in &moving {
                ore_rs::detach(path, path, options, progress)?;
            }
            Ok(())
        })
        .await
        .context("Failed to sync the system's ORE store")?;
        stop_action(progress_bar);
        return Ok(());
    }
    // Attach into a run's or a game's batch, and commit it as a step of its
    // own: sealing and parity are work the bar can count, and
    // `StoreBatch::commit` reports it scaled to the batch's `unsealed`, as
    // `StoreSink::commit` runs it.
    let mut batch: Option<StoreBatch> = None;
    for (path, options) in &moving {
        let length = path.metadata()?.len();
        let (path, options, store) = (path.clone(), options.clone(), store.clone());
        let (opened, result) = run_blocking(
            progress_bar,
            length,
            move |progress| -> ore_rs::Result<(StoreBatch, ore_rs::Result<()>)> {
                let mut opened = match batch {
                    Some(opened) => opened,
                    None => StoreBatch::open(&store, &options)?,
                };
                // Over itself, landing once the batch is committed
                let result = opened.attach(&path, &path, &options, progress).map(|_| ());
                Ok((opened, result))
            },
        )
        .await
        .context("Failed to sync the system's ORE store")?;
        batch = Some(opened);
        result.context("Failed to sync the system's ORE store")?;
        if per_game {
            commit_batch(progress_bar, batch.take().unwrap()).await?;
        }
    }
    if let Some(opened) = batch {
        commit_batch(progress_bar, opened).await?;
    }
    // The run before this one may have taken OREs out of the store and
    // back in, a standalone written over the path a thin one had: the
    // copy it replaced keeps references no batch can give back. One
    // recount makes the sizes true from now, not from the next check.
    let recounted = store.clone();
    run_blocking_count(progress_bar, move |progress| {
        ore_rs::recount(&recounted, progress).map_err(anyhow::Error::from)
    })
    .await
    .context("Failed to recount the system's ORE store")?;
    stop_action(progress_bar);
    Ok(())
}

/// Seal what the batch left open and write its parity, on a bytes bar of
/// what it has yet to seal: [`StoreBatch::commit`] reports that work
/// itself, scaled to the batch's `unsealed()`.
async fn commit_batch(progress_bar: &ProgressBar, batch: StoreBatch) -> Result<()> {
    run_blocking(progress_bar, batch.unsealed(), move |progress| {
        batch.commit(progress).map(|_| ())
    })
    .await
    .context("Failed to commit the system's ORE store")?;
    Ok(())
}

/// Check a system's store whole. With `repair`, what its parity covers is
/// rebuilt and its references counted again; without, nothing is written.
pub async fn check_store(
    progress_bar: &ProgressBar,
    store: &Path,
    repair: bool,
) -> Result<ore_rs::StoreChecked> {
    print_action(progress_bar, &format!("Checking \"{}\"", store.display()));
    let path = store.to_path_buf();
    let size = ore_rs::store_size(store)?;
    let (checked, recounted) = run_blocking(
        progress_bar,
        size,
        move |progress| -> ore_rs::Result<(ore_rs::StoreChecked, Option<ore_rs::Recounted>)> {
            let checked = ore_rs::check_store(&path, repair, progress)?;
            // Whole in its bytes, the store is made whole in its counts too:
            // a game purged, detached or rewritten since the last compaction
            // leaves `refs` behind, and every size the store reports divides
            // by them. A store with groups past repair is not recounted: its
            // unreadable games would fail the count for a worse message.
            let recounted = if repair && checked.lost_groups == 0 {
                // The walk is the tail of the check, whose bar counts the
                // store's bytes: its counts would inflate that bar, so the
                // recount feeds nothing and the byte bar rests at its end
                Some(ore_rs::recount(&path, &mut |_| {})?)
            } else {
                None
            };
            Ok((checked, recounted))
        },
    )
    .await
    .with_context(|| format!("Failed to check \"{}\"", store.display()))?;
    stop_action(progress_bar);
    // Whole, and no game's any more
    if let Some(recounted) = recounted
        && remove_unused_store(progress_bar, store, recounted).await?
    {
        return Ok(checked);
    }
    // The store is whole: what its dedup saved and what its parity costs,
    // the numbers its size alone cannot tell
    if let Ok(stats) = ore_rs::store_stats(store) {
        print_info(
            progress_bar,
            &format!(
                "{} chunk(s): dedup saved {}, parity costs {}",
                stats.chunks,
                HumanBytes(stats.dedup_saved),
                HumanBytes(stats.parity),
            ),
        );
    }
    if checked.repaired > 0 {
        print_warning(
            progress_bar,
            &format!(
                "Repaired {} damaged block(s) in \"{}\"",
                checked.repaired,
                store.display()
            ),
        );
    }
    Ok(checked)
}

/// Compact a system's store: drop what no game beneath it uses any more,
/// pack small groups together, and seal again with `parity` the segments
/// sealed with other parity; with `recompress`, pack every group again.
pub async fn compact_store(
    progress_bar: &ProgressBar,
    store: &Path,
    profile: &OreProfile,
    parity: u8,
    recompress: bool,
) -> Result<()> {
    print_action(progress_bar, &format!("Compacting \"{}\"", store.display()));
    let options = Options {
        profile: profile.into(),
        ..Options::default()
    };
    let path = store.to_path_buf();
    // How dead a segment has to be before its live chunks move, as orers
    let size = ore_rs::store_size(store)?;
    let compacted = run_blocking(progress_bar, size, move |progress| {
        ore_rs::set_parity(&path, parity)?;
        ore_rs::compact(&path, &options, 0.5, recompress, progress)
    })
    .await
    .with_context(|| format!("Failed to compact \"{}\"", store.display()))?;
    stop_action(progress_bar);
    if compacted.after < compacted.before {
        print_success(
            progress_bar,
            &format!(
                "Compacted \"{}\" from {} to {}",
                store.display(),
                HumanBytes(compacted.before),
                HumanBytes(compacted.after)
            ),
        );
    }
    Ok(())
}

pub trait AsOre {
    fn as_ore(self) -> Result<OreRomfile>;
}

impl AsOre for CommonRomfile {
    fn as_ore(self) -> Result<OreRomfile> {
        if self
            .path
            .extension()
            .unwrap()
            .to_str()
            .unwrap()
            .to_lowercase()
            != ORE_EXTENSION
        {
            bail!("Not a valid ore");
        }
        Ok(OreRomfile { romfile: self })
    }
}

/// A CD ORE's files as the DAT names them, its cue sheet first, then its
/// tracks in order, from the hashes it records; `None` for a disc image.
fn cd_files(path: &Path) -> Result<Option<Vec<String>>> {
    let reader =
        Reader::inspect(path).with_context(|| format!("Failed to open \"{}\"", path.display()))?;
    if !reader.is_cd() {
        return Ok(None);
    }
    let mut names: Vec<String> = vec![];
    for (view, _, _) in reader.identity() {
        let extension = Path::new(view)
            .extension()
            .map(|extension| extension.to_string_lossy().to_lowercase());
        if view != "logical"
            && extension.as_deref() != Some("sbi")
            && !names.iter().any(|name| name == view)
        {
            names.push(view.to_string());
        }
    }
    // stable, so the tracks keep their order
    names.sort_by_key(|name| !name.to_lowercase().ends_with(&format!(".{CUE_EXTENSION}")));
    if names
        .first()
        .is_none_or(|name| !name.to_lowercase().ends_with(CUE_EXTENSION))
    {
        bail!("\"{}\" records no cue sheet", path.display());
    }
    Ok(Some(names))
}

/// The Wii and Wii U keys, where `import-keys` stores them, as ore-rs reads
/// them; in tests, the made-up keys of the synthetic Wii U disc.
pub(crate) fn load_wii_keys() -> Result<Vec<ore_rs::Key>> {
    let path = super::wux::keys_path()?;
    if !path.is_file() {
        return Ok(Vec::new());
    }
    ore_rs::load_keys(&path).with_context(|| format!("Failed to read \"{}\"", path.display()))
}

/// An ORE's whole disc as a stream, its positions the disc's own, and its
/// size: an alloy's input, read in place.
pub fn disc_stream(path: &Path) -> Result<(impl Read + Seek + Send + 'static, u64)> {
    let reader =
        Reader::open(path).with_context(|| format!("Failed to open \"{}\"", path.display()))?;
    let end = reader.size();
    Ok((
        DiscReader {
            reader,
            offset: 0,
            end,
        },
        end,
    ))
}

/// An ORE's disc as a stream, from `offset` to `end`, for hashing.
struct DiscReader {
    reader: Reader,
    offset: u64,
    end: u64,
}

impl Read for DiscReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let len = buf.len().min(self.end.saturating_sub(self.offset) as usize);
        self.reader
            .read_at(self.offset, &mut buf[..len])
            .map_err(std::io::Error::other)?;
        self.offset += len as u64;
        Ok(len)
    }
}

impl Seek for DiscReader {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        let offset = match pos {
            SeekFrom::Start(offset) => Some(offset),
            SeekFrom::End(delta) => self.end.checked_add_signed(delta),
            SeekFrom::Current(delta) => self.offset.checked_add_signed(delta),
        };
        self.offset = offset.ok_or_else(|| std::io::Error::other("seek before the disc"))?;
        Ok(self.offset)
    }
}

/// Hash an ORE's disc without writing the decoded ISO anywhere.
async fn hash_disc(
    source: &Path,
    progress_bar: &ProgressBar,
    hash_algorithm: &HashAlgorithm,
    listed_size: Option<u64>,
) -> Result<(String, u64)> {
    let source = source.to_path_buf();
    let hash_algorithm = *hash_algorithm;
    let progress_bar = progress_bar.clone();
    spawn_blocking(move || {
        let mut reader = Reader::open(&source)
            .with_context(|| format!("Failed to open \"{}\"", source.display()))?;
        if reader.is_cd() {
            bail!("\"{}\" holds a CD, not yet supported", source.display());
        }
        // a game card's image behind a header, unless its DAT lists the dump whole
        let (offset, end) = match card_image(&mut reader) {
            Some(image) if listed_size != Some(reader.size()) => image,
            _ => (0, reader.size()),
        };
        progress_bar.set_style(get_bytes_progress_style());
        progress_bar.set_length(end - offset);
        hash_reader(
            &mut DiscReader {
                reader,
                offset,
                end,
            },
            &progress_bar,
            &hash_algorithm,
        )
    })
    .await
    .context("Disc reader task failed")?
}

/// Whether an ORE holds a PS Vita game card's dump whose image, its ROM,
/// lies behind a PSV or VCI header, which its `image` identity names.
fn holds_card_image(reader: &Reader) -> bool {
    reader.identity().any(|(view, _, _)| view == "image")
}

/// Where a PS Vita game card's image lies in an ORE of its dump, when the dump
/// holds it behind a PSV or VCI header, which its DAT can leave out: its
/// `image` identity says so, and the card's first sector, after the header,
/// how long the image is.
fn card_image(reader: &mut Reader) -> Option<(u64, u64)> {
    if !holds_card_image(reader) {
        return None;
    }
    let mut sector = [0; 512];
    reader.read_at(psv_rs::HEADER as u64, &mut sector).ok()?;
    let card = psv_rs::card::parse(&sector).ok()?;
    Some((psv_rs::HEADER as u64, psv_rs::HEADER as u64 + card.size))
}

/// What a system's ORE would be written as today: its settings, and the
/// console-wide keys imported.
#[cfg(any(feature = "mcp", test))]
struct Wanted {
    thin: bool,
    /// `stream` or `archive`.
    profile: String,
    /// `zstd` or `lzma2`; none when left to ORE.
    codec: Option<&'static str>,
    switch_keys: bool,
    ctr_keys: bool,
}

/// What rebuilding the ORE `details` tells as `wanted` would change.
#[cfg(any(feature = "mcp", test))]
fn outdated(details: &ore_rs::Details, wanted: &Wanted) -> Vec<String> {
    let mut outdated = Vec::new();
    match (details.store.is_some(), wanted.thin) {
        (true, false) => outdated.push("Thin, but the system keeps no store".to_string()),
        (false, true) => outdated.push("Standalone, but the system keeps a store".to_string()),
        _ => {}
    }
    if details.profile != wanted.profile {
        outdated.push(format!(
            "Written with the {} profile, the system asks for {}",
            details.profile, wanted.profile
        ));
    }
    if let Some(codec) = wanted.codec
        && details.codec != codec
    {
        outdated.push(format!(
            "Compressed with {}, the system asks for {codec}",
            details.codec
        ));
    }
    // Decrypted storage, where the keys are console-wide: a PS3 disc's or
    // a Wii U disc's are its own, and a .psv may be a bare image no key opens
    let encrypted =
        match details.platform.as_str() {
            "switch" => {
                details.decrypt_policy.as_deref() == Some("stored-encrypted") && wanted.switch_keys
            }
            "3ds" if details.media == "title" => {
                // the title writer records the step even when it decrypts nothing
                !details.ledger.iter().any(|step| {
                    step.id == "ctr-decrypt" && step.bytes.is_some_and(|bytes| bytes > 0)
                }) && wanted.ctr_keys
            }
            _ => false,
        };
    if encrypted {
        outdated.push("Stored encrypted, and its keys are imported now".to_string());
    }
    // the writers that list a game's files, so an emulator reads them by name
    let lists = match details.platform.as_str() {
        "3ds" => details.media != "title",
        "nds" | "dsi" | "vita" | "switch" => true,
        _ => false,
    };
    if lists && !details.file_index && !encrypted {
        outdated.push("No file index, which rebuilding may add".to_string());
    }
    outdated
}

/// What the ORE at `path`, a file of `system`, records about itself, and
/// what rebuilding it with today's keys and settings would change.
#[cfg(feature = "mcp")]
pub async fn ore_details(
    connection: &mut SqliteConnection,
    system: &System,
    path: &Path,
) -> Result<OreDetails> {
    let reader = {
        let path = path.to_path_buf();
        spawn_blocking(move || Reader::inspect(&path))
    }
    .await?
    .with_context(|| format!("Failed to read \"{}\"", path.display()))?;
    let details = reader.details();

    let settings_id = store_settings_system_id(connection, system).await?;
    let wanted = Wanted {
        thin: get_bool(connection, "ORE_STORE", Some(settings_id)).await,
        profile: get_string(connection, "ORE_PROFILE", Some(settings_id))
            .await
            .unwrap(),
        // auto picks by what the source holds, which an ORE no longer shows
        codec: match OreCompressionAlgorithm::from_str(
            &get_string(connection, "ORE_COMPRESSION_ALGORITHM", Some(system.id))
                .await
                .unwrap(),
        )? {
            OreCompressionAlgorithm::Auto => None,
            OreCompressionAlgorithm::Zstd => Some("zstd"),
            OreCompressionAlgorithm::Lzma2 => Some("lzma2"),
        },
        switch_keys: super::nsz::keys_path().is_some_and(|(path, _)| path.is_file()),
        ctr_keys: get_data_directory()
            .is_ok_and(|dir| dir.join(super::import_keys::N3DS_KEYS_FILE).is_file()),
    };
    let outdated = outdated(&details, &wanted);

    let int = |value: u64| i64::try_from(value).unwrap_or(i64::MAX);
    Ok(OreDetails {
        tool: details.tool,
        media: details.media,
        platform: details.platform,
        file_name: details.file_name,
        profile: details.profile,
        codec: details.codec,
        level: details.level.into(),
        group_size: int(details.group_size),
        chunker: details.chunker,
        size: int(details.size),
        file_size: int(details.file_size),
        records: details.records.into(),
        store: details.store,
        file_index: details.file_index,
        decrypt_policy: details.decrypt_policy,
        ticket: details.ticket,
        areas: details
            .areas
            .into_iter()
            .map(|area| OreArea {
                kind: area.kind,
                count: int(area.count),
                bytes: int(area.bytes),
                codec: area.codec,
                keyreq: area.keyreq,
            })
            .collect(),
        ledger: details
            .ledger
            .into_iter()
            .map(|step| OreStep {
                id: step.id,
                bytes: step.bytes.map(int),
                verified: step.verified,
            })
            .collect(),
        identity: details
            .identity
            .into_iter()
            .map(|hash| OreHash {
                view: hash.view,
                algo: hash.algo,
                value: hash.value,
            })
            .collect(),
        outdated,
    })
}

/// Reported by `info`.
pub async fn get_version() -> Result<String> {
    Ok(String::from("built-in"))
}

#[cfg(test)]
mod tests;
