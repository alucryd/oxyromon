use super::config::*;
use super::crc32::*;
use super::database::*;
use super::generate_playlists::DISC_REGEX;
use super::import_roms::outcome::{note_present, note_stored};
use super::mimetype::*;
use super::model::*;
use super::progress::*;
use super::prompt::prompt_for_games;
use super::util::*;
use super::wux::is_tmd_name;
use anyhow::{Context, Result, bail};
use clap::ArgMatches;
use clap::parser::ValuesRef;
use core::fmt;
use digest::Digest;
use digest_io::IoWrapper;
use indexmap::IndexMap;
use indicatif::ProgressBar;
use md5::Md5;
use num_traits::FromPrimitive;
use rayon::prelude::*;
use sha1::Sha1;
use sqlx::SqliteConnection;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io;
use std::io::prelude::*;
use std::path::{Path, PathBuf};
use std::{fs::File, str::FromStr};

/// Where a PS3 system's updates go, relative to its directory, one folder a
/// firmware version.
pub fn ps3_update_directory(version: &str) -> PathBuf {
    // a version is digits and a dot, read from the PUP: anything else must
    // not climb out
    let version: String = version
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '.')
        .collect();
    let version = match version.trim_matches('.') {
        "" => "unknown",
        version => version,
    };
    Path::new("PS3_UPDATE").join(version)
}

/// Where the PS3 system update of firmware `version` goes in `system`.
pub async fn ps3_update_path(
    connection: &mut SqliteConnection,
    system: &System,
    version: &str,
) -> Result<PathBuf> {
    Ok(get_system_directory(connection, system)
        .await?
        .join(ps3_update_directory(version))
        .join("PS3UPDAT.PUP"))
}

pub(crate) fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02x}", b)).collect()
}

fn exact_game_names(matches: &ArgMatches) -> Option<ValuesRef<'_, String>> {
    matches.try_get_many::<String>("GAME_EXACT").ok().flatten()
}

/// Selects the games to process: exact titles directly, `LIKE` patterns
/// resolved and narrowed down interactively, or every game of the system.
pub async fn select_games(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    system_id: i64,
) -> Result<Vec<Game>> {
    if let Some(game_names) = exact_game_names(matches) {
        let mut games: Vec<Game> = vec![];
        let mut seen = HashSet::new();
        for game_name in game_names {
            if seen.insert(game_name.as_str())
                && let Some(game) =
                    find_full_game_by_exact_name_and_system_id(connection, game_name, system_id)
                        .await
            {
                games.push(game);
            }
        }
        return Ok(games);
    }
    let games = match matches.get_many::<String>("GAME") {
        Some(game_names) => {
            let mut games: Vec<Game> = vec![];
            for game_name in game_names {
                games.append(
                    &mut find_full_games_by_name_and_system_id(connection, game_name, system_id)
                        .await,
                );
            }
            // overlapping patterns repeat games, not always adjacently
            let mut seen = HashSet::new();
            games.retain(|game| seen.insert(game.id));
            prompt_for_games(games, cfg!(test))?
        }
        None => find_full_games_by_system_id(connection, system_id).await,
    };
    Ok(games)
}

/// Warns that the games named with `-g` or `--game-exact` matched nothing,
/// telling apart names that match no game from ones that only match
/// incomplete games.
pub async fn print_no_matching_games(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    matches: &ArgMatches,
    system_id: i64,
) {
    let incomplete = if let Some(game_names) = exact_game_names(matches) {
        let mut incomplete = 0;
        let mut seen = HashSet::new();
        for game_name in game_names {
            if seen.insert(game_name.as_str()) {
                incomplete += count_incomplete_games_by_exact_name_and_system_id(
                    connection, game_name, system_id,
                )
                .await;
            }
        }
        incomplete
    } else if let Some(game_names) = matches.get_many::<String>("GAME") {
        let mut incomplete = 0;
        for game_name in game_names {
            incomplete +=
                count_incomplete_games_by_name_and_system_id(connection, game_name, system_id)
                    .await;
        }
        incomplete
    } else {
        return;
    };
    if incomplete > 0 {
        print_warning(
            progress_bar,
            &format!(
                "No matching complete games found, {} incomplete game(s) match",
                incomplete
            ),
        );
    } else {
        print_warning(progress_bar, "No matching games found");
    }
}

/// Loads the roms and romfiles of the given games, indexed for the conversion
/// functions. `original_roms` limits the roms to the original files.
pub async fn load_rom_data(
    connection: &mut SqliteConnection,
    games: Vec<Game>,
    original_roms: bool,
) -> (
    IndexMap<i64, Vec<Rom>>,
    HashMap<i64, Game>,
    HashMap<i64, Romfile>,
) {
    let game_ids: Vec<i64> = games.par_iter().map(|game| game.id).collect();
    let roms = if original_roms {
        find_original_roms_with_romfile_by_game_ids(connection, &game_ids).await
    } else {
        find_roms_with_romfile_by_game_ids(connection, &game_ids).await
    };
    let romfiles = find_romfiles_by_ids(
        connection,
        roms.par_iter()
            .map(|rom| rom.romfile_id.unwrap())
            .collect::<Vec<i64>>()
            .as_slice(),
    )
    .await;

    let mut roms_by_game_id: IndexMap<i64, Vec<Rom>> = IndexMap::new();
    roms.into_iter().for_each(|rom| {
        let group = roms_by_game_id.entry(rom.game_id).or_default();
        group.push(rom);
    });
    let games_by_id: HashMap<i64, Game> =
        games.into_par_iter().map(|game| (game.id, game)).collect();
    let romfiles_by_id: HashMap<i64, Romfile> = romfiles
        .into_par_iter()
        .map(|romfile| (romfile.id, romfile))
        .collect();

    (roms_by_game_id, games_by_id, romfiles_by_id)
}

/// Splits games into those whose romfiles match any of the given extensions and the rest.
pub fn partition_games_by_extensions(
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: &HashMap<i64, Romfile>,
    extensions: &[&str],
) -> (IndexMap<i64, Vec<Rom>>, IndexMap<i64, Vec<Rom>>) {
    roms_by_game_id.into_iter().partition(|(_, roms)| {
        roms.par_iter().any(|rom| {
            let path = &romfiles_by_id.get(&rom.romfile_id.unwrap()).unwrap().path;
            extensions.iter().any(|extension| path.ends_with(extension))
        })
    })
}

/// Splits games into those whose romfiles cover all of the given extensions and the rest.
pub fn partition_games_by_all_extensions(
    roms_by_game_id: IndexMap<i64, Vec<Rom>>,
    romfiles_by_id: &HashMap<i64, Romfile>,
    extensions: &[&str],
) -> (IndexMap<i64, Vec<Rom>>, IndexMap<i64, Vec<Rom>>) {
    roms_by_game_id.into_iter().partition(|(_, roms)| {
        extensions.iter().all(|extension| {
            roms.par_iter().any(|rom| {
                romfiles_by_id
                    .get(&rom.romfile_id.unwrap())
                    .unwrap()
                    .path
                    .ends_with(extension)
            })
        })
    })
}

#[derive(Clone)]
pub struct CommonRomfile {
    pub path: PathBuf,
    pub system_id: Option<i64>,
}

impl CommonRomfile {
    pub fn with_system(mut self, system_id: Option<i64>) -> Self {
        self.system_id = system_id;
        self
    }
}

pub struct IsoRomfile {
    pub romfile: CommonRomfile,
}

pub struct CueBinRomfile {
    pub cue_romfile: CommonRomfile,
    pub bin_romfiles: Vec<CommonRomfile>,
}

pub trait FromPath<T> {
    fn from_path<P: AsRef<Path>>(path: &P) -> Result<T>;
}

pub trait CommonFile {
    async fn get_sorted_path(
        &self,
        connection: &mut SqliteConnection,
        system: &System,
        game: &Game,
        rom: &Rom,
        subfolders: &Option<SubfolderScheme>,
        extension: &Option<&str>,
    ) -> Result<PathBuf>;

    async fn get_relative_path(&self, connection: &mut SqliteConnection) -> Result<&Path>;

    async fn rename<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        new_path: &P,
        quiet: bool,
    ) -> Result<CommonRomfile>;

    async fn copy<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        quiet: bool,
    ) -> Result<CommonRomfile>;

    async fn delete(&self, progress_bar: &ProgressBar, quiet: bool) -> Result<()>;
}

/// Access to the underlying file of a format-specific romfile wrapper.
pub trait GetRomfile {
    fn romfile(&self) -> &CommonRomfile;
}

impl GetRomfile for CommonRomfile {
    fn romfile(&self) -> &CommonRomfile {
        self
    }
}

impl GetRomfile for IsoRomfile {
    fn romfile(&self) -> &CommonRomfile {
        &self.romfile
    }
}

pub trait AsCommon {
    async fn as_common(&self, connection: &mut SqliteConnection) -> Result<CommonRomfile>;
}

pub trait ToCommon {
    async fn to_common<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<CommonRomfile>;
}

pub trait AsIso {
    fn as_iso(self) -> Result<IsoRomfile>;
}

pub trait AsCueBin {
    fn as_cue_bin(self, bin_romfiles: Vec<CommonRomfile>) -> Result<CueBinRomfile>;
}

pub trait ToIso {
    async fn to_iso<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
    ) -> Result<IsoRomfile>;
}

pub trait ToCueBin {
    async fn to_cue_bin<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        cue_romfile: Option<CommonRomfile>,
        bin_roms: &[&Rom],
        quiet: bool,
    ) -> Result<CueBinRomfile>;
}

/// The most a patch may write for `source`: room for expansion hacks and disc
/// translations, but not for a malicious patch to fill the disk.
pub fn patch_output_limit(source: &Path) -> Result<u64> {
    Ok(source.metadata()?.len().saturating_mul(4) + (256 << 20))
}

pub trait Patch {
    /// Applies the patch to `source`, writing `output`; paths rather than a
    /// directory, so that patches can chain.
    async fn patch(&self, progress_bar: &ProgressBar, source: &Path, output: &Path) -> Result<()>;
}

pub trait Playlist {
    async fn get_playlist_path(
        &self,
        connection: &mut SqliteConnection,
        system: &System,
        subfolders: &Option<SubfolderScheme>,
    ) -> Result<PathBuf>;
}

pub trait Size {
    async fn get_size(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
    ) -> Result<u64>;
}

pub trait HashAndSize {
    async fn get_hash_and_size(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        position: usize,
        total: usize,
        hash_algorithm: &HashAlgorithm,
    ) -> Result<(String, u64)>;

    /// The hash and size of the whole dump, for a format whose [`Self::get_hash_and_size`] leaves
    /// out a header that a DAT may include. None for any other.
    async fn get_whole_hash_and_size(
        &self,
        _connection: &mut SqliteConnection,
        _progress_bar: &ProgressBar,
        _position: usize,
        _total: usize,
        _hash_algorithm: &HashAlgorithm,
    ) -> Result<Option<(String, u64)>> {
        Ok(None)
    }
}

pub trait HeaderedHashAndSize {
    async fn get_file_and_header_size(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        header: &Header,
    ) -> Result<(File, u64)>;

    async fn get_headered_size(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        header: &Header,
    ) -> Result<u64>;

    async fn get_headered_hash_and_size(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        header: &Header,
        position: usize,
        total: usize,
        hash_algorithm: &HashAlgorithm,
    ) -> Result<(String, u64)>;
}

pub trait Check {
    async fn check(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        header: &Option<Header>,
        roms: &[&Rom],
    ) -> Result<()>;
}

pub trait Persist {
    async fn create(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        romfile_type: RomfileType,
        system_id: Option<i64>,
    ) -> Result<i64>;

    async fn update(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        id: i64,
    ) -> Result<()>;
}

impl FromPath<CommonRomfile> for CommonRomfile {
    fn from_path<P: AsRef<Path>>(path: &P) -> Result<CommonRomfile> {
        Ok(CommonRomfile {
            path: path.as_ref().to_path_buf(),
            system_id: None,
        })
    }
}

impl fmt::Display for CommonRomfile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.path.display())
    }
}

/// The folder a game's file is sorted into, if any: arcade, jbfolder and NUS
/// titles have one unless they are archives, and other games as
/// GAME_SUBFOLDERS says: every one, or those of several files, so a game stays
/// together. The discs of a game share one, named as their playlist is. An ORE
/// is a container as an archive is: a JB folder's or a NUS title's sits where
/// its game's would. The loose files of a GDI set always have a folder of their
/// own, a disc's inside the shared one: names like `disc.gdi` and `track01.bin`
/// repeat across games and discs.
async fn game_folder(
    connection: &mut SqliteConnection,
    system: &System,
    game: &Game,
    rom: &Rom,
    extension: Option<&str>,
    disk_per_rom: bool,
    is_title_cia: bool,
) -> Option<PathBuf> {
    let is_archive = extension.is_some_and(|ext| ARCHIVE_EXTENSIONS.contains(&ext));
    let is_container = is_archive || extension == Some(ORE_EXTENSION) || is_title_cia;
    if (system.arcade && !is_archive)
        || disk_per_rom
        || (game.jbfolder && rom.parent_id.is_some() && !is_container)
    {
        return Some(PathBuf::from(&game.name));
    }
    let game_roms = match is_container {
        true => vec![],
        false => find_roms_by_game_id_no_parents(connection, game.id).await,
    };
    if game_roms.iter().any(|rom| is_tmd_name(&rom.name)) {
        return Some(PathBuf::from(&game.name));
    }
    let is_loose =
        !is_container && !extension.is_some_and(|ext| NON_ORIGINAL_EXTENSIONS.contains(&ext));
    let mut folder = None;
    if !system.arcade {
        let nested = match get_game_subfolders(connection, system).await {
            GameSubfolders::Never => false,
            GameSubfolders::Always => true,
            // a disc of a game of several, or a game whose ROMs are stored as they are
            // rather than in one archive or disc image
            GameSubfolders::Multiple => {
                DISC_REGEX.is_match(&game.name) || (is_loose && game_roms.len() > 1)
            }
        };
        if nested {
            folder = Some(PathBuf::from(&*DISC_REGEX.replace(&game.name, "")));
        }
    }
    if is_loose && is_gdi_set(&game_roms) {
        return match folder {
            Some(shared) if shared != Path::new(&game.name) => Some(shared.join(&game.name)),
            _ => Some(PathBuf::from(&game.name)),
        };
    }
    folder
}

/// Whether a game of these ROMs is a GDI set. `create-dats` lists every file as a game:
/// a sheet by itself goes where any file does, as its tracks do.
pub fn is_gdi_set(roms: &[Rom]) -> bool {
    let is_sheet = |rom: &Rom| has_extension(Path::new(&rom.name), GDI_EXTENSION);
    roms.len() > 1 && roms.iter().any(is_sheet)
}

/// Where the files that a conversion makes from those of the GDI set `game`, in
/// `directory`, go: loose ones when these are one file, `was_loose` being false, an
/// archive or a CHD, and the other way around. It is the folder `sort-roms` has for
/// them, but beneath the same directory: a set stays in `Trash`, or out of it.
pub(crate) async fn converted_gdi_directory(
    connection: &mut SqliteConnection,
    game: &Game,
    rom: &Rom,
    directory: &Path,
    was_loose: bool,
) -> Result<PathBuf> {
    let system = find_system_by_id(connection, game.system_id).await;
    let system_directory = get_system_directory(connection, &system).await?;
    let mut extensions = [Some(GDI_EXTENSION), Some(ZIP_EXTENSION)];
    if !was_loose {
        extensions.reverse();
    }
    let [old_folder, new_folder] = [
        game_folder(connection, &system, game, rom, extensions[0], false, false).await,
        game_folder(connection, &system, game, rom, extensions[1], false, false).await,
    ];
    // where `sort-roms` has the set's own folder: in the system's directory, or in the
    // folder of a letter there, and either can have the game's name too
    let archive_folder = if was_loose { &new_folder } else { &old_folder };
    // a name with a "/" is a folder more
    let name_depth = Path::new(&game.name).components().count();
    let depth = archive_folder.iter().flatten().count() + name_depth;
    let sorted_archive = CommonRomfile::from_path(&directory)?
        .get_sorted_path(connection, &system, game, rom, &None, &Some(ZIP_EXTENSION))
        .await?;
    let sorted_directory = sorted_archive
        .ancestors()
        .nth(depth)
        .filter(|sorted_directory| directory.starts_with(sorted_directory))
        .unwrap_or(&system_directory);
    // the archive of a name with a "/" is in the folder that the name begins with
    let name_folder = Path::new(&game.name)
        .parent()
        .filter(|_| !was_loose)
        .unwrap_or(Path::new(""));
    // GAME_SUBFOLDERS may have changed since the set was sorted, and the loose files of
    // a disc may still be in the folder it shares, where its archive goes
    let parent = [
        old_folder,
        Some(PathBuf::from(&game.name)),
        new_folder.clone(),
        Some(PathBuf::new()),
    ]
    .into_iter()
    .flatten()
    .map(|folder| folder.join(name_folder))
    .filter(|folder| directory.ends_with(folder))
    .filter_map(|folder| directory.ancestors().nth(folder.components().count()))
    .find(|parent| parent.starts_with(sorted_directory))
    .unwrap_or(directory);
    Ok(parent.join(new_folder.unwrap_or_default()))
}

/// The name a game's file is sorted under. A game of several ROMs stored an ORE
/// a ROM, its floppies or a cartridge's chips, keeps each ORE under its ROM's
/// name, as converting names it.
async fn sorted_file_name(
    connection: &mut SqliteConnection,
    system: &System,
    game: &Game,
    rom: &Rom,
    extension: Option<&str>,
    disk_per_rom: bool,
    is_title_cia: bool,
) -> String {
    let ore_per_rom = extension == Some(ORE_EXTENSION) && {
        let roms = find_roms_by_game_id_no_parents(connection, game.id).await;
        roms.len() > 1
            && roms
                .iter()
                .filter(|other| other.romfile_id == rom.romfile_id)
                .count()
                == 1
    };
    match extension {
        Some(ext) if ore_per_rom => Path::new(&rom.name)
            .with_extension(ext)
            .to_string_lossy()
            .into_owned(),
        // a PSV or VCI dump holds the image its ROM names: the ROM's name
        // with its own extension; a BlackFin dump is its ROM, named as any
        Some(ext @ (PSV_EXTENSION | VCI_EXTENSION))
            if Path::new(&rom.name)
                .extension()
                .and_then(|extension| extension.to_str())
                != Some(ext) =>
        {
            Path::new(&rom.name)
                .with_extension(ext)
                .to_string_lossy()
                .into_owned()
        }
        Some(ext) if is_title_cia || NON_ORIGINAL_EXTENSIONS.contains(&ext) => {
            if (system.arcade && !ARCHIVE_EXTENSIONS.contains(&ext)) || disk_per_rom {
                format!("{}.{}", rom.name, ext)
            } else {
                format!("{}.{}", game.name, ext)
            }
        }
        _ => match &system.custom_extension {
            // one name can't be that of every file of a GDI set, whose sheet names its tracks
            Some(custom_ext)
                if !is_gdi_set(&find_roms_by_game_id_no_parents(connection, game.id).await) =>
            {
                format!("{}.{}", game.name, custom_ext)
            }
            _ => rom.name.clone(),
        },
    }
}

impl CommonFile for CommonRomfile {
    async fn get_relative_path(&self, connection: &mut SqliteConnection) -> Result<&Path> {
        // relative to the system's directory when the file lies beneath it,
        // else to the global one, as a file not yet moved out of it
        let system_rom_directory = get_system_rom_directory(connection, self.system_id).await;
        if let Ok(relative_path) = self.path.strip_prefix(system_rom_directory) {
            return Ok(relative_path);
        }
        let rom_directory = get_rom_directory(connection).await;
        let relative_path = self.path.strip_prefix(rom_directory).with_context(|| {
            format!(
                "Failed to convert \"{}\"to relative path",
                self.path.display()
            )
        })?;
        Ok(relative_path)
    }

    async fn rename<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        new_path: &P,
        quiet: bool,
    ) -> Result<CommonRomfile> {
        if self.path != new_path.as_ref() {
            rename_file(progress_bar, &self.path, new_path, quiet).await?;
        }
        CommonRomfile::from_path(new_path)
    }

    async fn copy<P: AsRef<Path>>(
        &self,
        progress_bar: &ProgressBar,
        destination_directory: &P,
        quiet: bool,
    ) -> Result<CommonRomfile> {
        let new_path = destination_directory
            .as_ref()
            .join(self.path.file_name().unwrap());
        copy_file(progress_bar, &self.path, &new_path, quiet).await?;
        CommonRomfile::from_path(&new_path)
    }

    async fn delete(&self, progress_bar: &ProgressBar, quiet: bool) -> Result<()> {
        remove_file(progress_bar, &self.path, quiet).await?;
        Ok(())
    }

    async fn get_sorted_path(
        &self,
        connection: &mut SqliteConnection,
        system: &System,
        game: &Game,
        rom: &Rom,
        subfolder_scheme: &Option<SubfolderScheme>,
        extension: &Option<&str>,
    ) -> Result<PathBuf> {
        let extension = extension.or_else(|| self.path.extension()?.to_str());

        // a PS3 system update, one file for every JB folder built on its firmware
        if game.jbfolder
            && rom.parent_id.is_some()
            && rom.name == ird_rs::UPDATE_PATH
            && let Ok(version) = ird_rs::pup_version(&self.path)
        {
            return ps3_update_path(connection, system, &version).await;
        }

        // sorting
        let mut sorted_path = match game.sorting {
            s if s == Sorting::OneRegion as i64 => {
                get_one_region_directory(connection, system).await?
            }
            s if s == Sorting::Ignored as i64 => {
                get_trash_directory(connection, Some(system)).await?
            }
            _ => get_system_directory(connection, system).await?,
        };

        // subfolders
        let subfolder_scheme = match subfolder_scheme {
            Some(scheme) => scheme,
            None => match Sorting::from_i64(game.sorting) {
                Some(Sorting::OneRegion) => &SubfolderScheme::from_str(
                    &get_string(connection, "REGIONS_ONE_SUBFOLDERS", Some(system.id))
                        .await
                        .unwrap(),
                )
                .unwrap(),
                Some(Sorting::AllRegions) => &SubfolderScheme::from_str(
                    &get_string(connection, "REGIONS_ALL_SUBFOLDERS", Some(system.id))
                        .await
                        .unwrap(),
                )
                .unwrap(),
                Some(Sorting::Ignored) | None => &SubfolderScheme::None,
            },
        };
        if subfolder_scheme == &SubfolderScheme::Alpha {
            sorted_path.push(compute_alpha_subfolder(&game.name));
        }

        // a CIA imported for a CDN title holds all its ROMs, named after its game as import names it
        let is_title_cia =
            extension == Some(CIA_EXTENSION) && !has_extension(Path::new(&rom.name), CIA_EXTENSION);
        // a game of several MAME disks keeps each CHD in its folder under the disk's name, as
        // arcade does, so that one disk does not take another's place
        let disk_per_rom = !system.arcade
            && rom.disk
            && extension == Some(CHD_EXTENSION)
            && find_roms_by_game_id_no_parents(connection, game.id)
                .await
                .iter()
                .filter(|rom| rom.disk)
                .count()
                > 1;
        if let Some(folder) = game_folder(
            connection,
            system,
            game,
            rom,
            extension,
            disk_per_rom,
            is_title_cia,
        )
        .await
        {
            sorted_path.push(folder);
        }

        let filename = sorted_file_name(
            connection,
            system,
            game,
            rom,
            extension,
            disk_per_rom,
            is_title_cia,
        )
        .await;
        sorted_path.push(filename);
        Ok(sorted_path)
    }
}

impl Size for CommonRomfile {
    async fn get_size(
        &self,
        _connection: &mut SqliteConnection,
        _progress_bar: &ProgressBar,
    ) -> Result<u64> {
        let metadata = self
            .path
            .metadata()
            .with_context(|| format!("Failed to read \"{}\"", self.path.display()))?;
        Ok(metadata.len())
    }
}

impl HashAndSize for CommonRomfile {
    async fn get_hash_and_size(
        &self,
        _connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        position: usize,
        total: usize,
        hash_algorithm: &HashAlgorithm,
    ) -> Result<(String, u64)> {
        let mut file = open_file_sync(&self.path)?;
        let file_size = file
            .metadata()
            .context("Failed to read file metadata")?
            .len();

        progress_bar.reset();
        progress_bar.set_message(format!(
            "Computing {} ({}/{})",
            hash_algorithm, position, total
        ));
        progress_bar.set_style(get_bytes_progress_style());
        progress_bar.set_length(file_size);

        let (hash, _) = hash_reader(&mut file, progress_bar, hash_algorithm)?;

        progress_bar.set_message("");
        progress_bar.set_style(get_none_progress_style());

        Ok((hash, file_size))
    }
}

/// Hash everything `reader` yields, advancing `progress_bar` as it goes, and
/// return the hash alongside the number of bytes read.
///
/// Kept separate from any particular romfile so that a backend able to decode a
/// disc image on the fly can hash the stream without writing it out first.
pub fn hash_reader<R: Read + ?Sized>(
    reader: &mut R,
    progress_bar: &ProgressBar,
    hash_algorithm: &HashAlgorithm,
) -> Result<(String, u64)> {
    let size;
    let hash = match hash_algorithm {
        HashAlgorithm::Crc => {
            let mut digest = Crc32::new();
            size = io::copy(reader, &mut progress_bar.wrap_write(&mut digest))
                .context("Failed to copy data")?;
            to_hex(&digest.finalize())
        }
        HashAlgorithm::Md5 => {
            let mut digest = IoWrapper(Md5::new());
            size = io::copy(reader, &mut progress_bar.wrap_write(&mut digest))
                .context("Failed to copy data")?;
            to_hex(&digest.0.finalize())
        }
        HashAlgorithm::Sha1 => {
            let mut digest = IoWrapper(Sha1::new());
            size = io::copy(reader, &mut progress_bar.wrap_write(&mut digest))
                .context("Failed to copy data")?;
            to_hex(&digest.0.finalize())
        }
    };
    Ok((hash, size))
}

/// Hashes and byte count computed from a file in a single sequential read.
#[derive(Clone)]
pub struct FileHashes {
    pub size: u64,
    pub crc: Option<String>,
    pub md5: Option<String>,
    pub sha1: Option<String>,
}

/// Compute any requested subset of CRC32, MD5, and SHA1 for `path` in a single
/// sequential read pass, advancing `progress_bar` once.
pub async fn hash_file_multi<P: AsRef<Path>>(
    path: P,
    progress_bar: &ProgressBar,
    need_crc: bool,
    need_md5: bool,
    need_sha1: bool,
) -> Result<FileHashes> {
    let path = path.as_ref().to_path_buf();
    let bar = progress_bar.clone();
    tokio::task::spawn_blocking(move || {
        let mut file = open_file_sync(&path)?;
        let total_size = file.metadata()?.len();
        if !need_crc && !need_md5 && !need_sha1 {
            return Ok(FileHashes {
                size: total_size,
                crc: None,
                md5: None,
                sha1: None,
            });
        }
        bar.reset();
        bar.set_style(get_bytes_progress_style());
        bar.set_length(total_size);
        bar.set_message("Computing hashes");

        let hashes = hash_reader_multi(
            &mut file,
            &mut |read| bar.inc(read),
            need_crc,
            need_md5,
            need_sha1,
        )
        .context("Failed to read file")?;

        bar.set_message("");
        bar.set_style(get_none_progress_style());
        Ok(hashes)
    })
    .await
    .context("Hash task failed")?
}

/// Compute any requested subset of CRC32, MD5, and SHA1 of everything `reader`
/// yields in a single pass, telling `progress` the bytes read.
pub fn hash_reader_multi<R: Read>(
    reader: &mut R,
    progress: &mut dyn FnMut(u64),
    need_crc: bool,
    need_md5: bool,
    need_sha1: bool,
) -> io::Result<FileHashes> {
    let mut crc = need_crc.then(Crc32::new);
    let mut md5 = need_md5.then(Md5::new);
    let mut sha1 = need_sha1.then(Sha1::new);

    let mut buf = [0u8; 64 * 1024];
    let mut size: u64 = 0;
    loop {
        let read = reader.read(&mut buf)?;
        if read == 0 {
            break;
        }
        let chunk = &buf[..read];
        if let Some(ref mut hasher) = crc {
            Digest::update(hasher, chunk);
        }
        if let Some(ref mut hasher) = md5 {
            Digest::update(hasher, chunk);
        }
        if let Some(ref mut hasher) = sha1 {
            Digest::update(hasher, chunk);
        }
        size += read as u64;
        progress(read as u64);
    }
    Ok(FileHashes {
        size,
        crc: crc.map(|h| to_hex(&h.finalize())),
        md5: md5.map(|h| to_hex(&h.finalize())),
        sha1: sha1.map(|h| to_hex(&h.finalize())),
    })
}

/// The algorithm to verify `rom` with, picked from whichever checksum the
/// database holds for it.
pub fn get_hash_algorithm(rom: &Rom) -> Result<HashAlgorithm> {
    if rom.crc.is_some() {
        Ok(HashAlgorithm::Crc)
    } else if rom.md5.is_some() {
        Ok(HashAlgorithm::Md5)
    } else if rom.sha1.is_some() {
        Ok(HashAlgorithm::Sha1)
    } else {
        bail!("Not possible")
    }
}

/// Compare a computed hash and size against what the database expects of `rom`.
pub fn compare_hash_and_size(
    rom: &Rom,
    hash: &str,
    size: u64,
    hash_algorithm: &HashAlgorithm,
) -> Result<()> {
    if rom.size > 0 && size != rom.size as u64 {
        bail!("Size mismatch");
    };
    let expected = match hash_algorithm {
        HashAlgorithm::Crc => rom.crc.as_ref(),
        HashAlgorithm::Md5 => rom.md5.as_ref(),
        HashAlgorithm::Sha1 => rom.sha1.as_ref(),
    };
    if Some(&hash.to_string()) != expected {
        bail!("Checksum mismatch");
    }
    Ok(())
}

/// Checks whether `prefix` begins with a `header_size`-byte header matching all `rules`.
pub fn matches_header_rules(prefix: &[u8], header_size: usize, rules: &[Rule]) -> bool {
    if header_size == 0 || prefix.len() < header_size {
        return false;
    }
    rules.iter().all(|rule| {
        let Ok(start_byte) = usize::try_from(rule.start_byte) else {
            return false;
        };
        if start_byte >= header_size {
            return false;
        }
        to_hex(&prefix[start_byte..header_size]).starts_with(&rule.hex_value.to_ascii_lowercase())
    })
}

impl HeaderedHashAndSize for CommonRomfile {
    async fn get_file_and_header_size(
        &self,
        connection: &mut SqliteConnection,
        _progress_bar: &ProgressBar,
        header: &Header,
    ) -> Result<(File, u64)> {
        let mut file = open_file_sync(&self.path)?;
        let mut header_size: u64 = 0;

        // extract a potential header, revert if none is found
        if let Ok(candidate_size) = usize::try_from(header.size)
            && candidate_size > 0
        {
            let rules = find_rules_by_header_id(connection, header.id).await;
            let mut buffer: Vec<u8> = Vec::with_capacity(candidate_size);
            (&mut file)
                .take(candidate_size as u64)
                .read_to_end(&mut buffer)
                .context("Failed to read into buffer")?;

            if matches_header_rules(&buffer, candidate_size, &rules) {
                header_size = candidate_size as u64;
            } else {
                file.rewind().context("Failed to rewind file")?;
            }
        }

        Ok((file, header_size))
    }

    async fn get_headered_size(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        header: &Header,
    ) -> Result<u64> {
        let (file, header_size) = self
            .get_file_and_header_size(connection, progress_bar, header)
            .await?;
        Ok(file.metadata().unwrap().len() - header_size)
    }

    async fn get_headered_hash_and_size(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        header: &Header,
        position: usize,
        total: usize,
        hash_algorithm: &HashAlgorithm,
    ) -> Result<(String, u64)> {
        let size = self
            .get_headered_size(connection, progress_bar, header)
            .await?;

        progress_bar.reset();
        progress_bar.set_message(format!(
            "Computing {} ({}/{})",
            hash_algorithm, position, total
        ));
        progress_bar.set_style(get_bytes_progress_style());
        progress_bar.set_length(size);

        let mut file = self
            .get_file_and_header_size(connection, progress_bar, header)
            .await?
            .0;
        let hash = match hash_algorithm {
            HashAlgorithm::Crc => {
                let mut digest = Crc32::new();
                io::copy(&mut file, &mut progress_bar.wrap_write(&mut digest))
                    .context("Failed to copy data")?;
                to_hex(&digest.finalize())
            }
            HashAlgorithm::Md5 => {
                let mut digest = IoWrapper(Md5::new());
                io::copy(&mut file, &mut progress_bar.wrap_write(&mut digest))
                    .context("Failed to copy data")?;
                to_hex(&digest.0.finalize())
            }
            HashAlgorithm::Sha1 => {
                let mut digest = IoWrapper(Sha1::new());
                io::copy(&mut file, &mut progress_bar.wrap_write(&mut digest))
                    .context("Failed to copy data")?;
                to_hex(&digest.0.finalize())
            }
        };

        progress_bar.set_message("");
        progress_bar.set_style(get_none_progress_style());

        Ok((hash, size))
    }
}

impl Check for CommonRomfile {
    async fn check(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        header: &Option<Header>,
        roms: &[&Rom],
    ) -> Result<()> {
        print_action(progress_bar, &format!("Checking \"{}\"", self));
        let rom = roms[0];
        let hash_algorithm = get_hash_algorithm(rom)?;
        let (hash, size) = match header {
            Some(header) => {
                self.get_headered_hash_and_size(
                    connection,
                    progress_bar,
                    header,
                    1,
                    1,
                    &hash_algorithm,
                )
                .await?
            }
            None => {
                let (hash, size) = self
                    .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
                    .await?;
                (hash, size)
            }
        };
        compare_hash_and_size(rom, &hash, size, &hash_algorithm)
    }
}

/// The path as text for the database. A name that is not valid UTF-8 cannot
/// be stored: a lossy stand-in would name a different file, so the file is
/// skipped instead.
pub fn utf8_db_path<'a>(progress_bar: &ProgressBar, path: &'a Path) -> Result<&'a str> {
    match path.to_str() {
        Some(path) => Ok(path),
        None => {
            print_warning(
                progress_bar,
                &format!(
                    "Skipping \"{}\", file name is not valid UTF-8",
                    path.display()
                ),
            );
            bail!("file name is not valid UTF-8");
        }
    }
}

impl Persist for CommonRomfile {
    async fn create(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        romfile_type: RomfileType,
        system_id: Option<i64>,
    ) -> Result<i64> {
        let romfile = self.clone().with_system(system_id);
        let path = romfile.get_relative_path(connection).await?;
        let size = romfile.get_size(connection, progress_bar).await?;
        let path = utf8_db_path(progress_bar, path)?;
        create_romfile(connection, path, size, romfile_type, system_id)
            .await
            .with_context(|| format!("Failed to store \"{path}\""))
    }

    async fn update(
        &self,
        connection: &mut SqliteConnection,
        progress_bar: &ProgressBar,
        id: i64,
    ) -> Result<()> {
        // the system the file is now stored for, else the one it was
        let system_id = match self.system_id {
            Some(system_id) => Some(system_id),
            None => find_romfile_by_id(connection, id).await.system_id,
        };
        let romfile = self.clone().with_system(system_id);
        let path = romfile.get_relative_path(connection).await?;
        let size = romfile.get_size(connection, progress_bar).await?;
        let path = utf8_db_path(progress_bar, path)?;
        update_romfile(connection, id, path, size, system_id)
            .await
            .with_context(|| format!("Failed to store \"{path}\""))
    }
}

/// Where the romfile stored at `path` for the system `system_id` is: under
/// the system's `ROM_DIRECTORY`, unless the file is missing there and present
/// under the global one. That fallback reads the rows stored relative to the
/// global directory: those written before the system had a directory of its
/// own, the file still in the global directory, and those written after, the
/// file under the system's directory beneath it. An absolute `path` is itself.
pub async fn resolve_romfile_path(
    connection: &mut SqliteConnection,
    system_id: Option<i64>,
    path: &str,
) -> PathBuf {
    RomDirectories::default()
        .resolve(connection, system_id, path)
        .await
}

/// The ROM directories romfiles resolve under, each looked up once: what a
/// loop over many romfiles resolves them with, where
/// [`resolve_romfile_path`] would read the settings again for each.
#[derive(Default)]
pub struct RomDirectories {
    global: Option<PathBuf>,
    systems: HashMap<i64, PathBuf>,
}

impl RomDirectories {
    /// Where the romfile stored at `path` for the system `system_id` is, as
    /// [`resolve_romfile_path`] describes.
    pub async fn resolve(
        &mut self,
        connection: &mut SqliteConnection,
        system_id: Option<i64>,
        path: &str,
    ) -> PathBuf {
        let rom_directory = match &self.global {
            Some(rom_directory) => rom_directory.clone(),
            None => self
                .global
                .insert(get_rom_directory(connection).await)
                .clone(),
        };
        let Some(system_id) = system_id else {
            return rom_directory.join(path);
        };
        let system_rom_directory = self.system(connection, system_id).await;
        let system_path = system_rom_directory.join(path);
        if system_rom_directory != rom_directory
            && !tokio::fs::try_exists(&system_path).await.unwrap_or(false)
        {
            let global_path = rom_directory.join(path);
            if tokio::fs::try_exists(&global_path).await.unwrap_or(false)
                && !self
                    .owned_by_another(connection, system_id, path, &rom_directory)
                    .await
            {
                return global_path;
            }
        }
        system_path
    }

    /// The `ROM_DIRECTORY` of the system `system_id`.
    async fn system(&mut self, connection: &mut SqliteConnection, system_id: i64) -> PathBuf {
        if let Some(system_rom_directory) = self.systems.get(&system_id) {
            return system_rom_directory.clone();
        }
        let system_rom_directory = get_system_rom_directory(connection, Some(system_id)).await;
        self.systems.insert(system_id, system_rom_directory.clone());
        system_rom_directory
    }

    /// Whether another row stored at `path` may own the file at `path` under
    /// the global `rom_directory`: a global row, one of a system without a
    /// directory of its own, or one of a system whose own file is missing too,
    /// and so falls back to it as well. The fallback must not take that file:
    /// left to neither row, it is reported missing rather than trashed.
    async fn owned_by_another(
        &mut self,
        connection: &mut SqliteConnection,
        system_id: i64,
        path: &str,
        rom_directory: &Path,
    ) -> bool {
        for other in find_romfiles_by_path(connection, path).await {
            let directory = match other.system_id {
                Some(id) if id == system_id => continue,
                Some(id) => self.system(connection, id).await,
                None => rom_directory.to_path_buf(),
            };
            if directory == rom_directory
                || !tokio::fs::try_exists(directory.join(path))
                    .await
                    .unwrap_or(false)
            {
                return true;
            }
        }
        false
    }
}

/// The romfile tracking the file at `path`, a file of the system `system_id`:
/// the row stored relative to the system's `ROM_DIRECTORY`, as every writer
/// stores a file beneath it, else relative to the global one, as rows written
/// before romfiles recorded their system may be. Each is looked for only when
/// `path` lies beneath that directory. A row of the system matches wherever
/// it resolves, as one whose file is still in the global directory resolves
/// there; any other row only when it resolves to `path`, since another system
/// may store the same relative path for a file of its own directory.
pub async fn find_romfile_by_file(
    connection: &mut SqliteConnection,
    system_id: Option<i64>,
    path: &Path,
) -> Result<Option<Romfile>> {
    let mut directories = vec![get_system_rom_directory(connection, system_id).await];
    let rom_directory = get_rom_directory(connection).await;
    if directories[0] != rom_directory {
        directories.push(rom_directory);
    }
    let mut exact_other: Option<Romfile> = None;
    let mut system_match: Option<Romfile> = None;
    for (index, directory) in directories.into_iter().enumerate() {
        if let Ok(relative_path) = path.strip_prefix(&directory) {
            // the database stores text: a path that is not valid UTF-8 is not in it
            let Some(relative_path) = relative_path.to_str() else {
                continue;
            };
            for romfile in find_romfiles_by_path(connection, relative_path).await {
                if resolve_romfile_path(connection, romfile.system_id, &romfile.path).await == path
                {
                    if romfile.system_id == system_id {
                        return Ok(Some(romfile));
                    }
                    if exact_other.is_none() {
                        exact_other = Some(romfile);
                    }
                } else if index == 0
                    && system_id.is_some()
                    && romfile.system_id == system_id
                    && system_match.is_none()
                {
                    system_match = Some(romfile);
                }
            }
        }
    }
    Ok(exact_other.or(system_match))
}

// === CONVERSION IMPLEMENTATIONS ===
/// Whether `source` and `destination` are one directory entry, so that moving
/// one to the other replaces nothing: the same name in the same folder, or one
/// file under names that differ in case only. A symlink and its target are two
/// entries: moved over its target, the symlink would destroy it.
pub(crate) fn is_own_place(source: &Path, destination: &Path) -> bool {
    let same_folder = match (source.parent(), destination.parent()) {
        (Some(left), Some(right)) => paths_refer_to_same_file(left, right),
        _ => false,
    };
    (same_folder && source.file_name() == destination.file_name())
        || (!source.is_symlink()
            && !destination.is_symlink()
            && paths_refer_to_same_file(source, destination))
}

/// Whether `path`, where `romfile` would be put, holds another file, which it
/// would replace: another game's, as two games of a system can list a file of
/// the same name, or one the database does not know. A file with the same bytes
/// can be replaced: an import cut short leaves one. A directory takes the place
/// too: the move would fail, or replace a symlink to one.
pub(crate) async fn holds_another_file(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile: &CommonRomfile,
    path: &Path,
) -> Result<bool> {
    Ok(path.exists()
        && !is_own_place(&romfile.path, path)
        && !(romfile.path.is_file()
            && path.is_file()
            && has_same_bytes(connection, progress_bar, romfile, path).await?))
}

pub(crate) async fn has_same_bytes(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile: &CommonRomfile,
    path: &Path,
) -> Result<bool> {
    let other = CommonRomfile::from_path(&path)?;
    if romfile.get_size(connection, progress_bar).await?
        != other.get_size(connection, progress_bar).await?
    {
        return Ok(false);
    }
    let algorithm = HashAlgorithm::Sha1;
    Ok(romfile
        .get_hash_and_size(connection, progress_bar, 1, 1, &algorithm)
        .await?
        == other
            .get_hash_and_size(connection, progress_bar, 1, 1, &algorithm)
            .await?)
}

pub(crate) async fn create_or_update_romfile<P: AsRef<Path>>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile_path: &P,
    roms: &[&Rom],
    system_id: Option<i64>,
) -> Result<()> {
    let romfile = CommonRomfile::from_path(&romfile_path)?.with_system(system_id);
    let existing_romfile = find_romfile_by_file(connection, system_id, &romfile.path).await?;
    let romfile_id = match existing_romfile {
        Some(existing_romfile) => {
            romfile
                .update(connection, progress_bar, existing_romfile.id)
                .await?;
            existing_romfile.id
        }
        None => {
            romfile
                .create(connection, progress_bar, RomfileType::Romfile, system_id)
                .await?
        }
    };
    for rom in roms {
        update_rom_romfile(connection, rom.id, Some(romfile_id)).await;
    }
    note_stored(roms.iter().copied());
    Ok(())
}

/// Every end of `path` that starts at one of its names: a row's path is one of
/// them, whichever folder above the file is its `ROM_DIRECTORY`. On Windows, a
/// row whose ROM is in a folder mixes both separators, and is none of them.
fn path_endings(path: &Path) -> Vec<String> {
    let names: Vec<&OsStr> = path.iter().collect();
    (0..names.len())
        .filter_map(|start| {
            let ending: PathBuf = names[start..].iter().collect();
            ending.to_str().map(str::to_string)
        })
        .collect()
}

/// Whether one of these rows leads to the file at `path`, through symlinks too.
/// A symlink to a library file counts as that file: moved to where the file is,
/// it would replace it, and a row can lead to the file through the symlink.
pub(crate) async fn is_any_romfile_at(
    connection: &mut SqliteConnection,
    romfiles: &[Romfile],
    path: &Path,
) -> bool {
    let size_and_time = |path: &Path| {
        std::fs::metadata(path)
            .ok()
            .map(|metadata| (metadata.len(), metadata.modified().ok()))
    };
    let file = size_and_time(path);
    let mut rom_directories = RomDirectories::default();
    for romfile in romfiles {
        let romfile_path = rom_directories
            .resolve(connection, romfile.system_id, &romfile.path)
            .await;
        // many games can share a file, and comparing paths reads every folder
        // above it: only files that look the same are compared
        if size_and_time(&romfile_path) == file && paths_refer_to_same_file(&romfile_path, path) {
            return true;
        }
    }
    false
}

/// Whether the library uses this file, matched by `hash` if it was: the row of
/// a ROM in any system, a playlist or a patch leads to it, and would lead
/// nowhere without it. Unlike [`find_romfile_by_file`], it sees through symlinks
/// and symlinked folders, and leaves out orphans and trashed duplicates, which
/// may be imported again. To be asked before a file is deleted, not of every
/// file: it reads all the rows.
pub(crate) async fn is_used_file(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile: &CommonRomfile,
    hash: Option<&str>,
) -> Result<bool> {
    let canonicalized_path = get_canonicalized_path(&romfile.path).await?;
    let file_size = romfile.get_size(connection, progress_bar).await?;
    let romfiles = find_used_romfile_candidates(
        connection,
        [&romfile.path, &canonicalized_path].map(|path| path.file_name().and_then(OsStr::to_str)),
        file_size,
        hash,
    )
    .await;
    Ok(is_any_romfile_at(connection, &romfiles, &romfile.path).await)
}

/// Whether `romfile`, which holds `roms`, must be left where it is rather than
/// moved to `new_path`: another row leads to it, and would then lead nowhere.
/// That row is looked for by the file's path, as its DAT may list the file by
/// other hashes, and by the hashes of `roms`, as symlinks can give the file
/// another path than its row's. A file can always be moved out of the trash,
/// where check-roms and sort-roms leave its row. One being relocated follows
/// its game whatever other row leads to it.
pub(crate) async fn must_stay(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile: &CommonRomfile,
    roms: &[&Rom],
    new_path: &Path,
    relocating: bool,
) -> bool {
    if relocating || is_own_place(&romfile.path, new_path) {
        return false;
    }
    let mut romfiles = find_used_romfiles_by_paths(connection, &path_endings(&romfile.path)).await;
    for rom in roms {
        romfiles.extend(find_romfiles_of_identical_roms(connection, rom).await);
    }
    let must_stay = is_any_romfile_at(connection, &romfiles, &romfile.path).await;
    if must_stay {
        print_skip(progress_bar, "In use by the library, leaving it");
        note_present();
    }
    must_stay
}

impl AsCommon for Romfile {
    async fn as_common(&self, connection: &mut SqliteConnection) -> Result<CommonRomfile> {
        Ok(CommonRomfile {
            path: resolve_romfile_path(connection, self.system_id, &self.path).await,
            system_id: self.system_id,
        })
    }
}

impl AsIso for CommonRomfile {
    fn as_iso(self) -> Result<IsoRomfile> {
        if self
            .path
            .extension()
            .unwrap()
            .to_str()
            .unwrap()
            .to_lowercase()
            != ISO_EXTENSION
        {
            bail!("Not a valid iso");
        }
        Ok(IsoRomfile { romfile: self })
    }
}

impl AsCueBin for CommonRomfile {
    fn as_cue_bin(self, bin_romfiles: Vec<CommonRomfile>) -> Result<CueBinRomfile> {
        if self
            .path
            .extension()
            .unwrap()
            .to_str()
            .unwrap()
            .to_lowercase()
            != CUE_EXTENSION
        {
            bail!("Not a valid cue");
        }
        for bin_romfile in &bin_romfiles {
            if bin_romfile
                .path
                .extension()
                .unwrap()
                .to_str()
                .unwrap()
                .to_lowercase()
                != BIN_EXTENSION
            {
                bail!("Not a valid bin");
            }
        }
        Ok(CueBinRomfile {
            cue_romfile: self,
            bin_romfiles,
        })
    }
}

impl Playlist for Game {
    async fn get_playlist_path(
        &self,
        connection: &mut SqliteConnection,
        system: &System,
        subfolder_scheme: &Option<SubfolderScheme>,
    ) -> Result<PathBuf> {
        let mut playlist_path = if self.sorting == Sorting::OneRegion as i64 {
            get_one_region_directory(connection, system).await?
        } else {
            get_system_directory(connection, system).await?
        };
        let subfolder_scheme = match subfolder_scheme {
            Some(scheme) => scheme,
            None => match Sorting::from_i64(self.sorting) {
                Some(Sorting::OneRegion) => &SubfolderScheme::from_str(
                    &get_string(connection, "REGIONS_ONE_SUBFOLDERS", Some(system.id))
                        .await
                        .unwrap(),
                )
                .unwrap(),
                Some(Sorting::AllRegions) => &SubfolderScheme::from_str(
                    &get_string(connection, "REGIONS_ALL_SUBFOLDERS", Some(system.id))
                        .await
                        .unwrap(),
                )
                .unwrap(),
                Some(Sorting::Ignored) | None => &SubfolderScheme::None,
            },
        };
        if subfolder_scheme == &SubfolderScheme::Alpha {
            playlist_path = playlist_path.join(compute_alpha_subfolder(&self.name));
        }
        let playlist_name = DISC_REGEX.replace(&self.name, "");
        // beside the discs, in the folder they share, unless GAME_SUBFOLDERS is never
        if !system.arcade && get_game_subfolders(connection, system).await != GameSubfolders::Never
        {
            playlist_path = playlist_path.join(playlist_name.as_ref());
        }
        playlist_path = playlist_path.join(format!("{}.{}", playlist_name, M3U_EXTENSION));
        Ok(playlist_path)
    }
}

/// The system's `GAME_SUBFOLDERS`, the global one where it sets none.
async fn get_game_subfolders(connection: &mut SqliteConnection, system: &System) -> GameSubfolders {
    GameSubfolders::from_str(
        &get_string(connection, "GAME_SUBFOLDERS", Some(system.id))
            .await
            .unwrap(),
    )
    .unwrap()
}

#[cfg(test)]
mod tests;
