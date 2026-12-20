//! Wii U discs: WUD, the raw dump, which Redump lists as an ISO; WUX, its
//! lossless compression; and WUA, Cemu's archive of a title's decrypted files,
//! exported as a standalone plain WUA via the wux-rs crate.
//!
//! Legacy lossless WUAs written before WUA became export-only may keep their
//! update partition in a hidden `.update-partitions` folder in the system's
//! directory; [`find_store`] still resolves it when reading, checking or
//! converting legacy WUAs out.
//!
//! WUA and NUS need the disc's key and the Wii U common key. Neither ships
//! with oxyromon: `import-keys` stores them in its data directory, from files
//! in the format of Cemu's `keys.txt`, where the common key can sit alongside
//! the disc keys. Like Cemu, wux-rs tries each key.
//!
//! A title needs its ticket too. No-Intro lists none for DLC, which
//! Nintendo's servers deliver without one, so the ticket a downloader made
//! is kept apart, in a store of tickets in the data directory, by title ID.

use super::archive::read_rom;
use super::common::*;
use super::config::*;
use super::database::{
    find_multi_version_nus_game_ids_by_system_id, find_romfile_by_id, find_romfiles_of_tmds,
    find_roms_by_game_id_no_parents, update_game_completion,
};
use super::import_keys::WIIU_KEYS_FILE;
use super::mimetype::*;
use super::model::*;
use super::ore::AsOre;
use super::progress::*;
use super::util::*;
use anyhow::{Context, Result, anyhow, bail};
use indicatif::ProgressBar;
use sqlx::SqliteConnection;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::TempDir;
use tokio::task::spawn_blocking;

pub use wux_rs::STORE_DIR;

/// The keys `import-keys` stored; in tests, the made-up keys of the synthetic
/// disc.
pub fn keys_path() -> Result<PathBuf> {
    if cfg!(test) {
        return Ok(PathBuf::from(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/Test Game (USA).keys.txt"
        )));
    }
    Ok(get_data_directory()?.join(WIIU_KEYS_FILE))
}

/// The store of the tickets No-Intro does not list, a `<title id>.tik` each.
const WIIU_TICKETS_DIRECTORY: &str = "wiiu_tickets";

/// Where the tickets No-Intro does not list are kept: in the data directory,
/// beside the keys, as a title ID names one title whatever its system; in
/// tests, in the temp directory, which each test sets.
async fn tickets_directory(connection: &mut SqliteConnection) -> Result<PathBuf> {
    if cfg!(test) {
        return Ok(get_tmp_directory(connection)
            .await
            .join(WIIU_TICKETS_DIRECTORY));
    }
    Ok(get_data_directory()?.join(WIIU_TICKETS_DIRECTORY))
}

/// The ticket kept for `title_id`, if any.
pub async fn stored_ticket(
    connection: &mut SqliteConnection,
    title_id: u64,
) -> Result<Option<PathBuf>> {
    let path = tickets_directory(connection)
        .await?
        .join(format!("{title_id:016x}.tik"));
    Ok(path.is_file().then_some(path))
}

/// Move the ticket at `path`, for `title_id`, to the store of tickets.
pub async fn store_ticket(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    path: &Path,
    title_id: u64,
) -> Result<()> {
    let directory = tickets_directory(connection).await?;
    create_directory(progress_bar, &directory, true).await?;
    rename_file(
        progress_bar,
        &path,
        &directory.join(format!("{title_id:016x}.tik")),
        true,
    )
    .await?;
    print_success(
        progress_bar,
        &format!("Kept the ticket of {title_id:016x}, which the DAT does not list"),
    );
    Ok(())
}

/// Give the NUS title exported to `directory` the ticket kept for it, as
/// `title.tik`, when it has none of its own.
pub async fn add_stored_ticket(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    directory: &Path,
) -> Result<()> {
    if wux_rs::ticket_path(directory).is_some() {
        return Ok(());
    }
    let Ok((title_id, _)) = wux_rs::title_id(directory, &[]) else {
        return Ok(());
    };
    if let Some(path) = stored_ticket(connection, title_id).await? {
        copy_file(progress_bar, &path, &directory.join("title.tik"), true).await?;
    }
    Ok(())
}

/// The store of a legacy WUA at `path`: the nearest one up from its folder.
pub fn find_store(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .skip(1)
        .map(|dir| dir.join(STORE_DIR))
        .find(|store| store.is_dir())
}

pub struct WudRomfile {
    pub romfile: CommonRomfile,
}

impl GetRomfile for WudRomfile {
    fn romfile(&self) -> &CommonRomfile {
        &self.romfile
    }
}

impl Check for WudRomfile {
    async fn check(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        header: &Option<Header>,
        roms: &[&Rom],
    ) -> Result<()> {
        self.romfile
            .check(connection, progress_bar, header, roms)
            .await
    }
}

pub struct WuxRomfile {
    pub romfile: CommonRomfile,
}

impl GetRomfile for WuxRomfile {
    fn romfile(&self) -> &CommonRomfile {
        &self.romfile
    }
}

impl HashAndSize for WuxRomfile {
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

        // Hashed as it decompresses: a WUD is 25 GB, not worth writing out
        let path = self.romfile.path.clone();
        let hash_algorithm = *hash_algorithm;
        let bar = progress_bar.clone();
        let (hash, size) = spawn_blocking(move || {
            let mut image = wux_rs::Image::open(&path)?;
            bar.set_style(get_bytes_progress_style());
            bar.set_length(image.size());
            hash_reader(&mut image, &bar, &hash_algorithm)
        })
        .await
        .context("WUX reader task failed")??;

        progress_bar.set_message("");

        Ok((hash, size))
    }
}

impl Check for WuxRomfile {
    async fn check(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        header: &Option<Header>,
        roms: &[&Rom],
    ) -> Result<()> {
        print_action(progress_bar, &format!("Checking \"{}\"", self.romfile));
        // No Wii U DAT declares a header, but honour one the long way round
        if header.is_none() {
            let rom = roms[0];
            let hash_algorithm = get_hash_algorithm(rom)?;
            let (hash, size) = self
                .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
                .await?;
            return compare_hash_and_size(rom, &hash, size, &hash_algorithm);
        }
        let tmp_directory = create_tmp_directory(connection).await?;
        let wud_romfile = self
            .to_wud(progress_bar, &tmp_directory.path().join(&roms[0].name))
            .await?;
        wud_romfile
            .romfile
            .check(connection, progress_bar, header, roms)
            .await
    }
}

/// A WUA wux-rs wrote with what rebuilds its disc.
pub struct WuaRomfile {
    pub romfile: CommonRomfile,
    pub info: wux_rs::DiscInfo,
}

impl GetRomfile for WuaRomfile {
    fn romfile(&self) -> &CommonRomfile {
        &self.romfile
    }
}

impl WuaRomfile {
    fn store(&self) -> Option<PathBuf> {
        find_store(&self.romfile.path)
    }

    /// The disc's hash, as a DAT lists it.
    fn hash(&self, hash_algorithm: &HashAlgorithm) -> String {
        match hash_algorithm {
            HashAlgorithm::Crc => format!("{:08x}", self.info.crc32),
            HashAlgorithm::Md5 => to_hex(&self.info.md5),
            HashAlgorithm::Sha1 => to_hex(&self.info.sha1),
        }
    }

    /// Rebuild the disc into `path`, as a WUX if `wux`, a WUD otherwise.
    async fn rebuild(&self, progress_bar: &ProgressBar, path: &Path, wux: bool) -> Result<()> {
        let keys = load_wiiu_keys()?;
        let (input, output, store) = (self.romfile.path.clone(), path.to_path_buf(), self.store());
        run_blocking(
            progress_bar,
            input.metadata()?.len(),
            move |progress| match wux {
                true => wux_rs::wua_to_wux(&input, &output, store.as_deref(), &keys, progress),
                false => wux_rs::wua_to_wud(&input, &output, store.as_deref(), &keys, progress),
            },
        )
        .await
        .with_context(|| format!("Failed to rebuild \"{}\"", self.romfile.path.display()))?;
        Ok(())
    }
}

impl HashAndSize for WuaRomfile {
    /// What the WUA says of its disc: it is checked against it when rebuilt.
    async fn get_hash_and_size(
        &self,
        _connection: &mut SqliteConnection,
        _progress_bar: &ProgressBar,
        _position: usize,
        _total: usize,
        hash_algorithm: &HashAlgorithm,
    ) -> Result<(String, u64)> {
        Ok((self.hash(hash_algorithm), self.info.size))
    }
}

impl Check for WuaRomfile {
    /// The disc the WUA rebuilds, as the DAT lists it, and rebuilt, which
    /// checks it against the SHA-1 the WUA keeps.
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
        compare_hash_and_size(
            rom,
            &self.hash(&hash_algorithm),
            self.info.size,
            &hash_algorithm,
        )?;
        let tmp_directory = create_tmp_directory(connection).await?;
        start_action(progress_bar, Some("Rebuilding wux"));
        let result = self
            .rebuild(progress_bar, &tmp_directory.path().join("check.wux"), true)
            .await;
        stop_action(progress_bar);
        result
    }
}

pub trait ToWud {
    /// The disc as a WUD at `path`, named as its DAT names it.
    async fn to_wud(&self, progress_bar: &ProgressBar, path: &Path) -> Result<WudRomfile>;
}

impl ToWud for WuxRomfile {
    async fn to_wud(&self, progress_bar: &ProgressBar, path: &Path) -> Result<WudRomfile> {
        start_action(progress_bar, Some("Extracting wux"));
        print_action(
            progress_bar,
            &format!(
                "Extracting \"{}\"",
                self.romfile.path.file_name().unwrap().to_string_lossy()
            ),
        );
        let (input, output) = (self.romfile.path.clone(), path.to_path_buf());
        run_blocking(progress_bar, input.metadata()?.len(), move |progress| {
            wux_rs::decompress(&input, &output, progress)
        })
        .await
        .with_context(|| format!("Failed to extract \"{}\"", self.romfile.path.display()))?;
        stop_action(progress_bar);
        Ok(WudRomfile {
            romfile: CommonRomfile::from_path(&path)?,
        })
    }
}

impl ToWud for WuaRomfile {
    async fn to_wud(&self, progress_bar: &ProgressBar, path: &Path) -> Result<WudRomfile> {
        start_action(progress_bar, Some("Rebuilding wud"));
        print_action(
            progress_bar,
            &format!(
                "Rebuilding \"{}\"",
                path.file_name().unwrap().to_string_lossy()
            ),
        );
        self.rebuild(progress_bar, path, false).await?;
        stop_action(progress_bar);
        Ok(WudRomfile {
            romfile: CommonRomfile::from_path(&path)?,
        })
    }
}

/// A WUX, or a lossless WUA, as the WUD at `path`.
pub async fn disc_to_wud(
    progress_bar: &ProgressBar,
    romfile: CommonRomfile,
    path: &Path,
) -> Result<WudRomfile> {
    match has_extension(&romfile.path, WUA_EXTENSION) {
        true => romfile.as_wua()?.to_wud(progress_bar, path).await,
        false => romfile.as_wux()?.to_wud(progress_bar, path).await,
    }
}

pub trait ToWux {
    async fn to_wux<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<WuxRomfile>;
}

/// Where a disc goes in `directory` as `extension`, named after `path`.
fn output_path<P: AsRef<Path>>(directory: &P, path: &Path, extension: &str) -> PathBuf {
    directory
        .as_ref()
        .join(path.file_name().unwrap())
        .with_extension(extension)
}

impl ToWux for WudRomfile {
    async fn to_wux<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<WuxRomfile> {
        start_action(progress_bar, Some("Creating wux"));
        let path = output_path(destination_directory, &self.romfile.path, WUX_EXTENSION);
        print_action(
            progress_bar,
            &format!(
                "Creating \"{}\"",
                path.file_name().unwrap().to_string_lossy()
            ),
        );
        let (input, output) = (self.romfile.path.clone(), path.clone());
        run_blocking(progress_bar, input.metadata()?.len(), move |progress| {
            wux_rs::compress(&input, &output, progress)
        })
        .await
        .with_context(|| format!("Failed to create \"{}\"", path.display()))?;
        stop_action(progress_bar);
        CommonRomfile::from_path(&path)?.as_wux()
    }
}

impl ToWux for WuaRomfile {
    async fn to_wux<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<WuxRomfile> {
        start_action(progress_bar, Some("Rebuilding wux"));
        let path = output_path(destination_directory, &self.romfile.path, WUX_EXTENSION);
        print_action(
            progress_bar,
            &format!(
                "Rebuilding \"{}\"",
                path.file_name().unwrap().to_string_lossy()
            ),
        );
        self.rebuild(progress_bar, &path, true).await?;
        stop_action(progress_bar);
        CommonRomfile::from_path(&path)?.as_wux()
    }
}

/// Export to a standalone plain WUA (no `.wud/` lossless disc layout, `.nus/`
/// revert data, or `.update-partitions` store).
pub trait ToWua: GetRomfile {
    /// With `bundle`, the WUA holds, as Cemu bundles them, the newest update
    /// and DLC found in the library, in any system, matched by title ID.
    async fn to_wua<P: AsRef<Path>>(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        bundle: bool,
    ) -> Result<CommonRomfile> {
        let input = self.romfile().path.clone();
        let output = output_path(destination_directory, &input, WUA_EXTENSION);
        to_plain_wua(connection, progress_bar, &input, &output, bundle, None)
            .await?
            .ok_or_else(|| anyhow!("Failed to export \"{}\" to WUA", input.display()))
    }
}

impl ToWua for WudRomfile {}

impl ToWua for WuxRomfile {}

/// Export a disc or NUS title directory at `input` to a standalone plain WUA
/// at `output`. Returns `Ok(None)` when a standalone NUS title has no ticket
/// to decrypt it with and is skipped with a warning.
pub async fn to_plain_wua(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    input: &Path,
    output: &Path,
    bundle: bool,
    display_name: Option<&str>,
) -> Result<Option<CommonRomfile>> {
    let keys = load_wiiu_keys()?;
    let (title_id, _) = wux_rs::title_id(input, &keys)
        .with_context(|| format!("Failed to read \"{}\"", input.display()))?;
    let mut tickets = Vec::new();
    if input.is_dir() && wux_rs::ticket_path(input).is_none() {
        match stored_ticket(connection, title_id).await? {
            Some(path) => tickets.push(std::fs::read(&path)?),
            None => {
                let name = display_name.unwrap_or_else(|| {
                    input
                        .file_name()
                        .and_then(|name| name.to_str())
                        .unwrap_or_default()
                });
                print_warning(
                    progress_bar,
                    &format!(
                        "\"{name}\" has no ticket to decrypt it with, skipping: import its folder with the ticket a downloader made"
                    ),
                );
                return Ok(None);
            }
        }
    }

    start_action(progress_bar, Some("Creating wua"));
    print_action(
        progress_bar,
        &format!(
            "Creating \"{}\"",
            output.file_name().unwrap().to_string_lossy()
        ),
    );
    let mut inputs = vec![input.to_path_buf()];
    let mut _temp_dirs = Vec::new();
    if bundle && (title_id >> 32) == 0x0005_0000 {
        let (directories, stored, temp_dirs) =
            find_update_and_dlc(connection, progress_bar, title_id).await?;
        inputs.extend(directories);
        tickets.extend(stored);
        _temp_dirs = temp_dirs;
    }
    let mut length = 0;
    for input in &inputs {
        length += match input.is_dir() {
            true => directory_size(input)?,
            false => input.metadata()?.len(),
        };
    }
    let output_path = output.to_path_buf();
    run_blocking(progress_bar, length, move |progress| {
        let inputs: Vec<&Path> = inputs.iter().map(PathBuf::as_path).collect();
        wux_rs::to_plain_wua_with_tickets(&inputs, &output_path, &keys, &tickets, progress)
    })
    .await
    .with_context(|| format!("Failed to create \"{}\"", output.display()))?;
    stop_action(progress_bar);
    Ok(Some(CommonRomfile::from_path(&output)?))
}

enum TitleSource {
    Dir(PathBuf),
    Ore(PathBuf),
}

/// The folders of the newest update and DLC in the library for `title_id`:
/// titles whose ID shares the game's low half, typed `0005000E` for an update
/// and `0005000C` for DLC, whether stored as loose NUS folders or `.ore`
/// titles, and the stored tickets of those that hold none. Returned `TempDir`s
/// hold extracted `.ore` titles and must stay alive until WUA creation ends.
async fn find_update_and_dlc(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    title_id: u64,
) -> Result<(Vec<PathBuf>, Vec<Vec<u8>>, Vec<TempDir>)> {
    let tmds = find_romfiles_of_tmds(connection).await;
    if tmds.is_empty() {
        return Ok((Vec::new(), Vec::new(), Vec::new()));
    }
    // the newest version of each matching title
    let mut found: HashMap<u64, (u16, String, TitleSource)> = HashMap::new();
    let mut tickets: HashMap<u64, Vec<u8>> = HashMap::new();
    let mut indexes = HashMap::new();
    let mut rom_directories = RomDirectories::default();
    for (path, system_id) in tmds {
        let path = rom_directories
            .resolve(connection, Some(system_id), &path)
            .await;
        if has_extension(&path, ORE_EXTENSION) {
            let Ok(reader) = ore_rs::Reader::inspect(&path) else {
                continue;
            };
            if !reader.is_title() {
                continue;
            }
            let Ok(files) = reader.files() else {
                continue;
            };
            let Some(tmd_name) = newest_tmd_name(files.iter().map(|(name, ..)| name.as_str()))
            else {
                continue;
            };
            let Ok(bytes) = ore_title_file(&path, &tmd_name, &mut indexes) else {
                continue;
            };
            let Ok(parsed) = wux_rs::parse_tmd(&bytes) else {
                continue;
            };
            let (id, version) = (parsed.title_id, parsed.version);
            if id & 0xFFFF_FFFF != title_id & 0xFFFF_FFFF
                || !matches!(id >> 32, 0x0005_000E | 0x0005_000C)
            {
                continue;
            }
            let display_name = path
                .file_stem()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_string();
            if reader.ticket().is_none()
                && !tickets.contains_key(&id)
                && !collect_stored_ticket(connection, progress_bar, id, &display_name, &mut tickets)
                    .await?
            {
                continue;
            }
            if found.get(&id).is_none_or(|(newest, ..)| version > *newest) {
                found.insert(id, (version, display_name, TitleSource::Ore(path)));
            }
            continue;
        }
        let Some(directory) = path.parent() else {
            continue;
        };
        let Ok((id, version)) = wux_rs::title_id(directory, &[]) else {
            continue;
        };
        if id & 0xFFFF_FFFF != title_id & 0xFFFF_FFFF
            || !matches!(id >> 32, 0x0005_000E | 0x0005_000C)
        {
            continue;
        }
        let display_name = directory
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default()
            .to_string();
        // No-Intro lists DLC without the ticket it would need: the one a
        // downloader made is in the store of tickets, if it was imported
        if wux_rs::ticket_path(directory).is_none()
            && !tickets.contains_key(&id)
            && !collect_stored_ticket(connection, progress_bar, id, &display_name, &mut tickets)
                .await?
        {
            continue;
        }
        if found.get(&id).is_none_or(|(newest, ..)| version > *newest) {
            found.insert(
                id,
                (
                    version,
                    display_name,
                    TitleSource::Dir(directory.to_path_buf()),
                ),
            );
        }
    }
    let mut entries: Vec<(String, TitleSource)> = found
        .into_values()
        .map(|(_, name, source)| (name, source))
        .collect();
    entries.sort_by(|(a, _), (b, _)| a.cmp(b));
    let mut directories = Vec::with_capacity(entries.len());
    let mut temp_dirs = Vec::new();
    for (name, source) in entries {
        print_info(progress_bar, &format!("Adding \"{name}\""));
        match source {
            TitleSource::Dir(directory) => directories.push(directory),
            TitleSource::Ore(path) => {
                let tmp_directory = create_tmp_directory(connection).await?;
                let folder = tmp_directory.path().join("title");
                CommonRomfile::from_path(&path)?
                    .as_ore()?
                    .extract_files(progress_bar, &folder)
                    .await?;
                directories.push(folder);
                temp_dirs.push(tmp_directory);
            }
        }
    }
    Ok((directories, tickets.into_values().collect(), temp_dirs))
}

async fn collect_stored_ticket(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    id: u64,
    display_name: &str,
    tickets: &mut HashMap<u64, Vec<u8>>,
) -> Result<bool> {
    match stored_ticket(connection, id).await? {
        Some(path) => {
            tickets.insert(id, std::fs::read(&path)?);
            Ok(true)
        }
        None => {
            print_warning(
                progress_bar,
                &format!(
                    "\"{display_name}\" has no ticket to decrypt it with, skipping: import its folder with the ticket a downloader made"
                ),
            );
            Ok(false)
        }
    }
}

/// Mirror `wux_rs::tmd_path` selection on file names inside an ORE title:
/// `title.tmd` first, otherwise `tmd` or highest-version `tmd.<version>`.
fn newest_tmd_name<'a>(names: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut best: Option<(u32, String)> = None;
    for name in names {
        if name == "title.tmd" {
            return Some(name.to_string());
        }
        let Some(rest) = name.strip_prefix("tmd") else {
            continue;
        };
        let version = match rest {
            "" => 0,
            _ => match rest.strip_prefix('.').and_then(|v| v.parse::<u32>().ok()) {
                Some(v) => v,
                None => continue,
            },
        };
        if best.as_ref().is_none_or(|(cur, _)| version >= *cur) {
            best = Some((version, name.to_string()));
        }
    }
    best.map(|(_, name)| name)
}

/// The total size of the files directly in `directory`.
fn directory_size(directory: &Path) -> Result<u64> {
    let mut size = 0;
    for entry in std::fs::read_dir(directory)? {
        let metadata = entry?.metadata()?;
        if metadata.is_file() {
            size += metadata.len();
        }
    }
    Ok(size)
}

/// Export to a NUS folder, the form Nintendo's servers deliver titles in and
/// WUP Installer GX2 installs: the disc's TMD, ticket and certificates, and
/// its contents, which are the CDN's byte for byte, checked against the TMD.
pub trait ToNus: GetRomfile {
    async fn to_nus<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<PathBuf> {
        start_action(progress_bar, Some("Creating nus"));
        let input = self.romfile().path.clone();
        let path = destination_directory
            .as_ref()
            .join(input.file_stem().unwrap());
        print_action(
            progress_bar,
            &format!(
                "Creating \"{}\"",
                path.file_name().unwrap().to_string_lossy()
            ),
        );
        let keys = load_wiiu_keys()?;
        let output = path.clone();
        let is_wua = has_extension(&input, WUA_EXTENSION);
        run_blocking(
            progress_bar,
            input.metadata()?.len(),
            move |progress| match is_wua {
                true => wua_to_disc_nus(&input, &output, &keys, progress),
                false => wux_rs::to_nus(&input, &output, &keys, progress),
            },
        )
        .await
        .with_context(|| format!("Failed to create \"{}\"", path.display()))?;
        stop_action(progress_bar);
        Ok(path)
    }
}

/// A lossless WUA's disc as a NUS folder at `output`: its revert data
/// rebuilds the game's title as converting the disc gives it.
fn wua_to_disc_nus(
    input: &Path,
    output: &Path,
    keys: &[wux_rs::Key],
    progress: &mut dyn FnMut(u64),
) -> wux_rs::Result<wux_rs::Stats> {
    let titles = output.with_extension("titles");
    let stats = wux_rs::wua_to_nus(input, &titles, keys, progress)?;
    let result = (|| {
        // The game's folder: the title a disc holds is a game, 00050000.
        let game = std::fs::read_dir(&titles)?
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .find(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("00050000"))
            })
            .ok_or_else(|| wux_rs::Error::Corrupt("the WUA holds no game".into()))?;
        // only an earlier export of the same is replaced
        if output.exists() {
            if !holds_only(output, &game) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    format!(
                        "{} is in the way, and holds files this would not write",
                        output.display()
                    ),
                )
                .into());
            }
            std::fs::remove_dir_all(output)?;
        }
        std::fs::rename(game, output)?;
        Ok(stats)
    })();
    let _ = std::fs::remove_dir_all(&titles);
    result
}

/// Whether every file in `dir`, and in its folders, has its like in `like`,
/// so that replacing `dir` with `like` loses nothing.
fn holds_only(dir: &Path, like: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|mut entries| {
        entries.all(|entry| {
            entry.is_ok_and(|entry| {
                let other = like.join(entry.file_name());
                match entry.file_type() {
                    Ok(kind) if kind.is_dir() => {
                        other.is_dir() && holds_only(&entry.path(), &other)
                    }
                    Ok(_) => other.is_file(),
                    Err(_) => false,
                }
            })
        })
    })
}

impl ToNus for WudRomfile {}

impl ToNus for WuxRomfile {}

impl ToNus for WuaRomfile {}

/// The keys `import-keys` stored.
fn load_wiiu_keys() -> Result<Vec<wux_rs::Key>> {
    let keys_path = keys_path()?;
    if !keys_path.is_file() {
        bail!("No Wii U keys imported: run import-keys with a keys.txt such as Cemu's");
    }
    wux_rs::load_keys(&keys_path)
        .with_context(|| format!("Failed to read \"{}\"", keys_path.display()))
}

pub trait AsWud {
    fn as_wud(self) -> Result<WudRomfile>;
}

impl AsWud for CommonRomfile {
    /// A WUD, as `.wud` or as Redump's `.iso`: told from other ISOs by the
    /// disc's magic.
    fn as_wud(self) -> Result<WudRomfile> {
        if !is_wud(&self.path) {
            bail!("Not a valid wud");
        }
        Ok(WudRomfile { romfile: self })
    }
}

/// Whether `path` is a Wii U disc's WUD, named `.wud` or `.iso`.
pub fn is_wud(path: &Path) -> bool {
    (has_extension(path, WUD_EXTENSION) || has_extension(path, ISO_EXTENSION))
        && wux_rs::Image::open(path).is_ok_and(|image| {
            let mut magic = [0; 4];
            image.header().is_none()
                && image.read_exact_at(&mut magic, 0x10000).is_ok()
                && magic == [0xCC, 0x54, 0x9E, 0xB9]
        })
}

pub trait AsWux {
    fn as_wux(self) -> Result<WuxRomfile>;
}

impl AsWux for CommonRomfile {
    fn as_wux(self) -> Result<WuxRomfile> {
        if !has_extension(&self.path, WUX_EXTENSION) {
            bail!("Not a valid wux");
        }
        Ok(WuxRomfile { romfile: self })
    }
}

pub trait AsWua {
    fn as_wua(self) -> Result<WuaRomfile>;
}

impl AsWua for CommonRomfile {
    /// A WUA that rebuilds its disc: those Cemu writes, or wux-rs did before,
    /// can't, and are not lossless.
    fn as_wua(self) -> Result<WuaRomfile> {
        if !has_extension(&self.path, WUA_EXTENSION) {
            bail!("Not a valid wua");
        }
        let info = wux_rs::disc_info(&self.path)
            .with_context(|| format!("Failed to read \"{}\"", self.path.display()))?;
        match info {
            Some(info) => Ok(WuaRomfile {
                romfile: self,
                info,
            }),
            None => bail!("Not a lossless wua: it can't rebuild its disc"),
        }
    }
}

pub fn has_extension(path: &Path, extension: &str) -> bool {
    path.extension()
        .is_some_and(|e| e.to_string_lossy().eq_ignore_ascii_case(extension))
}

/// Whether a ROM is a NUS title's TMD, named by a downloader (`title.tmd`)
/// or as No-Intro keeps the CDN's names (`tmd`, `tmd.<version>`).
pub fn is_tmd_name(name: &str) -> bool {
    name == "title.tmd"
        || name.strip_prefix("tmd").is_some_and(|rest| {
            rest.is_empty()
                || rest
                    .strip_prefix('.')
                    .is_some_and(|v| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit()))
        })
}

/// The version of a ticket No-Intro names as the CDN does, `cetk.<version>`.
fn ticket_version(name: &str) -> Option<u16> {
    name.strip_prefix("cetk.")?.parse().ok()
}

/// The file `name` of the title the ORE at `path` holds, read through its
/// store if it is thin, whose index `indexes` keeps once loaded: a system's
/// titles share one store.
fn ore_title_file(
    path: &Path,
    name: &str,
    indexes: &mut HashMap<PathBuf, Arc<ore_rs::Index>>,
) -> Result<Vec<u8>> {
    let mut reader = match ore_rs::find_store(path) {
        Some(dir) => {
            let index = match indexes.entry(dir) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => {
                    let index = ore_rs::Index::load(entry.key())?;
                    entry.insert(Arc::new(index))
                }
            };
            index.open(path)?
        }
        None => ore_rs::Reader::open(path)?,
    };
    let (_, start, len) = reader
        .files()?
        .into_iter()
        .find(|(file, ..)| file == name)
        .with_context(|| format!("\"{name}\" is not in it"))?;
    let mut bytes = vec![0; len as usize];
    reader.read_at(start, &mut bytes)?;
    Ok(bytes)
}

/// The signature type a Wii U or 3DS TMD opens with, RSA-2048 over SHA-256.
const TMD_SIGNATURE_RSA_2048_SHA_256: u32 = 0x0001_0004;
/// The signature type a Wii or DSi TMD opens with, RSA-2048 over SHA-1; its
/// content records are laid out otherwise.
const TMD_SIGNATURE_RSA_2048_SHA_1: u32 = 0x0001_0001;

/// Parse a Wii U or 3DS TMD; `None` for a Wii or DSi TMD.
fn parse_wiiu_tmd(bytes: &[u8]) -> Result<Option<wux_rs::Tmd>> {
    let signature = bytes
        .first_chunk::<4>()
        .map(|signature| u32::from_be_bytes(*signature));
    match signature {
        Some(TMD_SIGNATURE_RSA_2048_SHA_256) => Ok(Some(wux_rs::parse_tmd(bytes)?)),
        Some(TMD_SIGNATURE_RSA_2048_SHA_1) => Ok(None),
        _ => bail!("Not a TMD"),
    }
}

/// CIA import links each packed content to a DAT row by size and hash.
/// Those rows share the CIA's romfile ID, but their names need not be the
/// TMD IDs. Account for each linked row once, including equal-sized files.
fn cia_content_names(
    cia: &cia_rs::Cia,
    tmd: &wux_rs::Tmd,
    roms: &[Rom],
    romfile_id: i64,
) -> Option<HashSet<String>> {
    let mut packed: HashSet<_> = cia
        .contents()
        .iter()
        .map(|content| (content.index, content.id, content.size))
        .collect();
    let mut linked: HashMap<u64, Vec<&Rom>> = HashMap::new();
    let mut separate = HashMap::new();
    for rom in roms {
        if is_tmd_name(&rom.name) || ticket_version(&rom.name).is_some() {
            continue;
        }
        if rom.romfile_id == Some(romfile_id) {
            linked.entry(rom.size as u64).or_default().push(rom);
        } else if !matches!(rom.name.as_str(), "cetk" | "title.tik") && !rom.name.ends_with(".h3") {
            separate.insert((rom.size as u64, rom.name.to_ascii_lowercase()), rom);
        }
    }

    // Reserve exact CDN names first. A renamed file must not take the
    // only match for a later record of the same size.
    let mut names = HashSet::new();
    let mut renamed = HashMap::new();
    for content in &tmd.contents {
        let rom = if packed.remove(&(content.index, content.id, content.size)) {
            linked.get_mut(&content.size)?.pop()?
        } else if let Some(rom) = separate.remove(&(content.size, format!("{:08x}", content.id))) {
            rom
        } else {
            *renamed.entry(content.size).or_insert(0usize) += 1;
            continue;
        };
        names.insert(rom.name.clone());
    }

    // Import verified each loose file against its DAT hashes. If older
    // versions have the same size too, require all remaining candidates
    // to be present rather than guessing which one the TMD meant.
    for ((size, _), rom) in separate {
        if let Some(needed) = renamed.get_mut(&size) {
            names.insert(rom.name.clone());
            *needed = needed.saturating_sub(1);
        }
    }
    renamed.values().all(|&needed| needed == 0).then_some(names)
}

/// Recompute the completion of a system's NUS titles whose DAT entry spans
/// several versions, as No-Intro's CDN DAT lists them: each version's TMD, and
/// every content any of them used. Nintendo's servers deliver the newest
/// version, whose TMD lists only the contents it uses, so such a title is
/// complete when its newest TMD and ticket, and the files that TMD lists, are;
/// older TMDs and tickets, and contents only older versions use, are ignored.
/// The newest TMD is read from its file, or from the CIA, ORE or archive holding
/// it. A title whose newest TMD is missing, or is a Wii or DSi TMD, keeps the
/// completion computed from all its ROMs.
pub async fn update_nus_games_completion(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system_id: i64,
) -> Result<()> {
    let mut indexes = HashMap::new();
    for game_id in find_multi_version_nus_game_ids_by_system_id(connection, system_id).await {
        let roms = find_roms_by_game_id_no_parents(connection, game_id).await;
        let Some(newest) = roms
            .iter()
            .filter_map(|rom| Some((rom.name.strip_prefix("tmd.")?.parse::<u16>().ok()?, rom)))
            .max_by_key(|(version, _)| *version)
            .map(|(_, rom)| rom)
        else {
            continue;
        };
        // the servers deliver the newest ticket too, when the entry has several
        let newest_ticket = roms
            .iter()
            .filter_map(|rom| Some((ticket_version(&rom.name)?, rom.id)))
            .max_by_key(|(version, _)| *version)
            .map(|(_, id)| id);
        let Some(romfile_id) = newest.romfile_id else {
            continue;
        };
        let path = find_romfile_by_id(connection, romfile_id)
            .await
            .as_common(connection)
            .await?
            .path;
        let mut cia = None;
        let bytes = if has_extension(&path, CIA_EXTENSION) {
            super::cia::read_cia(progress_bar, &path)
                .await
                .map(|(archive, bytes)| {
                    cia = Some(archive);
                    bytes
                })
        } else if has_extension(&path, ORE_EXTENSION) {
            ore_title_file(&path, &newest.name, &mut indexes)
        } else if has_extension(&path, SEVENZIP_EXTENSION) || has_extension(&path, ZIP_EXTENSION) {
            read_rom(&path, newest).await
        } else {
            tokio::fs::read(&path).await.map_err(anyhow::Error::from)
        };
        let tmd = match bytes.and_then(|bytes| parse_wiiu_tmd(&bytes)) {
            Ok(Some(tmd)) => tmd,
            Ok(None) => continue,
            Err(e) => {
                print_warning(
                    progress_bar,
                    &format!("Failed to read \"{}\": {e:#}", path.display()),
                );
                continue;
            }
        };
        let contents = if let Some(cia) = cia {
            let Some(names) = cia_content_names(&cia, &tmd, &roms, romfile_id) else {
                update_game_completion(connection, game_id, Completion::Partial).await;
                continue;
            };
            names
        } else {
            tmd.contents
                .iter()
                .map(|content| format!("{:08x}", content.id))
                .collect()
        };
        let complete = roms
            .iter()
            .filter(|rom| {
                if is_tmd_name(&rom.name) {
                    return rom.id == newest.id;
                }
                if ticket_version(&rom.name).is_some() {
                    return Some(rom.id) == newest_ticket;
                }
                let name = rom.name.strip_suffix(".h3").unwrap_or(&rom.name);
                !is_content_name(name) || contents.contains(name)
            })
            .all(|rom| rom.romfile_id.is_some());
        let completion = match complete {
            true => Completion::Full,
            false => Completion::Partial,
        };
        update_game_completion(connection, game_id, completion).await;
    }
    Ok(())
}

/// Write the H3 files the NUS title exported to `directory` lacks: No-Intro
/// sometimes leaves one out of its DATs, though the title installs only with
/// it. A failure only warns, since the rest of the title is exported.
pub fn write_missing_h3(progress_bar: &ProgressBar, directory: &Path) {
    // Keys are needed only if an H3 file is missing.
    let (keys, keys_error) = match load_wiiu_keys() {
        Ok(keys) => (keys, None),
        Err(error) => (Vec::new(), Some(error)),
    };
    match wux_rs::write_missing_h3(directory, &keys) {
        Ok(paths) => {
            for path in paths {
                print_info(
                    progress_bar,
                    &format!(
                        "Rebuilt \"{}\", which the DAT leaves out",
                        path.file_name().unwrap().to_string_lossy()
                    ),
                );
            }
        }
        Err(error) => {
            let error = match (error, keys_error) {
                (wux_rs::Error::MissingKey(_), Some(keys_error)) => keys_error.to_string(),
                (error, _) => error.to_string(),
            };
            print_warning(
                progress_bar,
                &format!(
                    "Failed to rebuild the H3 files of \"{}\": {error}",
                    directory.file_name().unwrap().to_string_lossy()
                ),
            );
        }
    }
}

/// Whether `name` is a NUS content's CDN name, its ID in eight hex digits.
fn is_content_name(name: &str) -> bool {
    name.len() == 8 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Whether `game` is a NUS title, an update or DLC as Nintendo's servers
/// deliver it. Every such title names its files alike, `00000000` and on, so
/// each keeps them in a folder of its own.
pub async fn is_nus_title(connection: &mut SqliteConnection, game: &Game) -> bool {
    find_roms_by_game_id_no_parents(connection, game.id)
        .await
        .iter()
        .any(|rom| is_tmd_name(&rom.name))
}

/// Reported by `info`. It never fails, since only WUA needs keys, but says
/// when no Wii U key was imported so that isn't first discovered mid-export.
pub async fn get_version() -> Result<String> {
    Ok(match keys_path().is_ok_and(|path| path.is_file()) {
        true => String::from("built-in"),
        false => String::from("built-in, no Wii U keys imported"),
    })
}
