use super::archive;
use super::archive::{ArchiveFile, AsArchive};
use super::chd::{AsChd, ChdRomfile, ChdType};
use super::cia;
use super::common::*;
use super::config::*;
use super::convert_roms::{ConvertOpts, convert_system, is_any_taken, is_gdi_game, warn_taken};
use super::database::*;
use super::gdi::{is_gdi_name, parse_gdi_track_names};
use super::mimetype::*;
use super::model::*;
use super::nsz::AsNsz;
use super::ore::{AsOre, OreRomfile};
use super::progress::*;
use super::prompt::*;
use super::ps3;
use super::psv::AsPsv;
use super::rvz::AsRvz;
use super::util::*;
use super::wux::{AsWua, AsWux, find_store, store_ticket};
use super::xso::AsXso;
use anyhow::{Result, bail};
use clap::value_parser;
use clap::{Arg, ArgAction, ArgMatches, Command};
use indicatif::ProgressBar;
use num_traits::FromPrimitive;
use rayon::prelude::*;
use sqlx::sqlite::SqliteConnection;
use std::collections::{HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};
use strsim::jaro_winkler;
use strum::{Display, IntoEnumIterator};
use walkdir::WalkDir;

#[derive(Display, PartialEq)]
enum MatchState {
    Valid = 0,
    Duplicate = 1,
    Invalid = 2,
    Skipped = 3,
}

#[derive(Clone, Copy, PartialEq)]
pub enum UnattendedMode {
    None,
    Skip,
    First,
}

impl UnattendedMode {
    pub fn from_str(s: &str) -> Self {
        match s {
            "skip" => UnattendedMode::Skip,
            "first" => UnattendedMode::First,
            _ => UnattendedMode::None,
        }
    }
}

mod in_place;

struct MatchResult {
    state: MatchState,
    system: Option<System>,
    game: Option<Game>,
    rom: Option<Rom>,
    hash_algorithm: Option<String>,
    hash: Option<String>,
}

/// What importing a file came to.
#[derive(Debug)]
pub enum RomImport<T> {
    /// Where the file went, nothing when it was not imported
    Done(T),
    /// The file was left where it is, another having its place, this path: any file for a GDI
    /// set's, only a waiting one for others. Not warned about, as the caller may try again
    PlaceTaken(PathBuf),
}

impl<T: Default> RomImport<T> {
    /// Where the file went, with a warning when another one has its place
    pub fn or_warn(self, progress_bar: &ProgressBar) -> T {
        match self {
            Self::Done(imported) => imported,
            Self::PlaceTaken(path) => {
                warn_taken(progress_bar, &path);
                T::default()
            }
        }
    }
}

pub fn subcommand() -> Command {
    Command::new("import-roms")
        .about("Validate and import ROM files or directories into oxyromon")
        .arg(
            Arg::new("ROMS")
                .help("Set the ROM files or directories to import")
                .required(true)
                .num_args(1..)
                .index(1)
                .value_parser(value_parser!(PathBuf)),
        )
        .arg(
            Arg::new("SYSTEM")
                .short('s')
                .long("system")
                .help("Select systems by name")
                .required(false)
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("TRASH")
                .short('t')
                .long("trash")
                .help("Trash invalid ROM files")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("DELETE")
                .short('d')
                .long("delete")
                .help("Delete invalid ROM files (hard delete)")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("FORCE")
                .short('f')
                .long("force")
                .help("Force import of existing ROM files")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("UNATTENDED")
                .short('u')
                .long("unattended")
                .help("Handle ROM files that require human intervention (skip: skip, first: auto-select first match)")
                .required(false)
                .value_name("MODE")
                .default_value("none")
                .value_parser(["none", "skip", "first"]),
        )
        .arg(
            Arg::new("EXTRACT")
                .short('x')
                .long("extract")
                .help("Extract top-level archives before importing their contents")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("AS_IS")
                .short('a')
                .long("as-is")
                .help("Import ROM files as-is without converting them")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("IN_PLACE")
                .long("in-place")
                .help("Adopt existing merged arcade ZIPs inside ROM_DIRECTORY without extracting them")
                .required(false)
                .action(ArgAction::SetTrue)
                .conflicts_with_all(["EXTRACT", "TRASH", "DELETE"]),
        )
}

pub async fn main(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<()> {
    // -s is authoritative: matching no system must not fall back to all of them
    let systems: Vec<Option<System>> = match matches.get_many::<String>("SYSTEM") {
        Some(system_names) => {
            let systems = resolve_systems_by_name_like(connection, system_names).await;
            if systems.is_empty() {
                bail!("No matching system found");
            }
            systems.into_iter().map(Some).collect()
        }
        None => vec![None],
    };

    let trash = matches.get_flag("TRASH");
    let delete = matches.get_flag("DELETE");

    // Validate that trash and delete are mutually exclusive
    if trash && delete {
        bail!("Cannot use both --trash and --delete flags simultaneously");
    }

    let force = matches.get_flag("FORCE");
    let unattended_mode =
        UnattendedMode::from_str(matches.get_one::<String>("UNATTENDED").unwrap().as_str());
    let as_is = matches.get_flag("AS_IS");
    let in_place = matches.get_flag("IN_PLACE");

    let mut in_place_index = if in_place {
        let [Some(target)] = systems.as_slice() else {
            bail!("--in-place requires --system (-s) matching a single arcade system");
        };
        if !target.arcade {
            bail!("--in-place is only supported for arcade systems");
        }
        if !matches!(
            Merging::from_i64(target.merging),
            Some(Merging::Split | Merging::Merged)
        ) {
            bail!("--in-place requires a Split or Merged arcade system");
        }
        Some(in_place::InPlaceIndex::load(connection, target).await)
    } else {
        None
    };

    let mut system_ids: HashSet<i64> = HashSet::new();
    let mut game_ids: HashSet<i64> = HashSet::new();

    // Collect paths and determine order for CHD imports (children before parents)
    let paths: Vec<PathBuf> = matches
        .get_many::<PathBuf>("ROMS")
        .unwrap()
        .cloned()
        .collect();

    // Create a list with priority information
    let mut paths_with_priority: Vec<(PathBuf, i32)> = Vec::new();
    for path in paths {
        let priority = if path.is_file() {
            if let Ok(Some(mimetype)) = get_mimetype(&path).await {
                if mimetype.extension() == CHD_EXTENSION {
                    let romfile = CommonRomfile {
                        path: path.clone(),
                        system_id: None,
                    };
                    if let Ok((_, _, _, _, parent_sha1, _, _)) = romfile.parse_chd().await {
                        if parent_sha1.is_some() {
                            0 // CHD with parent (child) comes first
                        } else {
                            1 // CHD without parent comes after
                        }
                    } else {
                        2 // Failed to parse, treat as regular
                    }
                } else {
                    2 // Not a CHD
                }
            } else {
                2 // No mimetype or failed to get mimetype
            }
        } else {
            2 // Directory or not a file
        };
        paths_with_priority.push((path, priority));
    }

    // Sort by priority
    paths_with_priority.sort_by_key(|(_, priority)| *priority);

    // Extract sorted paths
    let sorted_paths: Vec<PathBuf> = paths_with_priority
        .into_iter()
        .map(|(path, _)| path)
        .collect();

    for path in sorted_paths {
        let tmp_directory = if in_place {
            None
        } else {
            Some(create_tmp_directory(connection).await?)
        };
        let mut path = get_canonicalized_path(&path).await?;
        if !in_place && !path.is_dir() {
            let mimetype = get_mimetype(&path).await?;
            if matches.get_flag("EXTRACT")
                && mimetype.is_some()
                && ARCHIVE_EXTENSIONS.contains(&mimetype.as_ref().unwrap().extension())
            {
                let tmp_dir = tmp_directory.as_ref().unwrap();
                for archive_romfile in CommonRomfile::from_path(&path)?
                    .as_archive(progress_bar, None)
                    .await?
                {
                    archive_romfile
                        .to_common(progress_bar, &tmp_dir.path())
                        .await?;
                }
                path = tmp_dir.path().to_path_buf();
            }
        }
        for system in &systems {
            // the system before may have taken all of it
            if !path.exists() {
                break;
            }
            if let Some(system) = system {
                print_header(progress_bar, &format!("Searching in \"{}\"", system.name));
            }
            let header = match system {
                Some(system) => find_header_by_system_id(connection, system.id).await,
                None => None,
            };
            if path.is_dir() {
                if !in_place && wux_rs::tmd_path(&path).is_some() {
                    print_subheader(
                        progress_bar,
                        &format!(
                            "Processing \"{}\"",
                            path.file_name().unwrap().to_string_lossy()
                        ),
                    );
                    if let Some([system_id, game_id]) = import_nus(
                        connection,
                        progress_bar,
                        &system.as_ref(),
                        &path,
                        unattended_mode,
                    )
                    .await?
                    {
                        system_ids.insert(system_id);
                        game_ids.insert(game_id);
                    }
                } else if !in_place && path.join(PS3_DISC_SFB).is_file() {
                    print_subheader(
                        progress_bar,
                        &format!(
                            "Processing \"{}\"",
                            path.file_name().unwrap().to_string_lossy()
                        ),
                    );
                    match system.as_ref() {
                        Some(system) => {
                            let system_id = import_jbfolder(
                                connection,
                                progress_bar,
                                system,
                                &path,
                                unattended_mode,
                            )
                            .await?;
                            system_ids.insert(system_id);
                        }
                        // A jukebox folder names no system of its own, so
                        // without one on the command line there is nothing to
                        // resolve it against but a question.
                        None if unattended_mode != UnattendedMode::None => {
                            print_warning(
                                progress_bar,
                                "PlayStation 3 folder needs a system, skipping",
                            );
                        }
                        None => {
                            let system =
                                prompt_for_system_like(connection, None, "%PlayStation 3%").await?;
                            let system_id = import_jbfolder(
                                connection,
                                progress_bar,
                                &system,
                                &path,
                                unattended_mode,
                            )
                            .await?;
                            system_ids.insert(system_id);
                        }
                    }
                } else {
                    let mut walker = WalkDir::new(&path).into_iter();
                    while let Some(entry) = walker.next() {
                        let Ok(entry) = entry else { continue };
                        // an ORE store, its thin OREs'
                        if entry.path().is_dir() && entry.file_name() == ore_rs::STORE_DIR {
                            walker.skip_current_dir();
                            continue;
                        }
                        if in_place && entry.path().is_dir() && entry.file_name() == "Trash" {
                            walker.skip_current_dir();
                            continue;
                        }
                        // a NUS title's folder is imported whole
                        if !in_place
                            && entry.path().is_dir()
                            && wux_rs::tmd_path(entry.path()).is_some()
                        {
                            walker.skip_current_dir();
                            print_subheader(
                                progress_bar,
                                &format!("Processing \"{}\"", entry.file_name().to_string_lossy()),
                            );
                            match import_nus(
                                connection,
                                progress_bar,
                                &system.as_ref(),
                                &entry.path(),
                                unattended_mode,
                            )
                            .await
                            {
                                Ok(Some([system_id, game_id])) => {
                                    system_ids.insert(system_id);
                                    game_ids.insert(game_id);
                                }
                                Ok(None) => {}
                                Err(e) => {
                                    print_error(progress_bar, &format!("{e:#}"));
                                    print_info(progress_bar, "Continuing");
                                }
                            }
                            continue;
                        }
                        // a loose GDI folder whose sheet matches a game is imported into it, so
                        // that the files games share go there; the rest go one by one
                        let mut file_paths = vec![];
                        let mut gdi_folder = None;
                        if !in_place
                            && entry.path().is_dir()
                            && let Some(gdi_path) = single_gdi_in_dir(entry.path())
                        {
                            print_subheader(
                                progress_bar,
                                &format!("Processing \"{}\"", entry.file_name().to_string_lossy()),
                            );
                            let imported = match find_gdi_game(
                                connection,
                                progress_bar,
                                &system.as_ref(),
                                entry.path(),
                                &gdi_path,
                                unattended_mode,
                            )
                            .await
                            {
                                Ok(GdiSheetMatch::Unmatched) => Ok(vec![]),
                                Ok(GdiSheetMatch::Skipped) => {
                                    walker.skip_current_dir();
                                    Ok(vec![])
                                }
                                Ok(GdiSheetMatch::Game(matched)) => {
                                    walker.skip_current_dir();
                                    let (gdi_system, game, hash_algorithm) = *matched;
                                    import_gdi(
                                        connection,
                                        progress_bar,
                                        &system.as_ref(),
                                        entry.path(),
                                        &gdi_path,
                                        &gdi_system,
                                        &game,
                                        &hash_algorithm,
                                        force,
                                    )
                                    .await
                                    .map(|(gained, others)| {
                                        // a game that gains nothing is not to be converted
                                        if gained {
                                            system_ids.insert(gdi_system.id);
                                            game_ids.insert(game.id);
                                        }
                                        gdi_folder = Some(entry.path().to_path_buf());
                                        others
                                    })
                                }
                                Err(e) => {
                                    walker.skip_current_dir();
                                    Err(e)
                                }
                            };
                            match imported {
                                Ok(others) => file_paths = others,
                                Err(e) => {
                                    print_error(progress_bar, &format!("{e:#}"));
                                    print_info(progress_bar, "Continuing");
                                }
                            }
                        } else if entry.path().is_file() {
                            file_paths.push(entry.into_path());
                        }
                        for file_path in file_paths {
                            let result = import_rom_with_options(
                                connection,
                                progress_bar,
                                &system.as_ref(),
                                &header,
                                &file_path,
                                trash,
                                delete,
                                force,
                                unattended_mode,
                                as_is,
                                in_place_index.as_mut(),
                                None,
                            )
                            .await;
                            let (new_system_ids, new_game_ids) = match result {
                                Ok(v) => v.or_warn(progress_bar),
                                Err(e) => {
                                    // never write to stdout: it can be an MCP
                                    // protocol channel (see src/mcp.rs)
                                    print_error(progress_bar, &format!("{e:#}"));
                                    print_info(progress_bar, "Continuing");
                                    continue;
                                }
                            };
                            system_ids.extend(new_system_ids);
                            game_ids.extend(new_game_ids);
                        }
                        // the folder goes once its other files have left it
                        if let Some(folder) = gdi_folder
                            && folder
                                .read_dir()
                                .is_ok_and(|mut entries| entries.next().is_none())
                        {
                            remove_directory(progress_bar, &folder, false).await?;
                        }
                    }
                }
            } else {
                let (new_system_ids, new_game_ids) = import_rom_with_options(
                    connection,
                    progress_bar,
                    &system.as_ref(),
                    &header,
                    &path,
                    trash,
                    delete,
                    force,
                    unattended_mode,
                    as_is,
                    in_place_index.as_mut(),
                    None,
                )
                .await?
                .or_warn(progress_bar);
                system_ids.extend(new_system_ids);
                game_ids.extend(new_game_ids);
            }
            print_separator(progress_bar);
        }
    }

    if !as_is && !in_place {
        auto_convert(connection, progress_bar, &system_ids, &game_ids).await?;
    }

    for system_id in system_ids {
        let system = find_system_by_id(connection, system_id).await;
        compute_system_completion(connection, progress_bar, &system).await?;
    }

    Ok(())
}

/// Convert the games imported in this run to each system's `PREFER_FORMAT`, if
/// one is set. Runs after every file has been committed, so a failed conversion
/// never rolls back an import: the ROM simply stays in the format it was
/// imported in, with a warning.
async fn auto_convert(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system_ids: &HashSet<i64>,
    game_ids: &HashSet<i64>,
) -> Result<()> {
    let mut games_by_system: HashMap<i64, Vec<Game>> = HashMap::new();
    for game_id in game_ids {
        let game = find_game_by_id(connection, *game_id).await;
        games_by_system
            .entry(game.system_id)
            .or_default()
            .push(game);
    }

    for system_id in system_ids {
        let Some(format) = get_string(connection, "PREFER_FORMAT", Some(*system_id)).await else {
            continue;
        };
        let games = games_by_system.remove(system_id).unwrap_or_default();
        if games.is_empty() {
            continue;
        }
        let system = find_system_by_id(connection, *system_id).await;
        let opts = ConvertOpts {
            recompress: false,
            diff: false,
            check: true,
            prompt_for_parents: false,
        };
        if let Err(error) =
            convert_system(connection, progress_bar, system, &format, games, &opts).await
        {
            print_warning(
                progress_bar,
                &format!("Auto-conversion to {} failed: {}", format, error),
            );
        }
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub async fn import_rom<P: AsRef<Path>>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    header: &Option<Header>,
    path: &P,
    trash: bool,
    delete: bool,
    force: bool,
    unattended_mode: UnattendedMode,
    as_is: bool,
) -> Result<(HashSet<i64>, HashSet<i64>)> {
    let import = import_rom_with_options(
        connection,
        progress_bar,
        system,
        header,
        path,
        trash,
        delete,
        force,
        unattended_mode,
        as_is,
        None,
        None,
    )
    .await?;
    Ok(import.or_warn(progress_bar))
}

/// [`import_rom`] for a file whose row a DAT update has just deleted: it follows
/// its game even when another ROM's row leads to it through a symlink, and
/// replaces none of the `waiting` files, given by their canonical paths.
pub async fn import_orphan_rom<P: AsRef<Path>>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    header: &Option<Header>,
    path: &P,
    waiting: &HashSet<PathBuf>,
) -> Result<RomImport<(HashSet<i64>, HashSet<i64>)>> {
    import_rom_with_options(
        connection,
        progress_bar,
        &Some(system),
        header,
        path,
        false,
        false,
        false,
        UnattendedMode::Skip,
        false,
        None,
        Some(waiting),
    )
    .await
}

/// As [`import_rom`], also adopting an archive `in_place`, or `relocating` a file as
/// [`import_orphan_rom`] does, given the files that wait for their own place.
#[allow(clippy::too_many_arguments)]
async fn import_rom_with_options<P: AsRef<Path>>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    header: &Option<Header>,
    path: &P,
    trash: bool,
    delete: bool,
    force: bool,
    unattended_mode: UnattendedMode,
    as_is: bool,
    in_place: Option<&mut in_place::InPlaceIndex>,
    relocating: Option<&HashSet<PathBuf>>,
) -> Result<RomImport<(HashSet<i64>, HashSet<i64>)>> {
    print_subheader(
        progress_bar,
        &format!(
            "Processing \"{}\"",
            path.as_ref().file_name().unwrap().to_string_lossy()
        ),
    );

    let mut transaction = begin_transaction(connection).await;
    let mut system_ids: HashSet<i64> = HashSet::new();
    let mut game_ids: HashSet<i64> = HashSet::new();

    // delete empty files immediately unless adopting in place
    let romfile = CommonRomfile::from_path(path)?;
    let size = romfile.get_size(&mut transaction, progress_bar).await?;
    if size == 0 {
        if in_place.is_some() {
            print_skip(progress_bar, "Empty file, skipping");
        } else {
            print_skip(progress_bar, "Empty file, deleting");
            romfile.delete(progress_bar, false).await?;
        }
        return Ok(RomImport::Done((system_ids, game_ids)));
    }

    // abort if the romfile is already in the database, not merely another
    // system's row stored at the same relative path
    if in_place.is_none()
        && !force
        && find_romfile_by_file(&mut transaction, system.map(|s| s.id), &romfile.path)
            .await?
            .is_some()
    {
        print_skip(progress_bar, "Already in database");
        return Ok(RomImport::Done((system_ids, game_ids)));
    }

    let mimetype = get_mimetype(&romfile.path).await?;
    let path_extension = romfile
        .path
        .extension()
        .unwrap_or(&OsString::new())
        .to_string_lossy()
        .to_lowercase();
    let extension = match mimetype {
        // A WUA's magic is at its end; it starts with a zstd block.
        _ if path_extension == WUA_EXTENSION => path_extension.clone(),
        Some(mimetype) => mimetype.extension().to_string(),
        None => path_extension.clone(),
    };

    if let Some(in_place_index) = in_place {
        let is_zip_content = mimetype
            .as_ref()
            .is_some_and(|m| m.extension() == ZIP_EXTENSION);
        let has_lowercase_zip_ext =
            romfile.path.extension().and_then(|ext| ext.to_str()) == Some(ZIP_EXTENSION);
        if !is_zip_content || !has_lowercase_zip_ext {
            print_skip(progress_bar, "Skipping non-ZIP file in --in-place mode");
            return Ok(RomImport::Done((system_ids, game_ids)));
        }
        let target_system = system.expect("--in-place requires a target arcade system");
        let (new_system_ids, new_game_ids) = in_place::import_archive_in_place(
            &mut transaction,
            progress_bar,
            target_system,
            in_place_index,
            romfile,
            force,
        )
        .await?;
        system_ids.extend(new_system_ids);
        game_ids.extend(new_game_ids);
        commit_transaction(transaction).await;
        return Ok(RomImport::Done((system_ids, game_ids)));
    }

    if ARCHIVE_EXTENSIONS.contains(&extension.as_str()) && !as_is {
        let (new_system_ids, new_game_ids) = import_archive(
            &mut transaction,
            progress_bar,
            system,
            header,
            &game_ids,
            romfile,
            &extension,
            trash,
            delete,
            unattended_mode,
        )
        .await?;
        system_ids.extend(new_system_ids);
        game_ids.extend(new_game_ids);
    } else if CHD_EXTENSION == extension && !as_is {
        if let Some(ids) = import_chd_with_options(
            &mut transaction,
            progress_bar,
            system,
            &game_ids,
            romfile,
            trash,
            delete,
            unattended_mode,
            relocating.is_some(),
        )
        .await?
        {
            system_ids.insert(ids[0]);
            game_ids.insert(ids[1]);
        };
    } else if CIA_EXTENSION == extension && !as_is {
        let (new_system_ids, new_game_ids) = import_cia(
            &mut transaction,
            progress_bar,
            system,
            &game_ids,
            romfile,
            trash,
            delete,
            unattended_mode,
        )
        .await?;
        system_ids.extend(new_system_ids);
        game_ids.extend(new_game_ids);
    } else if CSO_EXTENSION == extension && !as_is {
        if let Some(ids) = import_cso(
            &mut transaction,
            progress_bar,
            system,
            &game_ids,
            romfile,
            trash,
            delete,
            unattended_mode,
        )
        .await?
        {
            system_ids.insert(ids[0]);
            game_ids.insert(ids[1]);
        };
    } else if NSZ_EXTENSION == extension && !as_is {
        if let Some(ids) = import_nsz(
            &mut transaction,
            progress_bar,
            system,
            &game_ids,
            romfile,
            trash,
            delete,
            unattended_mode,
        )
        .await?
        {
            system_ids.insert(ids[0]);
            game_ids.insert(ids[1]);
        };
    } else if ORE_EXTENSION == extension && !as_is {
        let ore_romfile = romfile.as_ore()?;
        let ids = if ore_romfile.is_cd()? {
            import_ore_cd(
                &mut transaction,
                progress_bar,
                system,
                &game_ids,
                ore_romfile,
                trash,
                delete,
                unattended_mode,
            )
            .await?
        } else if ore_romfile.is_title()? {
            import_ore_title(
                &mut transaction,
                progress_bar,
                system,
                ore_romfile,
                unattended_mode,
            )
            .await?
        } else if ore_romfile.is_set()? {
            import_ore_set(
                &mut transaction,
                progress_bar,
                system,
                &game_ids,
                ore_romfile,
                unattended_mode,
            )
            .await?
        } else {
            import_disc(
                &mut transaction,
                progress_bar,
                system,
                &game_ids,
                ore_romfile,
                ORE_EXTENSION,
                trash,
                delete,
                unattended_mode,
            )
            .await?
        };
        if let Some(ids) = ids {
            system_ids.insert(ids[0]);
            game_ids.insert(ids[1]);
        };
    } else if RVZ_EXTENSION == extension && !as_is {
        if let Some(ids) = import_rvz(
            &mut transaction,
            progress_bar,
            system,
            &game_ids,
            romfile,
            trash,
            delete,
            unattended_mode,
        )
        .await?
        {
            system_ids.insert(ids[0]);
            game_ids.insert(ids[1]);
        };
    } else if let Some(psv_romfile) = ([PSV_EXTENSION, VCI_EXTENSION].contains(&extension.as_str())
        && !as_is)
        .then(|| romfile.clone().as_psv().ok())
        .flatten()
    {
        // a card's image behind a PSV or VCI header; a BlackFin dump, also
        // a .psv, is imported as it is
        if let Some(ids) = import_disc(
            &mut transaction,
            progress_bar,
            system,
            &game_ids,
            psv_romfile,
            &extension,
            trash,
            delete,
            unattended_mode,
        )
        .await?
        {
            system_ids.insert(ids[0]);
            game_ids.insert(ids[1]);
        };
    } else if WUX_EXTENSION == extension && !as_is {
        if let Some(ids) = import_disc(
            &mut transaction,
            progress_bar,
            system,
            &game_ids,
            romfile.as_wux()?,
            WUX_EXTENSION,
            trash,
            delete,
            unattended_mode,
        )
        .await?
        {
            system_ids.insert(ids[0]);
            game_ids.insert(ids[1]);
        };
    } else if let Some(wua_romfile) = (WUA_EXTENSION == extension && !as_is)
        .then(|| romfile.clone().as_wua().ok())
        .flatten()
    {
        // only a lossless WUA, which knows the disc it holds
        if let Some(ids) = import_disc(
            &mut transaction,
            progress_bar,
            system,
            &game_ids,
            wua_romfile,
            WUA_EXTENSION,
            trash,
            delete,
            unattended_mode,
        )
        .await?
        {
            system_ids.insert(ids[0]);
            game_ids.insert(ids[1]);
        };
    } else if ZSO_EXTENSION == extension && !as_is {
        if let Some(ids) = import_zso(
            &mut transaction,
            progress_bar,
            system,
            &game_ids,
            romfile,
            trash,
            delete,
            unattended_mode,
        )
        .await?
        {
            system_ids.insert(ids[0]);
            game_ids.insert(ids[1]);
        };
    } else if PUP_EXTENSION == extension
        && !as_is
        && let Some((new_system_ids, new_game_ids)) =
            ps3::import_pup(&mut transaction, progress_bar, system, &romfile).await?
    {
        system_ids.extend(new_system_ids);
        game_ids.extend(new_game_ids);
    } else {
        match import_other_beside(
            &mut transaction,
            progress_bar,
            system,
            header,
            &game_ids,
            romfile,
            trash,
            delete,
            unattended_mode,
            relocating,
        )
        .await?
        {
            RomImport::Done(Some(ids)) => {
                system_ids.insert(ids[0]);
                game_ids.insert(ids[1]);
            }
            RomImport::Done(None) => {}
            RomImport::PlaceTaken(path) => return Ok(RomImport::PlaceTaken(path)),
        }
    };

    commit_transaction(transaction).await;

    Ok(RomImport::Done((system_ids, game_ids)))
}

/// Import a NUS title's folder: an update or DLC as Nintendo's servers deliver
/// it. Its TMD, which names one title at one version, finds the game; the
/// other files are then matched within that game only, since a game and its
/// update can hold identical files. Files the game does not list, such as the
/// `title.cert` downloaders add, are left where they are.
async fn import_nus<P: AsRef<Path>>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    path: &P,
    unattended_mode: UnattendedMode,
) -> Result<Option<[i64; 2]>> {
    let mut transaction = begin_transaction(connection).await;
    let Some((system, game, hash_algorithm, tmd)) = find_title_game(
        &mut transaction,
        progress_bar,
        system,
        path.as_ref(),
        unattended_mode,
    )
    .await?
    else {
        commit_transaction(transaction).await;
        return Ok(None);
    };
    let files = match_title_files(
        &mut transaction,
        progress_bar,
        path.as_ref(),
        &game,
        &hash_algorithm,
        &tmd,
    )
    .await?;
    commit_transaction(transaction).await;
    import_folder_files(
        connection,
        progress_bar,
        path.as_ref(),
        &system,
        &game,
        files,
        false,
    )
    .await?;

    Ok(Some([system.id, game.id]))
}

/// Moves a NUS title's or a GDI set's matched `files` into `game`, then removes
/// their `folder` once empty; returns whether the game gained any. With
/// `keep_existing`, a file whose place another one has stays where it is.
async fn import_folder_files(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    folder: &Path,
    system: &System,
    game: &Game,
    files: Vec<(PathBuf, Rom)>,
    keep_existing: bool,
) -> Result<bool> {
    let mut gained = false;
    // each file's row committed the moment it lands: one transaction for them
    // all would roll the rows of files already moved back if a later one failed
    let moved: Result<()> = async {
        for (file_path, rom) in files {
            let mut transaction = begin_immediate_transaction(connection).await;
            let romfile = CommonRomfile::from_path(&file_path)?;
            let new_path = romfile
                .get_sorted_path(&mut transaction, system, game, &rom, &None, &None)
                .await?;
            // a set whose files bear each other's names would lose the ones replaced; a name
            // differing by case alone can be the file's own
            if keep_existing
                && !paths_refer_to_same_file(&file_path, &new_path)
                && is_any_taken(progress_bar, std::slice::from_ref(&new_path))
            {
                continue;
            }
            romfile.rename(progress_bar, &new_path, false).await?;
            create_or_update_romfile(
                &mut transaction,
                progress_bar,
                &new_path,
                &[&rom],
                Some(system.id),
            )
            .await?;
            commit_transaction(transaction).await;
            gained = true;
        }
        Ok(())
    }
    .await;
    if let Err(error) = moved {
        // the files moved before the failure are in: their game's completion
        // with them, which the caller only computes for an import that succeeds
        compute_system_completion(connection, progress_bar, system).await?;
        return Err(error);
    }
    if folder.read_dir()?.next().is_none() {
        remove_directory(progress_bar, &folder, false).await?;
    }

    Ok(gained)
}

/// The sole `.gdi` file directly inside `dir`, or none when a subdirectory, an archive or a
/// `.chd` sits beside it: such a folder holds more than a loose set, and its files are
/// imported one by one.
fn single_gdi_in_dir(dir: &Path) -> Option<PathBuf> {
    let mut gdi_path: Option<PathBuf> = None;
    for entry in std::fs::read_dir(dir).ok()?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            return None;
        }
        if !path.is_file() {
            continue;
        }
        if path
            .file_name()
            .and_then(OsStr::to_str)
            .is_some_and(is_gdi_name)
        {
            if gdi_path.is_some() {
                return None;
            }
            gdi_path = Some(path);
        } else if path.extension().and_then(OsStr::to_str).is_some_and(|ext| {
            ext.eq_ignore_ascii_case(CHD_EXTENSION)
                || ARCHIVE_EXTENSIONS
                    .iter()
                    .any(|archive| ext.eq_ignore_ascii_case(archive))
        }) {
            return None;
        }
    }
    gdi_path
}

async fn find_unimported_roms_by_hash(
    connection: &mut SqliteConnection,
    system: &Option<&System>,
    size: u64,
    hash: &str,
    hash_algorithm: &HashAlgorithm,
) -> Vec<Rom> {
    match (hash_algorithm, system) {
        (HashAlgorithm::Crc, Some(system)) => {
            find_roms_without_romfile_by_size_and_crc_and_system_id(
                connection, size, hash, system.id,
            )
            .await
        }
        (HashAlgorithm::Crc, None) => {
            find_roms_without_romfile_by_size_and_crc(connection, size, hash).await
        }
        (HashAlgorithm::Md5, Some(system)) => {
            find_roms_without_romfile_by_size_and_md5_and_system_id(
                connection, size, hash, system.id,
            )
            .await
        }
        (HashAlgorithm::Md5, None) => {
            find_roms_without_romfile_by_size_and_md5(connection, size, hash).await
        }
        (HashAlgorithm::Sha1, Some(system)) => {
            find_roms_without_romfile_by_size_and_sha1_and_system_id(
                connection, size, hash, system.id,
            )
            .await
        }
        (HashAlgorithm::Sha1, None) => {
            find_roms_without_romfile_by_size_and_sha1(connection, size, hash).await
        }
    }
}

async fn find_imported_roms_by_hash(
    connection: &mut SqliteConnection,
    system: &Option<&System>,
    size: u64,
    hash: &str,
    hash_algorithm: &HashAlgorithm,
) -> Vec<Rom> {
    let Ok(size_i64) = i64::try_from(size) else {
        return Vec::new();
    };
    let system_ids: Vec<i64> = match system {
        Some(system) => vec![system.id],
        None => find_systems(connection)
            .await
            .into_iter()
            .map(|system| system.id)
            .collect(),
    };
    let mut roms = Vec::new();
    for system_id in system_ids {
        let mut found = match hash_algorithm {
            HashAlgorithm::Crc => {
                find_roms_with_romfile_by_size_and_crc_and_system_id(
                    connection, size_i64, hash, system_id,
                )
                .await
            }
            HashAlgorithm::Md5 => {
                find_roms_with_romfile_by_size_and_md5_and_system_id(
                    connection, size_i64, hash, system_id,
                )
                .await
            }
            HashAlgorithm::Sha1 => {
                find_roms_with_romfile_by_size_and_sha1_and_system_id(
                    connection, size_i64, hash, system_id,
                )
                .await
            }
        };
        roms.append(&mut found);
    }
    roms
}

async fn find_all_roms_by_hash(
    connection: &mut SqliteConnection,
    system: &Option<&System>,
    size: u64,
    hash: &str,
    hash_algorithm: &HashAlgorithm,
) -> Vec<Rom> {
    let mut roms =
        find_unimported_roms_by_hash(connection, system, size, hash, hash_algorithm).await;
    roms.append(
        &mut find_imported_roms_by_hash(connection, system, size, hash, hash_algorithm).await,
    );
    roms
}

fn is_single_normal_component(name: &str) -> bool {
    let mut components = Path::new(name).components();
    matches!(components.next(), Some(Component::Normal(_)))
        && components.next().is_none()
        && !name.contains(['/', '\\'])
}

/// Imports the files of a loose GDI `folder` that are ROMs of `game`, of `gdi_system`; returns
/// whether it gained any, and the other files, to be imported one by one.
#[allow(clippy::too_many_arguments)]
async fn import_gdi(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    folder: &Path,
    gdi_path: &Path,
    gdi_system: &System,
    game: &Game,
    hash_algorithm: &HashAlgorithm,
    force: bool,
) -> Result<(bool, Vec<PathBuf>)> {
    let (files, others) = match_gdi_files(
        connection,
        progress_bar,
        system,
        folder,
        gdi_path,
        game,
        hash_algorithm,
        force,
    )
    .await?;
    let gained = import_folder_files(
        connection,
        progress_bar,
        folder,
        gdi_system,
        game,
        files,
        true,
    )
    .await?;

    Ok((gained, others))
}

/// What a loose GDI folder's sheet matched.
enum GdiSheetMatch {
    /// the game to import its files into, which may already have some, the sheet included
    Game(Box<(System, Game, HashAlgorithm)>),
    /// several games, none of them chosen: the folder is left as it is
    Skipped,
    /// no game, or its track names cannot be read: its files are imported one by one
    Unmatched,
}

async fn find_gdi_game(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    folder: &Path,
    gdi_path: &Path,
    unattended_mode: UnattendedMode,
) -> Result<GdiSheetMatch> {
    let gdi_romfile = CommonRomfile::from_path(&gdi_path)?;
    let folder_hint = folder.file_name().and_then(OsStr::to_str);
    let gdi_name = gdi_path.file_name().and_then(OsStr::to_str);

    for hash_algorithm in HashAlgorithm::iter() {
        let (hash, size) = gdi_romfile
            .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
            .await?;
        // imported ROMs too: a folder imported again matches its own game rather
        // than another one with the same sheet
        let gdi_candidates =
            find_all_roms_by_hash(connection, system, size, &hash, &hash_algorithm).await;
        if gdi_candidates.is_empty() {
            continue;
        }

        // read for a single candidate too: match_gdi_files fails on a sheet that cannot be
        // read, and by then its files can no longer be imported one by one
        let track_names = match parse_gdi_track_names(gdi_path) {
            Ok(track_names) => track_names,
            Err(error) => {
                print_warning(
                    progress_bar,
                    &format!("{error:#}, importing its files one by one"),
                );
                return Ok(GdiSheetMatch::Unmatched);
            }
        };
        let mut candidate_game_ids: HashSet<i64> =
            gdi_candidates.iter().map(|rom| rom.game_id).collect();
        if candidate_game_ids.len() > 1 {
            for track_name in &track_names {
                if !is_single_normal_component(track_name) {
                    print_warning(
                        progress_bar,
                        &format!(
                            "Invalid GDI track filename \"{track_name}\", importing its files one by one"
                        ),
                    );
                    return Ok(GdiSheetMatch::Unmatched);
                }
                let track_path = folder.join(track_name);
                if !track_path.is_file() {
                    continue;
                }
                let track_romfile = CommonRomfile::from_path(&track_path)?;
                let (track_hash, track_size) = track_romfile
                    .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
                    .await?;
                let track_game_ids: HashSet<i64> = find_all_roms_by_hash(
                    connection,
                    system,
                    track_size,
                    &track_hash,
                    &hash_algorithm,
                )
                .await
                .into_iter()
                .map(|rom| rom.game_id)
                .collect();
                let intersected: HashSet<i64> = candidate_game_ids
                    .intersection(&track_game_ids)
                    .copied()
                    .collect();
                if !intersected.is_empty() {
                    candidate_game_ids = intersected;
                }
                if candidate_game_ids.len() == 1 {
                    break;
                }
            }
        }
        if candidate_game_ids.len() == 1
            && let Some(&game_id) = candidate_game_ids.iter().next()
        {
            let game = find_game_by_id(connection, game_id).await;
            let resolved_system = find_system_by_id(connection, game.system_id).await;
            match gdi_candidates
                .iter()
                .find(|rom| rom.game_id == game_id && rom.romfile_id.is_none())
            {
                Some(gdi_rom) => {
                    print_success(progress_bar, &format!("Matches \"{}\"", gdi_rom.name))
                }
                None => print_skip(progress_bar, "Already imported"),
            }
            return Ok(GdiSheetMatch::Game(Box::new((
                resolved_system,
                game,
                hash_algorithm,
            ))));
        }

        if let Some(hint) = folder_hint {
            let mut hinted = Vec::new();
            for &game_id in &candidate_game_ids {
                let game = find_game_by_id(connection, game_id).await;
                if game.name == hint {
                    hinted.push(game);
                }
            }
            if hinted.len() == 1 {
                let game = hinted.remove(0);
                let resolved_system = find_system_by_id(connection, game.system_id).await;
                if gdi_candidates
                    .iter()
                    .any(|rom| rom.game_id == game.id && rom.romfile_id.is_none())
                {
                    print_success(progress_bar, &format!("Matches \"{}\"", game.name));
                } else {
                    print_skip(progress_bar, "Already imported");
                }
                return Ok(GdiSheetMatch::Game(Box::new((
                    resolved_system,
                    game,
                    hash_algorithm,
                ))));
            }
        }

        // only among the candidates left, which find_rom_by_size_and_hash would not
        // keep to
        let mut remaining: Vec<Rom> = gdi_candidates
            .into_iter()
            .filter(|rom| rom.romfile_id.is_none() && candidate_game_ids.contains(&rom.game_id))
            .collect();
        if remaining.is_empty() {
            // the tracks present are the same in all of these games, so a file that two of
            // them lack could be either's: only a single incomplete game can take any. When
            // all are complete, any of them will do to tell the files they have from the others
            let mut incomplete = Vec::new();
            for &game_id in &candidate_game_ids {
                if find_roms_by_game_id_no_parents(connection, game_id)
                    .await
                    .iter()
                    .any(|rom| rom.romfile_id.is_none())
                {
                    incomplete.push(game_id);
                }
            }
            let game_id = match (incomplete.as_slice(), candidate_game_ids.iter().min()) {
                (&[game_id], _) | ([], Some(&game_id)) => game_id,
                _ => {
                    print_warning(progress_bar, "Multiple matches, skipping");
                    return Ok(GdiSheetMatch::Skipped);
                }
            };
            let game = find_game_by_id(connection, game_id).await;
            let resolved_system = find_system_by_id(connection, game.system_id).await;
            print_skip(progress_bar, "Already imported");
            return Ok(GdiSheetMatch::Game(Box::new((
                resolved_system,
                game,
                hash_algorithm,
            ))));
        }
        if unattended_mode == UnattendedMode::Skip {
            print_warning(progress_bar, "Multiple matches, skipping");
            return Ok(GdiSheetMatch::Skipped);
        }
        if unattended_mode == UnattendedMode::First {
            if let Some(hint) = folder_hint.or(gdi_name) {
                let hint_lower = hint.to_lowercase();
                let mut games = Vec::with_capacity(remaining.len());
                for rom in remaining {
                    let game = find_game_by_id(connection, rom.game_id).await;
                    games.push((rom, game));
                }
                games.sort_by(|a, b| {
                    let a_sim = jaro_winkler(&hint_lower, &a.1.name.to_lowercase());
                    let b_sim = jaro_winkler(&hint_lower, &b.1.name.to_lowercase());
                    b_sim
                        .partial_cmp(&a_sim)
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                let (rom, game) = games.remove(0);
                let resolved_system = find_system_by_id(connection, game.system_id).await;
                print_success(progress_bar, &format!("Matches \"{}\"", rom.name));
                return Ok(GdiSheetMatch::Game(Box::new((
                    resolved_system,
                    game,
                    hash_algorithm,
                ))));
            }
            print_warning(progress_bar, "Multiple matches, skipping");
            return Ok(GdiSheetMatch::Skipped);
        }
        let mut roms_games_systems = Vec::with_capacity(remaining.len());
        for rom in remaining.drain(..) {
            let game = find_game_by_id(connection, rom.game_id).await;
            let resolved_system = find_system_by_id(connection, game.system_id).await;
            roms_games_systems.push((rom, game, resolved_system));
        }
        if let Some((_, game, resolved_system)) =
            prompt_for_roms(&mut roms_games_systems, |(rom, game, system)| {
                format!("{} ({}) [{}]", rom.name, game.name, system.name)
            })?
        {
            return Ok(GdiSheetMatch::Game(Box::new((
                resolved_system,
                game,
                hash_algorithm,
            ))));
        }
        print_skip(progress_bar, "No ROM selected, skipping");
        return Ok(GdiSheetMatch::Skipped);
    }

    print_info(progress_bar, "No match, importing its files one by one");
    Ok(GdiSheetMatch::Unmatched)
}

/// The files of a loose GDI `folder` that are ROMs of `game` without a romfile yet,
/// each with its ROM, and those to import one by one. A file already in the database, this
/// game's or another's, is in neither unless `force` is set, and is not read. When the game
/// already has the sheet, the other files of the ROMs it has are in neither too: one by one, a
/// track that several games share would go to another of them.
#[allow(clippy::too_many_arguments)]
async fn match_gdi_files(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    folder: &Path,
    gdi_path: &Path,
    game: &Game,
    hash_algorithm: &HashAlgorithm,
    force: bool,
) -> Result<(Vec<(PathBuf, Rom)>, Vec<PathBuf>)> {
    let (mut roms, present): (Vec<Rom>, Vec<Rom>) =
        find_roms_by_game_id_no_parents(connection, game.id)
            .await
            .into_iter()
            .partition(|rom| rom.romfile_id.is_none());
    let track_names = parse_gdi_track_names(gdi_path)?;
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file())
        .collect();
    paths.sort();

    let mut ordered: Vec<PathBuf> = Vec::with_capacity(paths.len());
    if let Some(pos) = paths.iter().position(|p| p == gdi_path) {
        ordered.push(paths.remove(pos));
    }
    for track_name in &track_names {
        if let Some(pos) = paths.iter().position(|p| {
            p.file_name()
                .and_then(OsStr::to_str)
                .is_some_and(|name| name.eq_ignore_ascii_case(track_name))
        }) {
            ordered.push(paths.remove(pos));
        }
    }
    ordered.extend(paths);

    fn rom_hash<'a>(rom: &'a Rom, hash_algorithm: &HashAlgorithm) -> Option<&'a str> {
        match hash_algorithm {
            HashAlgorithm::Crc => rom.crc.as_deref(),
            HashAlgorithm::Md5 => rom.md5.as_deref(),
            HashAlgorithm::Sha1 => rom.sha1.as_deref(),
        }
    }

    let print_processing = |file_path: &Path| {
        print_action(
            progress_bar,
            &format!(
                "Processing \"{}\"",
                file_path.file_name().unwrap_or_default().to_string_lossy()
            ),
        );
    };
    let mut matched: Vec<(PathBuf, Rom)> = Vec::new();
    let mut others = Vec::new();
    // asked of the game, not of the sheet's file, which is not read when the database has it
    let sheet_present = present.iter().any(|rom| is_gdi_name(&rom.name));
    for file_path in ordered {
        let file_name = file_path.file_name().and_then(OsStr::to_str);
        let romfile = CommonRomfile::from_path(&file_path)?;
        if !force
            && find_romfile_by_file(connection, system.map(|s| s.id), &romfile.path)
                .await?
                .is_some()
        {
            // skipped here: one by one, an empty file is deleted before it is looked up
            print_processing(&file_path);
            print_skip(progress_bar, "Already in database");
            continue;
        }
        let (hash, size) = romfile
            .get_hash_and_size(connection, progress_bar, 1, 1, hash_algorithm)
            .await?;
        let is_rom = |rom: &Rom| {
            rom.size as u64 == size
                && rom_hash(rom, hash_algorithm).is_some_and(|h| h.eq_ignore_ascii_case(&hash))
        };
        let matches: Vec<usize> = (0..roms.len()).filter(|&i| is_rom(&roms[i])).collect();
        let index = file_name
            .and_then(|name| matches.iter().copied().find(|&i| name == roms[i].name))
            .or_else(|| {
                file_name.and_then(|name| {
                    matches
                        .iter()
                        .copied()
                        .find(|&i| name.eq_ignore_ascii_case(&roms[i].name))
                })
            })
            .or_else(|| matches.first().copied());
        let Some(index) = index else {
            let mut taken = present.iter().chain(matched.iter().map(|(_, rom)| rom));
            // the others print their own heading when imported one by one
            if !(sheet_present && taken.any(is_rom)) {
                others.push(file_path);
            }
            continue;
        };
        let rom = roms.remove(index);
        print_processing(&file_path);
        print_success(progress_bar, &format!("Matches \"{}\"", rom.name));
        matched.push((file_path, rom));
    }
    Ok((matched, others))
}

/// The game a NUS title's `folder` is, found by its TMD, which names one
/// title at one version, with the hash it matched by and the TMD parsed;
/// `None` when it matches none, or was already imported. Its ticket, when no
/// DAT lists it, is kept either way.
async fn find_title_game(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    folder: &Path,
    unattended_mode: UnattendedMode,
) -> Result<Option<(System, Game, HashAlgorithm, Option<wux_rs::Tmd>)>> {
    let Some(tmd_path) = wux_rs::tmd_path(folder) else {
        print_warning(progress_bar, "No TMD, not a NUS title");
        return Ok(None);
    };
    let tmd_romfile = CommonRomfile::from_path(&tmd_path)?;
    // read now, as its file may be moved before the others are matched
    let tmd = std::fs::read(&tmd_path)
        .ok()
        .and_then(|bytes| wux_rs::parse_tmd(&bytes).ok());
    for hash_algorithm in HashAlgorithm::iter() {
        let (hash, size) = tmd_romfile
            .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
            .await?;
        let match_result = find_rom_by_size_and_hash(
            connection,
            progress_bar,
            size,
            &hash,
            system,
            &HashSet::new(),
            &[],
            &[],
            None,
            &hash_algorithm,
            unattended_mode,
        )
        .await?;
        match match_result.state {
            MatchState::Valid => {
                keep_unlisted_ticket(connection, progress_bar, folder, &tmd).await?;
                return Ok(Some((
                    match_result.system.unwrap(),
                    match_result.game.unwrap(),
                    hash_algorithm,
                    tmd,
                )));
            }
            MatchState::Duplicate => {
                print_skip(progress_bar, "Already imported");
                // a ticket the title was imported without may come later
                keep_unlisted_ticket(connection, progress_bar, folder, &tmd).await?;
                return Ok(None);
            }
            MatchState::Skipped => break,
            MatchState::Invalid => {}
        }
    }
    print_warning(progress_bar, "No match");
    Ok(None)
}

/// The files of a NUS title's `folder` that are ROMs of `game` without a
/// romfile yet, each with its ROM, matched by `hash_algorithm` within that
/// game only, since a game and its update can hold identical files.
async fn match_title_files(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    folder: &Path,
    game: &Game,
    hash_algorithm: &HashAlgorithm,
    tmd: &Option<wux_rs::Tmd>,
) -> Result<Vec<(PathBuf, Rom)>> {
    let mut roms: Vec<Rom> = find_roms_by_game_id_no_parents(connection, game.id)
        .await
        .into_iter()
        .filter(|rom| rom.romfile_id.is_none())
        .collect();
    let mut paths: Vec<PathBuf> = std::fs::read_dir(folder)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file())
        .collect();
    paths.sort();
    let mut matched = vec![];
    for file_path in paths {
        // a name that is not valid UTF-8 cannot match a DAT name, and the
        // hash still matches without it: the lossy form is for messages only
        let file_name = file_path.file_name().unwrap().to_string_lossy();
        print_action(progress_bar, &format!("Processing \"{}\"", file_name));
        let romfile = CommonRomfile::from_path(&file_path)?;
        let (hash, size) = romfile
            .get_hash_and_size(connection, progress_bar, 1, 1, hash_algorithm)
            .await?;
        let rom_hash = |rom: &Rom| match hash_algorithm {
            HashAlgorithm::Crc => rom.crc.clone(),
            HashAlgorithm::Md5 => rom.md5.clone(),
            HashAlgorithm::Sha1 => rom.sha1.clone(),
        };
        let matches: Vec<usize> = (0..roms.len())
            .filter(|&i| {
                roms[i].size as u64 == size
                    && rom_hash(&roms[i]).is_some_and(|h| h.eq_ignore_ascii_case(&hash))
            })
            .collect();
        // identical files in one title: take the one named alike
        let index = matches
            .iter()
            .copied()
            .find(|&i| file_name.trim_end_matches(".app") == roms[i].name)
            .or_else(|| matches.first().copied());
        let Some(index) = index else {
            // No-Intro sometimes leaves a hashed content's H3 file out
            let rebuilt = file_name
                .to_lowercase()
                .strip_suffix(".h3")
                .and_then(|id| u32::from_str_radix(id, 16).ok())
                .is_some_and(|id| {
                    tmd.iter()
                        .flat_map(|tmd| &tmd.contents)
                        .any(|content| content.id == id && content.is_hashed())
                });
            match rebuilt {
                true => print_skip(
                    progress_bar,
                    &format!(
                        "\"{}\" is not in the DAT, exporting the title rebuilds it",
                        file_name
                    ),
                ),
                false => print_warning(progress_bar, &format!("No match for \"{}\"", file_name)),
            }
            continue;
        };
        let rom = roms.remove(index);
        print_success(progress_bar, &format!("Matches \"{}\"", rom.name));
        matched.push((file_path, rom));
    }
    Ok(matched)
}

/// Import a Wii U title's ORE, matched by the NUS folder it holds as that
/// folder is: its TMD finds the game, its other files are matched within it,
/// and every ROM matched then points to the ORE, renamed after the game.
async fn import_ore_title(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    ore_romfile: OreRomfile,
    unattended_mode: UnattendedMode,
) -> Result<Option<[i64; 2]>> {
    let tmp_directory = create_tmp_directory(connection).await?;
    let folder = tmp_directory.path().join("title");
    ore_romfile.extract_files(progress_bar, &folder).await?;
    let Some((system, game, hash_algorithm, tmd)) =
        find_title_game(connection, progress_bar, system, &folder, unattended_mode).await?
    else {
        return Ok(None);
    };
    let matched = match_title_files(
        connection,
        progress_bar,
        &folder,
        &game,
        &hash_algorithm,
        &tmd,
    )
    .await?;
    let roms: Vec<&Rom> = matched.iter().map(|(_, rom)| rom).collect();
    let system_directory = get_system_directory(connection, &system).await?;
    let new_ore_path = system_directory.join(format!("{}.{}", game.name, ORE_EXTENSION));
    if is_taken(progress_bar, &ore_romfile.romfile, &new_ore_path) {
        return Ok(None);
    }
    ore_romfile
        .romfile
        .rename(progress_bar, &new_ore_path, false)
        .await?;
    create_or_update_romfile(
        connection,
        progress_bar,
        &new_ore_path,
        &roms,
        Some(system.id),
    )
    .await?;
    Ok(Some([system.id, game.id]))
}

/// Import a set's ORE, a game's several ROMs in one: each file it holds
/// matched as an archive's is, and the ORE, once it holds a whole game and
/// that game only, moved under the game's name; anything less is left where
/// it is.
async fn import_ore_set(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    ore_romfile: OreRomfile,
    unattended_mode: UnattendedMode,
) -> Result<Option<[i64; 2]>> {
    let tmp_directory = create_tmp_directory(connection).await?;
    let folder = tmp_directory.path().join("set");
    ore_romfile.extract_files(progress_bar, &folder).await?;
    let mut files: Vec<PathBuf> = std::fs::read_dir(&folder)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<std::io::Result<_>>()?;
    files.sort();
    let ore_name = ore_romfile
        .romfile
        .path
        .file_stem()
        .unwrap()
        .to_string_lossy();
    let mut matched: Vec<(Rom, Game, System)> = Vec::new();
    for file in &files {
        let romfile = CommonRomfile::from_path(file)?;
        let rom_name = file.file_name().and_then(|name| name.to_str());
        let mut found = None;
        for hash_algorithm in HashAlgorithm::iter() {
            let (hash, size) = romfile
                .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
                .await?;
            let claimed: Vec<i64> = matched.iter().map(|(rom, ..)| rom.id).collect();
            let match_result = find_rom_by_size_and_hash(
                connection,
                progress_bar,
                size,
                &hash,
                system,
                game_ids,
                &claimed,
                &[&ore_name],
                rom_name,
                &hash_algorithm,
                unattended_mode,
            )
            .await?;
            match match_result.state {
                MatchState::Valid => {
                    found = Some((
                        match_result.rom.unwrap(),
                        match_result.game.unwrap(),
                        match_result.system.unwrap(),
                    ));
                    break;
                }
                MatchState::Invalid => continue,
                MatchState::Duplicate | MatchState::Skipped => break,
            }
        }
        let Some(found) = found else {
            print_skip(
                progress_bar,
                &format!(
                    "\"{}\" holds a file no game wants, leaving it",
                    ore_romfile.romfile
                ),
            );
            return Ok(None);
        };
        matched.push(found);
    }
    let (_, game, system) = &matched[0];
    let whole = matched.iter().all(|(_, other, _)| other.id == game.id)
        && find_roms_by_game_id_no_parents(connection, game.id)
            .await
            .len()
            == matched.len();
    if !whole {
        print_skip(
            progress_bar,
            &format!(
                "\"{}\" holds other than one whole game, leaving it",
                ore_romfile.romfile
            ),
        );
        return Ok(None);
    }
    let system_directory = get_system_directory(connection, system).await?;
    let new_ore_path = system_directory.join(format!("{}.{}", game.name, ORE_EXTENSION));
    if is_taken(progress_bar, &ore_romfile.romfile, &new_ore_path) {
        return Ok(None);
    }
    ore_romfile
        .romfile
        .rename(progress_bar, &new_ore_path, false)
        .await?;
    let roms: Vec<&Rom> = matched.iter().map(|(rom, ..)| rom).collect();
    create_or_update_romfile(
        connection,
        progress_bar,
        &new_ore_path,
        &roms,
        Some(system.id),
    )
    .await?;
    Ok(Some([system.id, game.id]))
}

/// Keep, in the store of tickets, the ticket the NUS folder at `path` holds
/// for its title when no DAT lists it. Nintendo's servers deliver none for
/// DLC, so No-Intro lists none, and the one a downloader made is the only one
/// there is. A ticket a DAT lists is imported with its title instead.
async fn keep_unlisted_ticket(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    path: &Path,
    tmd: &Option<wux_rs::Tmd>,
) -> Result<()> {
    let (Some(ticket_path), Some(tmd)) = (wux_rs::ticket_path(path), tmd) else {
        return Ok(());
    };
    let for_title = std::fs::read(&ticket_path)
        .ok()
        .and_then(|bytes| wux_rs::ticket_title_id(&bytes).ok())
        == Some(tmd.title_id);
    if !for_title {
        return Ok(());
    }
    let (sha1, size) = CommonRomfile::from_path(&ticket_path)?
        .get_hash_and_size(connection, progress_bar, 1, 1, &HashAlgorithm::Sha1)
        .await?;
    if !find_roms_without_romfile_by_size_and_sha1(connection, size, &sha1)
        .await
        .is_empty()
        || count_roms_with_romfile_by_size_and_sha1(connection, size, &sha1).await > 0
    {
        return Ok(());
    }
    store_ticket(connection, progress_bar, &ticket_path, tmd.title_id).await
}

async fn import_jbfolder<P: AsRef<Path>>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    path: &P,
    unattended_mode: UnattendedMode,
) -> Result<i64> {
    let sfb_romfile_path = path.as_ref().join(PS3_DISC_SFB);

    // abort if the romfile is already in the database
    if find_romfile_by_file(connection, Some(system.id), &sfb_romfile_path)
        .await?
        .is_some()
    {
        print_skip(progress_bar, "Already in database");
        return Ok(system.id);
    }

    let mut transaction = begin_transaction(connection).await;

    // find the correct game
    let original_romfile = CommonRomfile::from_path(&sfb_romfile_path)?;
    let (md5, size) = original_romfile
        .get_hash_and_size(&mut transaction, progress_bar, 1, 1, &HashAlgorithm::Md5)
        .await?;
    let sfb_match_result = find_sfb_rom_by_md5(
        &mut transaction,
        progress_bar,
        system,
        size,
        &md5,
        unattended_mode,
    )
    .await?;
    match sfb_match_result.state {
        MatchState::Valid => {
            let system_directory = get_system_directory(&mut transaction, system).await?;

            let game = sfb_match_result.game.unwrap();
            let sfb_rom = sfb_match_result.rom.unwrap();

            let walker = WalkDir::new(path.as_ref()).into_iter();
            for entry in walker.filter_map(|e| e.ok()) {
                if entry.path().is_file() {
                    print_action(
                        progress_bar,
                        &format!("Processing \"{}\"", entry.path().display()),
                    );
                    // force MD5 as IRD files only provide those
                    let original_romfile = CommonRomfile::from_path(&entry.path())?;
                    let (md5, size) = original_romfile
                        .get_hash_and_size(
                            &mut transaction,
                            progress_bar,
                            1,
                            1,
                            &HashAlgorithm::Md5,
                        )
                        .await?;

                    let rom: Option<&Rom>;
                    let mut roms = find_roms_without_romfile_by_size_and_md5_and_parent_id(
                        &mut transaction,
                        size,
                        &md5,
                        sfb_rom.parent_id.unwrap(),
                    )
                    .await;

                    // abort if no match
                    if roms.is_empty() {
                        if count_roms_with_romfile_by_size_and_md5_and_parent_id(
                            &mut transaction,
                            size,
                            &md5,
                            sfb_rom.parent_id.unwrap(),
                        )
                        .await
                            > 0
                        {
                            print_skip(progress_bar, "Already imported");
                        } else {
                            print_warning(progress_bar, "No match");
                        }
                        continue;
                    }

                    // select the first rom if there is only one
                    if roms.len() == 1 {
                        rom = roms.first();
                        print_success(
                            progress_bar,
                            &format!("Matches \"{}\"", rom.as_ref().unwrap().name),
                        );
                    // select the first rom that matches the file name if there multiple matches;
                    // the name is only a hint: a lossy form matches nothing extra,
                    // the hash matched already
                    } else if let Some(rom_index) = roms
                        .iter()
                        .position(|rom| entry.path().to_string_lossy().ends_with(&rom.name))
                    {
                        rom = roms.get(rom_index);
                        print_success(
                            progress_bar,
                            &format!("Matches \"{}\"", rom.as_ref().unwrap().name),
                        );
                    // Either unattended mode takes the closest name rather than
                    // asking: nobody is there to answer, and inside a jukebox
                    // folder the file name is the only thing to go on.
                    } else if unattended_mode != UnattendedMode::None {
                        // order roms by similarity to the file name, the closest first;
                        // the lossy form is a hint only, the hash matched already
                        let file_name = entry
                            .path()
                            .file_name()
                            .unwrap()
                            .to_string_lossy()
                            .to_lowercase();
                        roms.sort_by(|a, b| {
                            let a_similarity = jaro_winkler(&file_name, &a.name.to_lowercase());
                            let b_similarity = jaro_winkler(&file_name, &b.name.to_lowercase());
                            b_similarity.partial_cmp(&a_similarity).unwrap()
                        });
                        rom = roms.first();
                    } else {
                        rom = prompt_for_rom(&roms, None)?;
                    }

                    if let Some(rom) = rom {
                        // abort if rom already has a file
                        if let Some(romfile_id) = rom.romfile_id {
                            let romfile = find_romfile_by_id(&mut transaction, romfile_id).await;
                            print_skip(progress_bar, &format!("Duplicate of \"{}\"", romfile.path));
                            continue;
                        }

                        // the system update, kept once for every JB folder listing it
                        if rom.name == ird_rs::UPDATE_PATH {
                            ps3::place_update(
                                &mut transaction,
                                progress_bar,
                                system,
                                entry.path(),
                                size,
                                &md5,
                            )
                            .await?;
                            continue;
                        }

                        // put JB files in subdirectories
                        let new_path = system_directory.join(&game.name).join(&rom.name);

                        // move file if needed
                        rename_file(progress_bar, &entry.path(), &new_path, false).await?;

                        // persist in database
                        create_or_update_romfile(
                            &mut transaction,
                            progress_bar,
                            &new_path,
                            &[rom],
                            Some(system.id),
                        )
                        .await?;

                        // remove directories if empty
                        let mut directory = entry.path().parent().unwrap();
                        while directory.read_dir().unwrap().next().is_none() {
                            remove_directory(progress_bar, &directory, false).await?;
                            if directory == entry.path() {
                                break;
                            }
                            directory = directory.parent().unwrap();
                        }
                    }
                }
            }
        }
        _ => {
            print_warning(progress_bar, "No match");
            // TODO: implement sensible trashing or deleting
        }
    }

    commit_transaction(transaction).await;

    Ok(system.id)
}

#[allow(clippy::too_many_arguments)]
async fn import_archive(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    header: &Option<Header>,
    game_ids: &HashSet<i64>,
    romfile: CommonRomfile,
    romfile_extension: &str,
    trash: bool,
    delete: bool,
    unattended_mode: UnattendedMode,
) -> Result<(HashSet<i64>, HashSet<i64>)> {
    let tmp_directory = create_tmp_directory(connection).await?;
    let hash_algorithms = HashAlgorithm::iter().collect::<Vec<HashAlgorithm>>();

    let archive_romfiles = romfile.as_archive(progress_bar, None).await?;
    let romfiles_count = archive_romfiles.len();

    let mut roms_games_systems_archive_romfiles: Vec<(Rom, Game, System, archive::ArchiveRomfile)> =
        vec![];
    let mut new_system_ids: HashSet<i64> = HashSet::new();
    let mut new_game_ids: HashSet<i64> = HashSet::new();
    let mut duplicate_match_result: Option<MatchResult> = None;
    let mut saw_skipped = false;

    for archive_romfile in archive_romfiles {
        print_action(
            progress_bar,
            &format!(
                "Processing \"{} ({})\"",
                archive_romfile.path,
                archive_romfile
                    .romfile
                    .path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
            ),
        );

        let mut invalid_match_results: Vec<MatchResult> = vec![];
        for hash_algorithm in &hash_algorithms {
            let (hash, size) = match header {
                Some(header) => {
                    let romfile = archive_romfile
                        .to_common(progress_bar, &tmp_directory.path())
                        .await?;
                    let (hash, size) = romfile
                        .get_headered_hash_and_size(
                            connection,
                            progress_bar,
                            header,
                            1,
                            1,
                            hash_algorithm,
                        )
                        .await?;
                    romfile.delete(progress_bar, true).await?;
                    (hash, size)
                }
                None => {
                    archive_romfile
                        .get_hash_and_size(connection, progress_bar, 1, 1, hash_algorithm)
                        .await?
                }
            };

            // the archive's own name is only a hint, and only when it is
            // valid UTF-8; the hash still matches without it
            let mut game_names: Vec<&str> = vec![];
            if let Some(name) = archive_romfile
                .romfile
                .path
                .file_stem()
                .and_then(|name| name.to_str())
            {
                game_names.push(name);
            }

            let rom_path = Path::new(&archive_romfile.path);
            if let Some(path) = rom_path.parent()
                && let Some(game_name) = path.file_name().and_then(OsStr::to_str)
                && !game_name.is_empty()
            {
                game_names.push(game_name);
            }
            let rom_name = rom_path.file_name().unwrap().to_str();

            let match_result = find_rom_by_size_and_hash(
                connection,
                progress_bar,
                size,
                &hash,
                system,
                game_ids,
                &roms_games_systems_archive_romfiles
                    .iter()
                    .map(|(rom, ..)| rom.id)
                    .collect::<Vec<i64>>(),
                game_names.as_slice(),
                rom_name,
                hash_algorithm,
                unattended_mode,
            )
            .await?;
            match match_result.state {
                MatchState::Valid => {
                    let system = match_result.system.unwrap();
                    let game = match_result.game.unwrap();
                    let rom = match_result.rom.unwrap();
                    new_system_ids.insert(system.id);
                    new_game_ids.insert(game.id);
                    roms_games_systems_archive_romfiles.push((rom, game, system, archive_romfile));
                    break;
                }
                MatchState::Duplicate => {
                    duplicate_match_result.get_or_insert(match_result);
                    break;
                }
                MatchState::Invalid => {
                    invalid_match_results.push(match_result);
                }
                // the user or the unattended mode already chose to leave the file be
                MatchState::Skipped => {
                    invalid_match_results.clear();
                    saw_skipped = true;
                    break;
                }
            }
        }
        if invalid_match_results.len() == hash_algorithms.len() && romfiles_count == 1 {
            trash_or_delete_romfile(
                connection,
                progress_bar,
                &romfile,
                trash,
                delete,
                invalid_match_results.first().unwrap(),
            )
            .await?;
        }
    }

    // an archive with a duplicate may also hold the only copy of a file the library lacks, as
    // one that was skipped may be: it goes only when neither is in it
    if roms_games_systems_archive_romfiles.is_empty()
        && !saw_skipped
        && let Some(match_result) = &duplicate_match_result
    {
        trash_or_delete_romfile(
            connection,
            progress_bar,
            &romfile,
            trash,
            delete,
            match_result,
        )
        .await?;
    }

    // archive contains a single full game with no invalid file
    if roms_games_systems_archive_romfiles.len() == romfiles_count && new_game_ids.len() == 1 {
        let rom_ids: HashSet<i64> =
            find_roms_by_game_id_no_parents(connection, *new_game_ids.iter().last().unwrap())
                .await
                .into_par_iter()
                .map(|rom| rom.id)
                .collect();
        if rom_ids
            .difference(
                &roms_games_systems_archive_romfiles
                    .par_iter()
                    .map(|(rom, _, _, _)| rom.id)
                    .collect(),
            )
            .count()
            == 0
        {
            let game = &roms_games_systems_archive_romfiles.first().unwrap().1;
            let system = &roms_games_systems_archive_romfiles.first().unwrap().2;
            let system_directory = get_system_directory(connection, system).await?;

            for (rom, _game, _system, archive_romfile) in &roms_games_systems_archive_romfiles {
                if archive_romfile.path != rom.name {
                    archive_romfile.rename_file(progress_bar, &rom.name).await?;
                }
            }

            let new_path = match roms_games_systems_archive_romfiles.len() {
                1 => {
                    let rom = &roms_games_systems_archive_romfiles.first().unwrap().0;
                    let rom_extension = Path::new(&rom.name)
                        .extension()
                        .unwrap_or(&OsString::new())
                        .to_str()
                        .unwrap()
                        .to_lowercase();
                    if system.arcade || PS3_EXTENSIONS.contains(&rom_extension.as_str()) {
                        system_directory.join(format!("{}.{}", game.name, romfile_extension))
                    } else {
                        system_directory
                            .join(&rom.name)
                            .with_extension(romfile_extension)
                    }
                }
                _ => system_directory.join(format!("{}.{}", game.name, romfile_extension)),
            };

            // move file
            romfile.rename(progress_bar, &new_path, false).await?;

            // persist in database
            create_or_update_romfile(
                connection,
                progress_bar,
                &new_path,
                &roms_games_systems_archive_romfiles
                    .iter()
                    .map(|(rom, _, _, _)| rom)
                    .collect::<Vec<&Rom>>(),
                Some(system.id),
            )
            .await?;

            return Ok((new_system_ids, new_game_ids));
        }
    }

    // all other cases
    let matched_count = roms_games_systems_archive_romfiles.len();
    let mut extracted_count = 0;
    for (rom, game, system, archive_romfile) in roms_games_systems_archive_romfiles {
        let original_romfile = archive_romfile
            .to_common(progress_bar, &tmp_directory.path())
            .await?;

        let system_directory = get_system_directory(connection, &system).await?;
        let is_gdi = is_gdi_game(connection, std::slice::from_ref(&rom)).await;

        // put arcade roms and JB folders in subdirectories, and a GDI game's files where
        // sorting puts them, in its folder: names like track01.bin repeat across games
        let new_path = if system.arcade || (game.jbfolder && rom.parent_id.is_some()) {
            let game = find_game_by_id(connection, rom.game_id).await;
            system_directory.join(game.name).join(&rom.name)
        } else if is_gdi {
            original_romfile
                .get_sorted_path(connection, &system, &game, &rom, &None, &None)
                .await?
        } else {
            system_directory.join(&rom.name)
        };

        // as in import_other, a GDI set's file does not replace the one that has its place; one
        // with the same bytes is the game's
        if is_gdi && new_path.exists() {
            if !has_same_bytes(connection, progress_bar, &original_romfile, &new_path).await? {
                warn_taken(progress_bar, &new_path);
                continue;
            }
        } else {
            // move file
            copy_file(progress_bar, &original_romfile.path, &new_path, false).await?;
            extracted_count += 1;
        }

        // persist in database
        create_or_update_romfile(
            connection,
            progress_bar,
            &new_path,
            &[&rom],
            Some(system.id),
        )
        .await?;
    }

    // the archive itself stays in the source directory, say so
    if matched_count > 0 {
        print_info(
            progress_bar,
            &format!(
                "Extracted {} of {} file(s), left \"{}\" in place",
                extracted_count,
                romfiles_count,
                romfile
                    .path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
            ),
        );
    }

    Ok((new_system_ids, new_game_ids))
}

async fn has_same_bytes(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile: &CommonRomfile,
    path: &Path,
) -> Result<bool> {
    if !path.is_file() {
        return Ok(false);
    }
    let algorithm = HashAlgorithm::Sha1;
    let hash_and_size = romfile
        .get_hash_and_size(connection, progress_bar, 1, 1, &algorithm)
        .await?;
    let other_hash_and_size = CommonRomfile::from_path(&path)?
        .get_hash_and_size(connection, progress_bar, 1, 1, &algorithm)
        .await?;
    Ok(hash_and_size == other_hash_and_size)
}

fn chd_destination_path(
    system_directory: &Path,
    system: &System,
    game: &Game,
    rom: &Rom,
) -> PathBuf {
    let base_directory = if system.arcade {
        system_directory.join(&game.name)
    } else {
        system_directory.to_path_buf()
    };
    base_directory.join(Path::new(&rom.name).with_extension(CHD_EXTENSION))
}

/// Whether a MAME `<disk>` has a CHD's SHA-1.
enum DiskChdCandidate {
    None,
    /// A disk without a file has it
    Unclaimed,
    /// Only disks with a file have it
    Imported,
}

/// `chd_sha1` must be in lower case.
async fn find_disks_without_romfile(
    connection: &mut SqliteConnection,
    system: &Option<&System>,
    chd_sha1: &str,
) -> Vec<Rom> {
    let mut roms = match system {
        Some(system) => {
            find_roms_without_romfile_by_size_and_sha1_and_system_id(
                connection, 0, chd_sha1, system.id,
            )
            .await
        }
        None => find_roms_without_romfile_by_size_and_sha1(connection, 0, chd_sha1).await,
    };
    roms.retain(|rom| rom.disk);
    roms
}

async fn find_disk_chd_candidate(
    connection: &mut SqliteConnection,
    system: &Option<&System>,
    chd_sha1: &str,
) -> DiskChdCandidate {
    if chd_sha1.is_empty() {
        return DiskChdCandidate::None;
    }
    let chd_sha1 = chd_sha1.to_lowercase();
    if !find_disks_without_romfile(connection, system, &chd_sha1)
        .await
        .is_empty()
    {
        return DiskChdCandidate::Unclaimed;
    }
    let claimed = match system {
        Some(system) => {
            find_roms_with_romfile_by_size_and_sha1_and_system_id(
                connection, 0, &chd_sha1, system.id,
            )
            .await
        }
        None => find_roms_with_romfile_by_sha1(connection, &chd_sha1).await,
    };
    if claimed.iter().any(|rom| rom.disk && rom.size == 0) {
        DiskChdCandidate::Imported
    } else {
        DiskChdCandidate::None
    }
}

/// Whether an imported ROM's row, in any system, leads to this CHD. Unlike
/// [`find_romfile_by_file`], it sees through symlinks and symlinked folders.
async fn is_imported_chd(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    chd_romfile: &ChdRomfile,
) -> Result<bool> {
    let path = &chd_romfile.romfile.path;
    let canonicalized_path = get_canonicalized_path(path).await?;
    let file_size = chd_romfile
        .romfile
        .get_size(connection, progress_bar)
        .await?;
    // comparing paths reads the disk, so only the rows that may be this file are compared
    let romfiles = find_linked_chd_romfile_candidates(
        connection,
        file_size,
        [path, &canonicalized_path].map(|path| path.file_name().and_then(OsStr::to_str)),
        Some(chd_romfile.chd_sha1.as_str()).filter(|sha1| !sha1.is_empty()),
        chd_romfile.size,
        Some(chd_romfile.sha1.as_str()).filter(|sha1| !sha1.is_empty()),
    )
    .await;
    let mut rom_directories = RomDirectories::default();
    for romfile in romfiles {
        let romfile_path = rom_directories
            .resolve(connection, romfile.system_id, &romfile.path)
            .await;
        if paths_refer_to_same_file(&romfile_path, path) {
            return Ok(true);
        }
    }
    Ok(false)
}

enum ChdDiskMatch {
    Handled(Option<[i64; 2]>),
    /// A duplicate of a disk, unless its image matches another game
    Duplicate,
    NoCandidate,
}

async fn try_import_chd_disk(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    chd_romfile: &ChdRomfile,
    is_imported_file: bool,
    unattended_mode: UnattendedMode,
) -> Result<ChdDiskMatch> {
    match find_disk_chd_candidate(connection, system, &chd_romfile.chd_sha1).await {
        DiskChdCandidate::None => return Ok(ChdDiskMatch::NoCandidate),
        DiskChdCandidate::Imported => return Ok(ChdDiskMatch::Duplicate),
        DiskChdCandidate::Unclaimed => {}
    }
    let game_names: Vec<&str> = chd_romfile
        .romfile
        .path
        .file_stem()
        .and_then(OsStr::to_str)
        .into_iter()
        .collect();
    let file_name = chd_romfile.romfile.path.file_name().and_then(OsStr::to_str);
    let match_result = match_rom_by_size_and_hash(
        connection,
        progress_bar,
        0,
        &chd_romfile.chd_sha1,
        system,
        game_ids,
        &[],
        &game_names,
        file_name,
        &HashAlgorithm::Sha1,
        unattended_mode,
    )
    .await?;
    match match_result.state {
        MatchState::Valid => {
            let (Some(matched_system), Some(matched_game), Some(matched_rom)) =
                (match_result.system, match_result.game, match_result.rom)
            else {
                return Ok(ChdDiskMatch::NoCandidate);
            };
            if !matched_rom.disk {
                return Ok(ChdDiskMatch::NoCandidate);
            }
            let matched_chd_path = get_disk_chd_path(
                connection,
                chd_romfile,
                &matched_system,
                &matched_game,
                &matched_rom,
            )
            .await?;
            // an imported ROM's file is not moved: it can only be the disk whose place it holds
            let (system, game, rom, new_chd_path) = if is_imported_file
                && !is_own_place(&chd_romfile.romfile.path, &matched_chd_path)
            {
                match find_disk_without_romfile_in_place(connection, system, chd_romfile).await? {
                    Some(disk) => {
                        // the disk matched, or chosen at the prompt, is not the one registered
                        let (disk_system, disk_game, disk_rom, _) = &disk;
                        print_info(
                            progress_bar,
                            &match system {
                                Some(_) => format!(
                                    "Already at the place of \"{}\" ({}), registered there",
                                    disk_rom.name, disk_game.name
                                ),
                                None => format!(
                                    "Already at the place of \"{}\" ({}) [{}], registered there",
                                    disk_rom.name, disk_game.name, disk_system.name
                                ),
                            },
                        );
                        disk
                    }
                    None => return Ok(ChdDiskMatch::Duplicate),
                }
            } else {
                (matched_system, matched_game, matched_rom, matched_chd_path)
            };
            let placed = place_chd(
                connection,
                progress_bar,
                chd_romfile,
                is_imported_file,
                &new_chd_path,
                &[&rom],
                &system,
                true,
            )
            .await?;
            Ok(ChdDiskMatch::Handled(
                placed.then_some([system.id, game.id]),
            ))
        }
        MatchState::Duplicate => Ok(ChdDiskMatch::Duplicate),
        MatchState::Skipped => Ok(ChdDiskMatch::Handled(None)),
        MatchState::Invalid => Ok(ChdDiskMatch::NoCandidate),
    }
}

/// Where sort-roms keeps a disk's CHD.
async fn get_disk_chd_path(
    connection: &mut SqliteConnection,
    chd_romfile: &ChdRomfile,
    system: &System,
    game: &Game,
    rom: &Rom,
) -> Result<PathBuf> {
    chd_romfile
        .romfile
        .get_sorted_path(connection, system, game, rom, &None, &Some(CHD_EXTENSION))
        .await
}

/// The disk without a file whose place this CHD already holds, if any.
async fn find_disk_without_romfile_in_place(
    connection: &mut SqliteConnection,
    system: &Option<&System>,
    chd_romfile: &ChdRomfile,
) -> Result<Option<(System, Game, Rom, PathBuf)>> {
    let chd_sha1 = chd_romfile.chd_sha1.to_lowercase();
    for rom in find_disks_without_romfile(connection, system, &chd_sha1).await {
        let game = find_game_by_id(connection, rom.game_id).await;
        let system = find_system_by_id(connection, game.system_id).await;
        let chd_path = get_disk_chd_path(connection, chd_romfile, &system, &game, &rom).await?;
        if is_own_place(&chd_romfile.romfile.path, &chd_path) {
            return Ok(Some((system, game, rom, chd_path)));
        }
    }
    Ok(None)
}

/// Moves a CHD to `new_chd_path` and links `roms` to it, returning whether it
/// did. A file an imported ROM's row leads to is never moved, as that row would
/// then lead nowhere: nothing else in [`import_chd_with_options`] may move a CHD.
#[allow(clippy::too_many_arguments)]
async fn place_chd(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    chd_romfile: &ChdRomfile,
    is_imported_file: bool,
    new_chd_path: &Path,
    roms: &[&Rom],
    system: &System,
    is_disk_place: bool,
) -> Result<bool> {
    if is_imported_file && !is_own_place(&chd_romfile.romfile.path, new_chd_path) {
        print_skip(progress_bar, "Already imported");
        return Ok(false);
    }
    if is_disk_place && is_disk_chd_path_taken(progress_bar, &chd_romfile.romfile, new_chd_path) {
        return Ok(false);
    }

    // move CHD if needed
    chd_romfile
        .romfile
        .rename(progress_bar, &new_chd_path, false)
        .await?;

    // persist in database
    create_or_update_romfile(
        connection,
        progress_bar,
        &new_chd_path,
        roms,
        Some(system.id),
    )
    .await?;

    Ok(true)
}

enum ChdDiscard<'a> {
    /// A duplicate of an imported MAME `<disk>`, by its CHD SHA-1
    DiskDuplicate,
    /// A duplicate by its image, as the matcher has reported
    Duplicate(&'a MatchResult),
    NoMatch(Option<&'a MatchResult>),
}

/// Trashes, deletes or leaves a CHD that is no game's file. A file an imported
/// ROM's row leads to is always left, as that row would then lead nowhere:
/// nothing else in [`import_chd_with_options`] may trash or delete a CHD.
async fn discard_chd(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    chd_romfile: &ChdRomfile,
    is_imported_file: bool,
    trash: bool,
    delete: bool,
    discard: ChdDiscard<'_>,
) -> Result<()> {
    if is_imported_file {
        if !matches!(discard, ChdDiscard::Duplicate(_)) {
            print_skip(progress_bar, "Already imported");
        }
        return Ok(());
    }
    let disk_duplicate;
    let no_match;
    let match_result = match discard {
        ChdDiscard::DiskDuplicate => {
            print_skip(progress_bar, "Already imported");
            disk_duplicate = MatchResult {
                state: MatchState::Duplicate,
                system: None,
                game: None,
                rom: None,
                hash_algorithm: Some(HashAlgorithm::Sha1.to_string().to_lowercase()),
                hash: Some(chd_romfile.chd_sha1.clone()),
            };
            &disk_duplicate
        }
        ChdDiscard::Duplicate(match_result) => match_result,
        ChdDiscard::NoMatch(match_result) => {
            print_warning(progress_bar, "No match");
            print_error(progress_bar, "CRC mismatch");
            match match_result {
                Some(match_result) => match_result,
                None => {
                    no_match = MatchResult {
                        state: MatchState::Invalid,
                        system: None,
                        game: None,
                        rom: None,
                        hash_algorithm: None,
                        hash: None,
                    };
                    &no_match
                }
            }
        }
    };
    trash_or_delete_romfile(
        connection,
        progress_bar,
        &chd_romfile.romfile,
        trash,
        delete,
        match_result,
    )
    .await
}

fn single_complete_game(
    roms_games_systems: &[(Rom, Game, System)],
    expected_tracks: usize,
) -> bool {
    if expected_tracks == 0 || roms_games_systems.len() != expected_tracks {
        return false;
    }
    let first_game_id = roms_games_systems[0].1.id;
    let first_system_id = roms_games_systems[0].2.id;
    roms_games_systems
        .iter()
        .all(|(_, game, system)| game.id == first_game_id && system.id == first_system_id)
}

struct ChdTrackMatches {
    matched: Vec<(Rom, Game, System)>,
    invalid: Vec<MatchResult>,
    saw_skipped: bool,
    saw_unmatched_track: bool,
}

#[allow(clippy::too_many_arguments)]
async fn match_chd_tracks(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    chd_romfile: &CommonRomfile,
    track_romfiles: &[CommonRomfile],
    hash_algorithms: &[HashAlgorithm],
    unattended_mode: UnattendedMode,
) -> Result<ChdTrackMatches> {
    let stem = chd_romfile.path.file_stem().and_then(OsStr::to_str);
    let game_names: &[&str] = match &stem {
        Some(name) => std::slice::from_ref(name),
        None => &[],
    };
    let rom_name = chd_romfile.path.file_name().and_then(OsStr::to_str);
    let mut matched: Vec<(Rom, Game, System)> = vec![];
    let mut new_game_ids: HashSet<i64> = HashSet::new();
    let mut invalid: Vec<MatchResult> = vec![];
    let mut saw_skipped = false;
    let mut saw_unmatched_track = false;
    for track_romfile in track_romfiles {
        let mut track_resolved = false;
        for hash_algorithm in hash_algorithms {
            let (hash, size) = track_romfile
                .get_hash_and_size(connection, progress_bar, 1, 1, hash_algorithm)
                .await?;
            let match_result = match_rom_by_size_and_hash(
                connection,
                progress_bar,
                size,
                &hash,
                system,
                if new_game_ids.is_empty() {
                    game_ids
                } else {
                    &new_game_ids
                },
                &matched
                    .iter()
                    .map(|(rom, _, _)| rom.id)
                    .collect::<Vec<i64>>(),
                game_names,
                rom_name,
                hash_algorithm,
                unattended_mode,
            )
            .await?;
            match match_result.state {
                MatchState::Valid => {
                    let (Some(system), Some(game), Some(rom)) =
                        (match_result.system, match_result.game, match_result.rom)
                    else {
                        continue;
                    };
                    new_game_ids.insert(game.id);
                    matched.push((rom, game, system));
                    track_resolved = true;
                    break;
                }
                MatchState::Duplicate => {
                    track_resolved = true;
                    break;
                }
                MatchState::Invalid => {
                    invalid.push(match_result);
                }
                // the user or the unattended mode already chose to leave the file be
                MatchState::Skipped => {
                    saw_skipped = true;
                    invalid.clear();
                    track_resolved = true;
                    break;
                }
            }
        }
        if !track_resolved {
            saw_unmatched_track = true;
        }
    }
    Ok(ChdTrackMatches {
        matched,
        invalid,
        saw_skipped,
        saw_unmatched_track,
    })
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
async fn import_chd(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    romfile: CommonRomfile,
    trash: bool,
    delete: bool,
    unattended_mode: UnattendedMode,
) -> Result<Option<[i64; 2]>> {
    import_chd_with_options(
        connection,
        progress_bar,
        system,
        game_ids,
        romfile,
        trash,
        delete,
        unattended_mode,
        false,
    )
    .await
}

#[allow(clippy::too_many_arguments)]
async fn import_chd_with_options(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    romfile: CommonRomfile,
    trash: bool,
    delete: bool,
    unattended_mode: UnattendedMode,
    relocating: bool,
) -> Result<Option<[i64; 2]>> {
    let hash_algorithms = HashAlgorithm::iter().rev().collect::<Vec<HashAlgorithm>>(); // reverse iterator so SHA1 is tried first
    let chd_romfile = romfile.as_chd().await?;
    // a file being relocated has lost its row, and follows its game whatever other row leads to it
    let is_imported_file =
        !relocating && is_imported_chd(connection, progress_bar, &chd_romfile).await?;
    // a delta away from its parent's CHD can't be extracted to match its image
    let is_lone_delta = chd_romfile.parent_sha1.is_some() && chd_romfile.parent_romfile.is_none();
    // a disk is matched first, by the SHA-1 in the header, before anything is extracted; a copy
    // of an imported disk may still be another system's game, so its image is matched too
    let disk_duplicate = match try_import_chd_disk(
        connection,
        progress_bar,
        system,
        game_ids,
        &chd_romfile,
        is_imported_file,
        unattended_mode,
    )
    .await?
    {
        ChdDiskMatch::Handled(result) => return Ok(result),
        ChdDiskMatch::Duplicate => true,
        ChdDiskMatch::NoCandidate => false,
    };
    match chd_romfile.chd_type {
        ChdType::Cd => {
            if is_lone_delta && (disk_duplicate || is_imported_file) {
                discard_chd(
                    connection,
                    progress_bar,
                    &chd_romfile,
                    is_imported_file,
                    trash,
                    delete,
                    ChdDiscard::DiskDuplicate,
                )
                .await?;
                return Ok(None);
            }
            let tmp_directory = create_tmp_directory(connection).await?;
            let cue_bin_romfile = chd_romfile
                .to_cue_bin(progress_bar, &tmp_directory.path(), None, &[], true)
                .await?;

            let mut track_matches = match_chd_tracks(
                connection,
                progress_bar,
                system,
                game_ids,
                &chd_romfile.romfile,
                &cue_bin_romfile.bin_romfiles,
                &hash_algorithms,
                unattended_mode,
            )
            .await?;
            let mut matched =
                single_complete_game(&track_matches.matched, cue_bin_romfile.bin_romfiles.len());
            drop(cue_bin_romfile);
            drop(tmp_directory);

            // a CHD one of whose tracks was skipped, as CUE/BIN or as GDI, may be a good one:
            // it is left where it is
            let mut saw_skipped = track_matches.saw_skipped;
            let mut lacks_sheet = false;
            // a GD-ROM CHD made from a GDI set extracts to other tracks as CUE/BIN:
            // its GDI tracks are tried when a track matched nothing, not when one was
            // only skipped or already imported
            if !matched && chd_romfile.is_gdrom && track_matches.saw_unmatched_track {
                let gdi_tmp = create_tmp_directory(connection).await?;
                let gdi_romfile = chd_romfile
                    .to_gdi(progress_bar, &gdi_tmp.path(), None, &[], true)
                    .await?;
                track_matches = match_chd_tracks(
                    connection,
                    progress_bar,
                    system,
                    game_ids,
                    &chd_romfile.romfile,
                    &gdi_romfile.track_romfiles,
                    &hash_algorithms,
                    unattended_mode,
                )
                .await?;
                saw_skipped |= track_matches.saw_skipped;
                matched =
                    single_complete_game(&track_matches.matched, gdi_romfile.track_romfiles.len());
                // check-roms extracts the CHD of a game without a sheet as CUE/BIN, whose tracks
                // are not that game's: it would trash the CHD
                if matched {
                    lacks_sheet =
                        !find_roms_by_game_id_no_parents(connection, track_matches.matched[0].1.id)
                            .await
                            .iter()
                            .any(|rom| is_gdi_name(&rom.name));
                    matched = !lacks_sheet;
                }
            }

            if matched {
                let roms: Vec<&Rom> = track_matches
                    .matched
                    .iter()
                    .map(|(rom, _, _)| rom)
                    .collect();
                let game = &track_matches.matched[0].1;
                let system = &track_matches.matched[0].2;
                let system_directory = get_system_directory(connection, system).await?;
                let new_chd_path =
                    system_directory.join(format!("{}.{}", game.name, CHD_EXTENSION));
                // a GDI set's CHD does not replace a disk's, which its game may list too
                let is_disk_place = is_gdi_game(connection, std::slice::from_ref(roms[0])).await
                    && is_other_disk_place(connection, &chd_romfile, system, &new_chd_path).await?;
                let placed = place_chd(
                    connection,
                    progress_bar,
                    &chd_romfile,
                    is_imported_file,
                    &new_chd_path,
                    &roms,
                    system,
                    is_disk_place,
                )
                .await?;
                return Ok(placed.then_some([system.id, game.id]));
            }
            if !saw_skipped && (lacks_sheet || !track_matches.invalid.is_empty()) {
                discard_chd(
                    connection,
                    progress_bar,
                    &chd_romfile,
                    is_imported_file,
                    trash,
                    delete,
                    if disk_duplicate {
                        ChdDiscard::DiskDuplicate
                    } else {
                        ChdDiscard::NoMatch(None)
                    },
                )
                .await?;
            }
            Ok(None)
        }
        ChdType::Dvd | ChdType::Hd | ChdType::Ld => {
            // a copy of an imported disk is matched by the data SHA-1 in its header alone: the
            // other hashes would extract the whole image of what is almost always a duplicate
            let hash_algorithms = if !disk_duplicate && !(is_lone_delta && is_imported_file) {
                hash_algorithms
            } else if chd_romfile.sha1.is_empty() || chd_romfile.size == 0 {
                discard_chd(
                    connection,
                    progress_bar,
                    &chd_romfile,
                    is_imported_file,
                    trash,
                    delete,
                    ChdDiscard::DiskDuplicate,
                )
                .await?;
                return Ok(None);
            } else {
                vec![HashAlgorithm::Sha1]
            };
            let mut invalid_match_results: Vec<MatchResult> = vec![];
            let game_names: Vec<&str> = chd_romfile
                .romfile
                .path
                .file_stem()
                .and_then(OsStr::to_str)
                .into_iter()
                .collect();
            let file_name = chd_romfile.romfile.path.file_name().and_then(OsStr::to_str);
            for hash_algorithm in &hash_algorithms {
                let (hash, size) = chd_romfile
                    .get_hash_and_size(connection, progress_bar, 1, 1, hash_algorithm)
                    .await?;
                let match_result = match_rom_by_size_and_hash(
                    connection,
                    progress_bar,
                    size,
                    &hash,
                    system,
                    game_ids,
                    &[],
                    &game_names,
                    file_name,
                    hash_algorithm,
                    unattended_mode,
                )
                .await?;
                match match_result.state {
                    MatchState::Valid => {
                        let (Some(system), Some(game), Some(rom)) =
                            (match_result.system, match_result.game, match_result.rom)
                        else {
                            continue;
                        };

                        let system_directory = get_system_directory(connection, &system).await?;
                        let new_chd_path =
                            chd_destination_path(&system_directory, &system, &game, &rom);
                        let placed = place_chd(
                            connection,
                            progress_bar,
                            &chd_romfile,
                            is_imported_file,
                            &new_chd_path,
                            &[&rom],
                            &system,
                            false,
                        )
                        .await?;
                        return Ok(placed.then_some([system.id, game.id]));
                    }
                    MatchState::Duplicate => {
                        discard_chd(
                            connection,
                            progress_bar,
                            &chd_romfile,
                            is_imported_file,
                            trash,
                            delete,
                            ChdDiscard::Duplicate(&match_result),
                        )
                        .await?;
                        return Ok(None);
                    }
                    MatchState::Invalid => {
                        invalid_match_results.push(match_result);
                    }
                    // the user or the unattended mode already chose to leave the file be
                    MatchState::Skipped => {
                        invalid_match_results.clear();
                        break;
                    }
                }
            }
            if let Some(first_invalid) = invalid_match_results.first() {
                discard_chd(
                    connection,
                    progress_bar,
                    &chd_romfile,
                    is_imported_file,
                    trash,
                    delete,
                    if disk_duplicate {
                        ChdDiscard::DiskDuplicate
                    } else {
                        ChdDiscard::NoMatch(Some(first_invalid))
                    },
                )
                .await?;
            }
            Ok(None)
        }
    }
}

#[allow(clippy::too_many_arguments)]
async fn import_cia(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    romfile: CommonRomfile,
    trash: bool,
    delete: bool,
    unattended_mode: UnattendedMode,
) -> Result<(HashSet<i64>, HashSet<i64>)> {
    let tmp_directory = create_tmp_directory(connection).await?;
    let cia_infos = cia::parse_cia(progress_bar, &romfile.path).await?;

    let mut match_results_cia_infos: Vec<(MatchResult, &cia::ArchiveInfo)> = vec![];
    let mut new_system_ids: HashSet<i64> = HashSet::new();
    let mut new_game_ids: HashSet<i64> = HashSet::new();

    let extracted_files =
        cia::extract_files_from_cia(progress_bar, &romfile.path, &tmp_directory.path()).await?;

    let mut invalid_match_results: Vec<MatchResult> = vec![];
    let mut duplicate_match_results: Vec<MatchResult> = vec![];
    for (cia_info, extracted_path) in cia_infos.iter().zip(extracted_files) {
        print_action(
            progress_bar,
            &format!(
                "Processing \"{} ({})\"",
                cia_info.path,
                romfile.path.file_name().unwrap().to_string_lossy()
            ),
        );

        let extracted_romfile = CommonRomfile::from_path(&extracted_path)?;
        for hash_algorithm in HashAlgorithm::iter() {
            let (hash, size) = extracted_romfile
                .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
                .await?;

            let path = Path::new(&cia_info.path);
            let mut game_names: Vec<&str> = vec![];
            if let Some(game_name) = romfile.path.file_stem().and_then(OsStr::to_str) {
                game_names.push(game_name);
            }
            if let Some(path) = path.parent()
                && let Some(game_name) = path.file_name().and_then(OsStr::to_str)
                && !game_name.is_empty()
            {
                game_names.push(game_name);
            }
            let rom_name = path.file_name().and_then(OsStr::to_str);

            let match_result = find_rom_by_size_and_hash(
                connection,
                progress_bar,
                size,
                &hash,
                system,
                game_ids,
                &[],
                game_names.as_slice(),
                rom_name,
                &hash_algorithm,
                unattended_mode,
            )
            .await?;

            match match_result.state {
                MatchState::Valid => {
                    new_system_ids.insert(match_result.system.as_ref().unwrap().id);
                    new_game_ids.insert(match_result.game.as_ref().unwrap().id);
                    match_results_cia_infos.push((match_result, cia_info));
                    break;
                }
                MatchState::Duplicate => {
                    duplicate_match_results.push(match_result);
                    break;
                }
                MatchState::Invalid => invalid_match_results.push(match_result),
                MatchState::Skipped => break,
            }
        }
        extracted_romfile.delete(progress_bar, true).await?;
    }

    // archive contains a single full game with no invalid file
    if match_results_cia_infos.len() == cia_infos.len() && new_game_ids.len() == 1 {
        let rom_ids: HashSet<i64> =
            find_roms_by_game_id_no_parents(connection, *new_game_ids.iter().last().unwrap())
                .await
                .into_par_iter()
                .map(|rom| rom.id)
                .collect();
        if rom_ids.is_superset(
            &match_results_cia_infos
                .par_iter()
                .map(|(match_result, _)| match_result.rom.as_ref().unwrap().id)
                .collect(),
        ) {
            let first_match = &match_results_cia_infos.first().unwrap().0;
            let system = first_match.system.as_ref().unwrap();
            let game = first_match.game.as_ref().unwrap();
            let roms = match_results_cia_infos
                .iter()
                .map(|(match_result, _)| match_result.rom.as_ref().unwrap())
                .collect::<Vec<&Rom>>();

            let system_directory = get_system_directory(connection, system).await?;

            let new_path = system_directory.join(format!("{}.cia", game.name));

            // move file
            romfile.rename(progress_bar, &new_path, false).await?;

            // persist in database
            create_or_update_romfile(connection, progress_bar, &new_path, &roms, Some(system.id))
                .await?;

            return Ok((new_system_ids, new_game_ids));
        }
    }

    // every file of it already imported
    if !duplicate_match_results.is_empty() && duplicate_match_results.len() == cia_infos.len() {
        trash_or_delete_romfile(
            connection,
            progress_bar,
            &romfile,
            trash,
            delete,
            &duplicate_match_results[0],
        )
        .await?;
    } else if !invalid_match_results.is_empty() {
        trash_or_delete_romfile(
            connection,
            progress_bar,
            &romfile,
            trash,
            delete,
            &MatchResult {
                state: MatchState::Invalid,
                system: None,
                game: None,
                rom: None,
                hash_algorithm: None,
                hash: None,
            },
        )
        .await?;
    }

    Ok((new_system_ids, new_game_ids))
}

#[allow(clippy::too_many_arguments)]
async fn import_cso(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    romfile: CommonRomfile,
    trash: bool,
    delete: bool,
    unattended_mode: UnattendedMode,
) -> Result<Option<[i64; 2]>> {
    let cso_romfile = romfile.as_xso().await?;
    let mut invalid_match_results: Vec<MatchResult> = vec![];
    for hash_algorithm in HashAlgorithm::iter() {
        let (hash, size) = cso_romfile
            .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
            .await?;
        let match_result = find_rom_by_size_and_hash(
            connection,
            progress_bar,
            size,
            &hash,
            system,
            game_ids,
            &[],
            &[cso_romfile
                .romfile
                .path
                .file_stem()
                .unwrap()
                .to_str()
                .unwrap()],
            cso_romfile.romfile.path.file_name().unwrap().to_str(),
            &hash_algorithm,
            unattended_mode,
        )
        .await?;
        match match_result.state {
            MatchState::Valid => {
                let system = match_result.system.unwrap();
                let game = match_result.game.unwrap();
                let rom = match_result.rom.unwrap();
                let system_directory = get_system_directory(connection, &system).await?;
                let new_path = system_directory
                    .join(&rom.name)
                    .with_extension(CSO_EXTENSION);
                // move CSO if needed
                cso_romfile
                    .romfile
                    .rename(progress_bar, &new_path, false)
                    .await?;
                // persist in database
                create_or_update_romfile(
                    connection,
                    progress_bar,
                    &new_path,
                    &[&rom],
                    Some(system.id),
                )
                .await?;
                return Ok(Some([system.id, game.id]));
            }
            MatchState::Duplicate => {
                trash_or_delete_romfile(
                    connection,
                    progress_bar,
                    &cso_romfile.romfile,
                    trash,
                    delete,
                    &match_result,
                )
                .await?;
                return Ok(None);
            }
            MatchState::Invalid => {
                invalid_match_results.push(match_result);
            }
            // the user or the unattended mode already chose to leave the file be
            MatchState::Skipped => {
                invalid_match_results.clear();
                break;
            }
        }
    }
    if !invalid_match_results.is_empty() {
        trash_or_delete_romfile(
            connection,
            progress_bar,
            &cso_romfile.romfile,
            trash,
            delete,
            invalid_match_results.first().unwrap(),
        )
        .await?;
    }
    Ok(None)
}

#[allow(clippy::too_many_arguments)]
async fn import_nsz(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    romfile: CommonRomfile,
    trash: bool,
    delete: bool,
    unattended_mode: UnattendedMode,
) -> Result<Option<[i64; 2]>> {
    let nsz_romfile = romfile.as_nsz()?;
    let mut invalid_match_results: Vec<MatchResult> = vec![];
    for hash_algorithm in HashAlgorithm::iter() {
        let (hash, size) = nsz_romfile
            .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
            .await?;
        let match_result = find_rom_by_size_and_hash(
            connection,
            progress_bar,
            size,
            &hash,
            system,
            game_ids,
            &[],
            &[nsz_romfile
                .romfile
                .path
                .file_stem()
                .unwrap()
                .to_str()
                .unwrap()],
            nsz_romfile.romfile.path.file_name().unwrap().to_str(),
            &hash_algorithm,
            unattended_mode,
        )
        .await?;
        match match_result.state {
            MatchState::Valid => {
                let system = match_result.system.unwrap();
                let game = match_result.game.unwrap();
                let rom = match_result.rom.unwrap();
                let system_directory = get_system_directory(connection, &system).await?;
                let new_nsz_path = system_directory
                    .join(&rom.name)
                    .with_extension(NSZ_EXTENSION);
                // move NSZ if needed
                nsz_romfile
                    .romfile
                    .rename(progress_bar, &new_nsz_path, false)
                    .await?;
                // persist in database
                create_or_update_romfile(
                    connection,
                    progress_bar,
                    &new_nsz_path,
                    &[&rom],
                    Some(system.id),
                )
                .await?;
                return Ok(Some([system.id, game.id]));
            }
            MatchState::Duplicate => {
                trash_or_delete_romfile(
                    connection,
                    progress_bar,
                    &nsz_romfile.romfile,
                    trash,
                    delete,
                    &match_result,
                )
                .await?;
                return Ok(None);
            }
            MatchState::Invalid => {
                invalid_match_results.push(match_result);
            }
            // the user or the unattended mode already chose to leave the file be
            MatchState::Skipped => {
                invalid_match_results.clear();
                break;
            }
        }
    }
    if !invalid_match_results.is_empty() {
        trash_or_delete_romfile(
            connection,
            progress_bar,
            &nsz_romfile.romfile,
            trash,
            delete,
            invalid_match_results.first().unwrap(),
        )
        .await?;
    }
    Ok(None)
}

/// Import a CD ORE, matched by every file it holds: its tracks must all be
/// ROMs of one game, which then point to the ORE, and so does the cue's ROM
/// if its cue sheet is the DAT's.
#[allow(clippy::too_many_arguments)]
async fn import_ore_cd(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    ore_romfile: OreRomfile,
    trash: bool,
    delete: bool,
    unattended_mode: UnattendedMode,
) -> Result<Option<[i64; 2]>> {
    let tmp_directory = create_tmp_directory(connection).await?;
    let hash_algorithms = HashAlgorithm::iter().rev().collect::<Vec<HashAlgorithm>>(); // SHA1 first
    let cue_bin_romfile = ore_romfile
        .to_cue_bin_files(progress_bar, &tmp_directory.path(), None)
        .await?;
    let files = [
        std::slice::from_ref(&cue_bin_romfile.cue_romfile),
        cue_bin_romfile.bin_romfiles.as_slice(),
    ]
    .concat();
    let ore_stem = ore_romfile
        .romfile
        .path
        .file_stem()
        .unwrap()
        .to_str()
        .unwrap();
    let ore_name = ore_romfile.romfile.path.file_name().unwrap().to_str();

    let mut matches: Vec<(Rom, Game, System)> = vec![];
    let mut new_game_ids: HashSet<i64> = HashSet::new();
    let mut invalid = false;
    let mut cue_matched = false;
    for (index, file) in files.iter().enumerate() {
        for hash_algorithm in &hash_algorithms {
            let (hash, size) = file
                .get_hash_and_size(connection, progress_bar, 1, 1, hash_algorithm)
                .await?;
            let match_result = find_rom_by_size_and_hash(
                connection,
                progress_bar,
                size,
                &hash,
                system,
                if new_game_ids.is_empty() {
                    game_ids
                } else {
                    &new_game_ids
                },
                &matches
                    .iter()
                    .map(|(rom, _, _)| rom.id)
                    .collect::<Vec<i64>>(),
                &[ore_stem],
                ore_name,
                hash_algorithm,
                unattended_mode,
            )
            .await?;
            match match_result.state {
                MatchState::Valid => {
                    let game = match_result.game.unwrap();
                    new_game_ids.insert(game.id);
                    matches.push((
                        match_result.rom.unwrap(),
                        game,
                        match_result.system.unwrap(),
                    ));
                    cue_matched |= index == 0;
                    break;
                }
                MatchState::Duplicate => break,
                // a cue sheet unlike the DAT's still leaves its tracks
                MatchState::Invalid => invalid |= index > 0,
                // the user or the unattended mode already chose to leave the file be
                MatchState::Skipped => return Ok(None),
            }
        }
    }

    let mut games: Vec<&Game> = matches.iter().map(|(_, game, _)| game).collect();
    games.dedup_by_key(|game| game.id);
    let tracks = matches.len() - usize::from(cue_matched);
    if tracks == files.len() - 1 && games.len() == 1 {
        let (_, game, system) = matches.first().unwrap();
        if !cue_matched {
            print_warning(
                progress_bar,
                "Its cue sheet is not the DAT's: import the DAT's to put it in the ORE",
            );
        }
        let system_directory = get_system_directory(connection, system).await?;
        let new_ore_path = system_directory.join(format!("{}.{}", game.name, ORE_EXTENSION));
        if is_taken(progress_bar, &ore_romfile.romfile, &new_ore_path) {
            return Ok(None);
        }
        ore_romfile
            .romfile
            .rename(progress_bar, &new_ore_path, false)
            .await?;
        let roms: Vec<&Rom> = matches.iter().map(|(rom, _, _)| rom).collect();
        create_or_update_romfile(
            connection,
            progress_bar,
            &new_ore_path,
            &roms,
            Some(system.id),
        )
        .await?;
        return Ok(Some([system.id, game.id]));
    }
    if invalid {
        print_error(progress_bar, "Not every track matches the DAT");
        trash_or_delete_romfile(
            connection,
            progress_bar,
            &ore_romfile.romfile,
            trash,
            delete,
            &MatchResult {
                state: MatchState::Invalid,
                system: None,
                game: None,
                rom: None,
                hash_algorithm: None,
                hash: None,
            },
        )
        .await?;
    }
    Ok(None)
}

#[allow(clippy::too_many_arguments)]
async fn import_rvz(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    romfile: CommonRomfile,
    trash: bool,
    delete: bool,
    unattended_mode: UnattendedMode,
) -> Result<Option<[i64; 2]>> {
    let rvz_romfile = romfile.as_rvz()?;
    let mut invalid_match_results: Vec<MatchResult> = vec![];
    for hash_algorithm in HashAlgorithm::iter() {
        let (hash, size) = rvz_romfile
            .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
            .await?;
        let match_result = find_rom_by_size_and_hash(
            connection,
            progress_bar,
            size,
            &hash,
            system,
            game_ids,
            &[],
            &[rvz_romfile
                .romfile
                .path
                .file_stem()
                .unwrap()
                .to_str()
                .unwrap()],
            rvz_romfile.romfile.path.file_name().unwrap().to_str(),
            &hash_algorithm,
            unattended_mode,
        )
        .await?;
        match match_result.state {
            MatchState::Valid => {
                let system = match_result.system.unwrap();
                let game = match_result.game.unwrap();
                let rom = match_result.rom.unwrap();
                let system_directory = get_system_directory(connection, &system).await?;
                let new_rvz_path = system_directory
                    .join(&rom.name)
                    .with_extension(RVZ_EXTENSION);
                // move RVZ if needed
                rvz_romfile
                    .romfile
                    .rename(progress_bar, &new_rvz_path, false)
                    .await?;
                // persist in database
                create_or_update_romfile(
                    connection,
                    progress_bar,
                    &new_rvz_path,
                    &[&rom],
                    Some(system.id),
                )
                .await?;
                return Ok(Some([system.id, game.id]));
            }
            MatchState::Duplicate => {
                trash_or_delete_romfile(
                    connection,
                    progress_bar,
                    &rvz_romfile.romfile,
                    trash,
                    delete,
                    &match_result,
                )
                .await?;
                return Ok(None);
            }
            MatchState::Invalid => {
                invalid_match_results.push(match_result);
            }
            // the user or the unattended mode already chose to leave the file be
            MatchState::Skipped => {
                invalid_match_results.clear();
                break;
            }
        }
    }
    if !invalid_match_results.is_empty() {
        trash_or_delete_romfile(
            connection,
            progress_bar,
            &rvz_romfile.romfile,
            trash,
            delete,
            invalid_match_results.first().unwrap(),
        )
        .await?;
    }
    Ok(None)
}

/// Import a Wii U disc kept compressed: a WUX, or a lossless WUA, matched by
/// the WUD it holds and named after it, its extension its own.
#[allow(clippy::too_many_arguments)]
/// Import a compressed disc image matched by its decoded disc: a WUX, a
/// lossless WUA or an ORE.
async fn import_disc<T: HashAndSize + GetRomfile>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    wux_romfile: T,
    extension: &str,
    trash: bool,
    delete: bool,
    unattended_mode: UnattendedMode,
) -> Result<Option<[i64; 2]>> {
    let mut invalid_match_results: Vec<MatchResult> = vec![];
    for hash_algorithm in HashAlgorithm::iter() {
        let (hash, size) = wux_romfile
            .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
            .await?;
        let match_result = find_rom_by_size_and_hash(
            connection,
            progress_bar,
            size,
            &hash,
            system,
            game_ids,
            &[],
            &[wux_romfile
                .romfile()
                .path
                .file_stem()
                .unwrap()
                .to_str()
                .unwrap()],
            wux_romfile.romfile().path.file_name().unwrap().to_str(),
            &hash_algorithm,
            unattended_mode,
        )
        .await?;
        match match_result.state {
            MatchState::Valid => {
                let system = match_result.system.unwrap();
                let game = match_result.game.unwrap();
                let rom = match_result.rom.unwrap();
                let system_directory = get_system_directory(connection, &system).await?;
                let new_wux_path = system_directory.join(&rom.name).with_extension(extension);
                // move it if needed
                wux_romfile
                    .romfile()
                    .rename(progress_bar, &new_wux_path, false)
                    .await?;
                // a legacy lossless WUA's store is not imported along with it
                if extension == WUA_EXTENSION {
                    let store = find_store(&new_wux_path);
                    for name in wux_rs::store_entries(&new_wux_path)? {
                        if !store.as_ref().is_some_and(|s| s.join(&name).is_file()) {
                            print_warning(
                                progress_bar,
                                &format!(
                                    "Update partition {name} not found, the disc can't be rebuilt"
                                ),
                            );
                        }
                    }
                }
                // persist in database
                create_or_update_romfile(
                    connection,
                    progress_bar,
                    &new_wux_path,
                    &[&rom],
                    Some(system.id),
                )
                .await?;
                return Ok(Some([system.id, game.id]));
            }
            MatchState::Duplicate => {
                trash_or_delete_romfile(
                    connection,
                    progress_bar,
                    wux_romfile.romfile(),
                    trash,
                    delete,
                    &match_result,
                )
                .await?;
                return Ok(None);
            }
            MatchState::Invalid => {
                invalid_match_results.push(match_result);
            }
            // the user or the unattended mode already chose to leave the file be
            MatchState::Skipped => {
                invalid_match_results.clear();
                break;
            }
        }
    }
    if !invalid_match_results.is_empty() {
        trash_or_delete_romfile(
            connection,
            progress_bar,
            wux_romfile.romfile(),
            trash,
            delete,
            invalid_match_results.first().unwrap(),
        )
        .await?;
    }
    Ok(None)
}

#[allow(clippy::too_many_arguments)]
async fn import_zso(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    romfile: CommonRomfile,
    trash: bool,
    delete: bool,
    unattended_mode: UnattendedMode,
) -> Result<Option<[i64; 2]>> {
    let zso_romfile = romfile.as_xso().await?;
    let mut invalid_match_results: Vec<MatchResult> = vec![];
    for hash_algorithm in HashAlgorithm::iter() {
        let (hash, size) = zso_romfile
            .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
            .await?;
        let match_result = find_rom_by_size_and_hash(
            connection,
            progress_bar,
            size,
            &hash,
            system,
            game_ids,
            &[],
            &[zso_romfile
                .romfile
                .path
                .file_stem()
                .unwrap()
                .to_str()
                .unwrap()],
            zso_romfile.romfile.path.file_name().unwrap().to_str(),
            &hash_algorithm,
            unattended_mode,
        )
        .await?;
        match match_result.state {
            MatchState::Valid => {
                let system = match_result.system.unwrap();
                let game = match_result.game.unwrap();
                let rom = match_result.rom.unwrap();
                let system_directory = get_system_directory(connection, &system).await?;
                let new_zso_path = system_directory
                    .join(&rom.name)
                    .with_extension(ZSO_EXTENSION);
                // move ZSO if needed
                zso_romfile
                    .romfile
                    .rename(progress_bar, &new_zso_path, false)
                    .await?;
                // persist in database
                create_or_update_romfile(
                    connection,
                    progress_bar,
                    &new_zso_path,
                    &[&rom],
                    Some(system.id),
                )
                .await?;
                return Ok(Some([system.id, game.id]));
            }
            MatchState::Duplicate => {
                trash_or_delete_romfile(
                    connection,
                    progress_bar,
                    &zso_romfile.romfile,
                    trash,
                    delete,
                    &match_result,
                )
                .await?;
                return Ok(None);
            }
            MatchState::Invalid => {
                invalid_match_results.push(match_result);
            }
            // the user or the unattended mode already chose to leave the file be
            MatchState::Skipped => {
                invalid_match_results.clear();
                break;
            }
        }
    }
    if !invalid_match_results.is_empty() {
        trash_or_delete_romfile(
            connection,
            progress_bar,
            &zso_romfile.romfile,
            trash,
            delete,
            invalid_match_results.first().unwrap(),
        )
        .await?;
    }
    Ok(None)
}

/// The CD ORE holding a game's tracks, and its romfile's id.
async fn find_cd_ore(
    connection: &mut SqliteConnection,
    game: &Game,
) -> Result<Option<(i64, OreRomfile)>> {
    for rom in find_roms_by_game_id_no_parents(connection, game.id).await {
        let Some(romfile_id) = rom.romfile_id else {
            continue;
        };
        let romfile = find_romfile_by_id(connection, romfile_id).await;
        if !romfile.path.ends_with(&format!(".{ORE_EXTENSION}")) {
            continue;
        }
        let ore_romfile = romfile.as_common(connection).await?.as_ore()?;
        if ore_romfile.is_cd()? {
            return Ok(Some((romfile.id, ore_romfile)));
        }
    }
    Ok(None)
}

#[allow(clippy::too_many_arguments)]
pub async fn import_other(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    header: &Option<Header>,
    game_ids: &HashSet<i64>,
    romfile: CommonRomfile,
    trash: bool,
    delete: bool,
    unattended_mode: UnattendedMode,
) -> Result<RomImport<Option<[i64; 2]>>> {
    import_other_beside(
        connection,
        progress_bar,
        system,
        header,
        game_ids,
        romfile,
        trash,
        delete,
        unattended_mode,
        None,
    )
    .await
}

/// As [`import_other`], replacing none of the `waiting` files, given by their canonical paths.
#[allow(clippy::too_many_arguments)]
async fn import_other_beside(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    header: &Option<Header>,
    game_ids: &HashSet<i64>,
    romfile: CommonRomfile,
    trash: bool,
    delete: bool,
    unattended_mode: UnattendedMode,
    waiting: Option<&HashSet<PathBuf>>,
) -> Result<RomImport<Option<[i64; 2]>>> {
    let hash_algorithms = HashAlgorithm::iter().collect::<Vec<HashAlgorithm>>();
    let mut invalid_match_results: Vec<MatchResult> = vec![];
    for hash_algorithm in &hash_algorithms {
        let (hash, size) = match header {
            Some(header) => {
                romfile
                    .get_headered_hash_and_size(
                        connection,
                        progress_bar,
                        header,
                        1,
                        1,
                        hash_algorithm,
                    )
                    .await?
            }
            None => {
                romfile
                    .get_hash_and_size(connection, progress_bar, 1, 1, hash_algorithm)
                    .await?
            }
        };
        // a stem that is not valid UTF-8 cannot be matched by name; the hash
        // still can, and the file is then moved to the name the DAT gives it
        let stem = romfile.path.file_stem().and_then(|name| name.to_str());
        let game_names: &[&str] = match &stem {
            Some(name) => std::slice::from_ref(name),
            None => &[],
        };
        let rom_name = romfile.path.file_name().and_then(|name| name.to_str());
        let match_result = find_rom_by_size_and_hash(
            connection,
            progress_bar,
            size,
            &hash,
            system,
            game_ids,
            &[],
            game_names,
            rom_name,
            hash_algorithm,
            unattended_mode,
        )
        .await?;
        match match_result.state {
            MatchState::Valid => {
                let system = match_result.system.unwrap();
                let game = match_result.game.unwrap();
                let rom = match_result.rom.unwrap();
                // a CD's cue sheet goes into the ORE holding its tracks
                if rom.name.ends_with(CUE_EXTENSION)
                    && let Some((ore_romfile_id, ore_romfile)) =
                        find_cd_ore(connection, &game).await?
                {
                    match ore_romfile
                        .replace_cue(connection, progress_bar, &romfile.path, &rom.name)
                        .await
                    {
                        Ok(()) => {
                            update_rom_romfile(connection, rom.id, Some(ore_romfile_id)).await;
                            romfile.delete(progress_bar, false).await?;
                            return Ok(RomImport::Done(Some([system.id, game.id])));
                        }
                        Err(error) => print_warning(progress_bar, &format!("{error:#}")),
                    }
                }
                let new_path = romfile
                    .get_sorted_path(connection, &system, &game, &rom, &None, &None)
                    .await?;
                // a GDI set's file does not replace the one that has its place, which may be
                // another of the set, and none replaces one that waits
                if new_path.exists()
                    && !paths_refer_to_same_file(&romfile.path, &new_path)
                    && (waiting.is_some_and(|waiting| {
                        std::fs::canonicalize(&new_path).is_ok_and(|path| waiting.contains(&path))
                    }) || is_gdi_game(connection, std::slice::from_ref(&rom)).await)
                {
                    return Ok(RomImport::PlaceTaken(new_path));
                }
                // move file if needed
                romfile.rename(progress_bar, &new_path, false).await?;
                // persist in database
                create_or_update_romfile(
                    connection,
                    progress_bar,
                    &new_path,
                    &[&rom],
                    Some(system.id),
                )
                .await?;
                return Ok(RomImport::Done(Some([system.id, game.id])));
            }
            MatchState::Duplicate => {
                trash_or_delete_romfile(
                    connection,
                    progress_bar,
                    &romfile,
                    trash,
                    delete,
                    &match_result,
                )
                .await?;
                return Ok(RomImport::Done(None));
            }
            MatchState::Invalid => {
                invalid_match_results.push(match_result);
            }
            // the user or the unattended mode already chose to leave the file be
            MatchState::Skipped => {
                invalid_match_results.clear();
                break;
            }
        }
    }
    if !invalid_match_results.is_empty() {
        trash_or_delete_romfile(
            connection,
            progress_bar,
            &romfile,
            trash,
            delete,
            invalid_match_results.first().unwrap(),
        )
        .await?;
    }
    Ok(RomImport::Done(None))
}

/// [`match_rom_by_size_and_hash`], warning of a file nothing matches.
#[allow(clippy::too_many_arguments)]
async fn find_rom_by_size_and_hash(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    size: u64,
    hash: &str,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    claimed: &[i64],
    game_names: &[&str],
    rom_name: Option<&str>,
    hash_algorithm: &HashAlgorithm,
    unattended_mode: UnattendedMode,
) -> Result<MatchResult> {
    let match_result = match_rom_by_size_and_hash(
        connection,
        progress_bar,
        size,
        hash,
        system,
        game_ids,
        claimed,
        game_names,
        rom_name,
        hash_algorithm,
        unattended_mode,
    )
    .await?;
    if match_result.state == MatchState::Invalid {
        print_warning(progress_bar, "No match");
    }
    Ok(match_result)
}

#[allow(clippy::too_many_arguments)]
async fn match_rom_by_size_and_hash(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    size: u64,
    hash: &str,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    claimed: &[i64],
    game_names: &[&str],
    rom_name: Option<&str>,
    hash_algorithm: &HashAlgorithm,
    unattended_mode: UnattendedMode,
) -> Result<MatchResult> {
    let mut roms: Vec<Rom> = vec![];
    // a ROM another file of the same CHD, ORE or archive took is not a candidate: their
    // files are recorded together once all are matched, so a CD's identical tracks would
    // all take the first
    let unclaimed = |rom: &Rom| !claimed.contains(&rom.id);

    // first try matching with game and rom names
    if !game_names.is_empty()
        && let Some(rom_name) = rom_name
    {
        match hash_algorithm {
            HashAlgorithm::Crc => {
                if let Some(system) = system {
                    find_roms_without_romfile_by_name_and_size_and_crc_and_game_names_and_system_id(
                        connection, rom_name, size, hash, game_names, system.id,
                    )
                    .await
                    .into_iter()
                    .for_each(|rom| roms.push(rom))
                } else {
                    find_roms_without_romfile_by_name_and_size_and_crc_and_game_names(
                        connection, rom_name, size, hash, game_names,
                    )
                    .await
                    .into_iter()
                    .for_each(|rom| roms.push(rom))
                }
            }
            HashAlgorithm::Md5 => {
                if let Some(system) = system {
                    find_roms_without_romfile_by_name_and_size_and_md5_and_game_names_and_system_id(
                        connection, rom_name, size, hash, game_names, system.id,
                    )
                    .await
                    .into_iter()
                    .for_each(|rom| roms.push(rom))
                } else {
                    find_roms_without_romfile_by_name_and_size_and_md5_and_game_names(
                        connection, rom_name, size, hash, game_names,
                    )
                    .await
                    .into_iter()
                    .for_each(|rom| roms.push(rom))
                }
            }
            HashAlgorithm::Sha1 => {
                if let Some(system) = system {
                    find_roms_without_romfile_by_name_and_size_and_sha1_and_game_names_and_system_id(
                    connection,
                    rom_name,
                    size,
                    hash,
                    game_names,
                    system.id,
                )
                .await
                .into_iter()
                .for_each(|rom| roms.push(rom))
                } else {
                    find_roms_without_romfile_by_name_and_size_and_sha1_and_game_names(
                        connection, rom_name, size, hash, game_names,
                    )
                    .await
                    .into_iter()
                    .for_each(|rom| roms.push(rom))
                }
            }
        };
    }
    roms.retain(unclaimed);

    // then with game name only
    if roms.is_empty() && !game_names.is_empty() {
        match hash_algorithm {
            HashAlgorithm::Crc => {
                if let Some(system) = system {
                    find_roms_without_romfile_by_size_and_crc_and_game_names_and_system_id(
                        connection, size, hash, game_names, system.id,
                    )
                    .await
                    .into_iter()
                    .for_each(|rom| roms.push(rom))
                } else {
                    find_roms_without_romfile_by_size_and_crc_and_game_names(
                        connection, size, hash, game_names,
                    )
                    .await
                    .into_iter()
                    .for_each(|rom| roms.push(rom))
                }
            }
            HashAlgorithm::Md5 => {
                if let Some(system) = system {
                    find_roms_without_romfile_by_size_and_md5_and_game_names_and_system_id(
                        connection, size, hash, game_names, system.id,
                    )
                    .await
                    .into_iter()
                    .for_each(|rom| roms.push(rom))
                } else {
                    find_roms_without_romfile_by_size_and_md5_and_game_names(
                        connection, size, hash, game_names,
                    )
                    .await
                    .into_iter()
                    .for_each(|rom| roms.push(rom))
                }
            }
            HashAlgorithm::Sha1 => {
                if let Some(system) = system {
                    find_roms_without_romfile_by_size_and_sha1_and_game_names_and_system_id(
                        connection, size, hash, game_names, system.id,
                    )
                    .await
                    .into_iter()
                    .for_each(|rom| roms.push(rom))
                } else {
                    find_roms_without_romfile_by_size_and_sha1_and_game_names(
                        connection, size, hash, game_names,
                    )
                    .await
                    .into_iter()
                    .for_each(|rom| roms.push(rom))
                }
            }
        };
    }
    roms.retain(unclaimed);

    // finally without any
    if roms.is_empty() {
        roms = find_unimported_roms_by_hash(connection, system, size, hash, hash_algorithm).await;
    }
    roms.retain(unclaimed);

    // abort if no match
    if roms.is_empty() {
        let rom_count = match hash_algorithm {
            HashAlgorithm::Crc => match system {
                Some(system) => {
                    count_roms_with_romfile_by_size_and_crc_and_system_id(
                        connection, size, hash, system.id,
                    )
                    .await
                }
                None => count_roms_with_romfile_by_size_and_crc(connection, size, hash).await,
            },
            HashAlgorithm::Md5 => match system {
                Some(system) => {
                    count_roms_with_romfile_by_size_and_md5_and_system_id(
                        connection, size, hash, system.id,
                    )
                    .await
                }
                None => count_roms_with_romfile_by_size_and_md5(connection, size, hash).await,
            },
            HashAlgorithm::Sha1 => match system {
                Some(system) => {
                    count_roms_with_romfile_by_size_and_sha1_and_system_id(
                        connection, size, hash, system.id,
                    )
                    .await
                }
                None => count_roms_with_romfile_by_size_and_sha1(connection, size, hash).await,
            },
        };
        if rom_count > 0 {
            print_skip(progress_bar, "Already imported");
            return Ok(MatchResult {
                state: MatchState::Duplicate,
                system: None,
                game: None,
                rom: None,
                hash_algorithm: Some(hash_algorithm.to_string().to_lowercase()),
                hash: Some(hash.to_string()),
            });
        } else {
            return Ok(MatchResult {
                state: MatchState::Invalid,
                system: None,
                game: None,
                rom: None,
                hash_algorithm: Some(hash_algorithm.to_string().to_lowercase()),
                hash: Some(hash.to_string()),
            });
        }
    }

    let mut rom_game_system: Option<(Rom, Game, System)> = None;

    // select the rom if there is only one, or if they are all one game's: the same bytes
    // twice in a game, like a CD's identical tracks, so any is right, the file's namesake first
    if roms.iter().all(|rom| rom.game_id == roms[0].game_id) {
        let index = rom_name
            .and_then(|rom_name| roms.iter().position(|rom| rom.name == rom_name))
            .unwrap_or(0);
        let rom = roms.remove(index);
        let game = find_game_by_id(connection, rom.game_id).await;
        let system = find_system_by_id(connection, game.system_id).await;
        print_success(progress_bar, &format!("Matches \"{}\"", rom.name));
        rom_game_system = Some((rom, game, system));
    // select the first rom from a game that's been previously imported during this session
    } else if roms.iter().any(|rom| game_ids.contains(&rom.game_id)) {
        let rom = roms
            .into_iter()
            .find(|rom| game_ids.contains(&rom.game_id))
            .unwrap();
        let game = find_game_by_id(connection, rom.game_id).await;
        let system = find_system_by_id(connection, game.system_id).await;
        print_success(progress_bar, &format!("Matches \"{}\"", rom.name));
        rom_game_system = Some((rom, game, system));
    // select the rom closest to the file name if unattended mode is first
    } else if unattended_mode == UnattendedMode::First
        && let Some(rom_name) = rom_name
    {
        roms.sort_by(|a, b| {
            let a_similarity = jaro_winkler(&rom_name.to_lowercase(), &a.name.to_lowercase());
            let b_similarity = jaro_winkler(&rom_name.to_lowercase(), &b.name.to_lowercase());
            b_similarity.partial_cmp(&a_similarity).unwrap()
        });
        let rom = roms.remove(0);
        let game = find_game_by_id(connection, rom.game_id).await;
        let system = find_system_by_id(connection, game.system_id).await;
        print_success(progress_bar, &format!("Matches \"{}\"", rom.name));
        rom_game_system = Some((rom, game, system));
    } else if system.is_some() && unattended_mode == UnattendedMode::None {
        let mut roms_games: Vec<(Rom, Game)> = vec![];
        for rom in roms {
            let game = find_game_by_id(connection, rom.game_id).await;
            roms_games.push((rom, game));
        }
        if let Some((rom, game)) = prompt_for_roms(&mut roms_games, |(rom, game)| {
            format!("{} ({})", rom.name, game.name)
        })? {
            let system = find_system_by_id(connection, game.system_id).await;
            rom_game_system = Some((rom, game, system));
        };
    // Anything unattended that got this far could not be resolved on its own —
    // `first` only picks a match when there is a file name to rank against — so
    // skip rather than falling through to a prompt nobody is there to answer.
    } else if unattended_mode != UnattendedMode::None {
        print_warning(progress_bar, "Multiple matches, skipping");
        return Ok(MatchResult {
            state: MatchState::Skipped,
            system: None,
            game: None,
            rom: None,
            hash_algorithm: None,
            hash: None,
        });
    } else {
        let mut roms_games_systems: Vec<(Rom, Game, System)> = vec![];
        for rom in roms {
            let game = find_game_by_id(connection, rom.game_id).await;
            let system = find_system_by_id(connection, game.system_id).await;
            roms_games_systems.push((rom, game, system));
        }
        rom_game_system = prompt_for_roms(&mut roms_games_systems, |(rom, game, system)| {
            format!("{} ({}) [{}]", rom.name, game.name, system.name)
        })?;
    }

    // abort if rom already has a file
    if let Some((rom, _, _)) = &rom_game_system
        && let Some(romfile_id) = rom.romfile_id
    {
        let romfile = find_romfile_by_id(connection, romfile_id).await;
        print_skip(progress_bar, &format!("Duplicate of \"{}\"", romfile.path));
        let (rom, game, system) = rom_game_system.unwrap();
        return Ok(MatchResult {
            state: MatchState::Duplicate,
            system: Some(system),
            game: Some(game),
            rom: Some(rom),
            hash_algorithm: Some(hash_algorithm.to_string().to_lowercase()),
            hash: Some(hash.to_string()),
        });
    }

    let Some((rom, game, system)) = rom_game_system else {
        print_skip(progress_bar, "No ROM selected, skipping");
        return Ok(MatchResult {
            state: MatchState::Skipped,
            system: None,
            game: None,
            rom: None,
            hash_algorithm: None,
            hash: None,
        });
    };
    Ok(MatchResult {
        state: MatchState::Valid,
        system: Some(system),
        game: Some(game),
        rom: Some(rom),
        hash_algorithm: Some(hash_algorithm.to_string().to_lowercase()),
        hash: Some(hash.to_string()),
    })
}

async fn find_sfb_rom_by_md5(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    size: u64,
    md5: &str,
    unattended_mode: UnattendedMode,
) -> Result<MatchResult> {
    let mut roms = find_sfb_roms_without_romfile_by_name_and_size_and_md5_and_system_id(
        connection,
        PS3_DISC_SFB,
        size,
        md5,
        system.id,
    )
    .await;

    // abort if no match
    if roms.is_empty() {
        if count_sfb_roms_with_romfile_by_name_and_size_and_md5_and_system_id(
            connection,
            PS3_DISC_SFB,
            size,
            md5,
            system.id,
        )
        .await
            > 0
        {
            print_skip(progress_bar, "Already imported");
            return Ok(MatchResult {
                state: MatchState::Duplicate,
                system: None,
                game: None,
                rom: None,
                hash_algorithm: Some(HashAlgorithm::Md5.to_string().to_lowercase()),
                hash: Some(md5.to_string()),
            });
        } else {
            print_warning(progress_bar, "No match");
            return Ok(MatchResult {
                state: MatchState::Invalid,
                system: None,
                game: None,
                rom: None,
                hash_algorithm: Some(HashAlgorithm::Md5.to_string().to_lowercase()),
                hash: Some(md5.to_string()),
            });
        }
    }

    // let user choose the rom if there are multiple matches
    let rom_game: Option<(Rom, Game)> =
        if roms.len() == 1 || unattended_mode == UnattendedMode::First {
            let rom = roms.remove(0);
            let game = find_game_by_id(connection, rom.game_id).await;
            print_success(progress_bar, &format!("Matches \"{}\"", rom.name));
            Some((rom, game))
        // skip if unattended mode is none
        } else if unattended_mode == UnattendedMode::Skip {
            print_warning(progress_bar, "Multiple matches, skipping");
            return Ok(MatchResult {
                state: MatchState::Skipped,
                system: None,
                game: None,
                rom: None,
                hash_algorithm: None,
                hash: None,
            });
        } else {
            let mut roms_games: Vec<(Rom, Game)> = vec![];
            for rom in roms {
                let game = find_game_by_id(connection, rom.game_id).await;
                roms_games.push((rom, game));
            }
            prompt_for_roms(&mut roms_games, |(rom, game)| {
                format!("{} ({})", rom.name, game.name)
            })?
        };

    // abort if rom already has a file
    if let Some((rom, _)) = &rom_game
        && let Some(romfile_id) = rom.romfile_id
    {
        let romfile = find_romfile_by_id(connection, romfile_id).await;
        print_skip(progress_bar, &format!("Duplicate of \"{}\"", romfile.path));
        let (rom, game) = rom_game.unwrap();
        return Ok(MatchResult {
            state: MatchState::Duplicate,
            system: None,
            game: Some(game),
            rom: Some(rom),
            hash_algorithm: Some(HashAlgorithm::Md5.to_string().to_lowercase()),
            hash: Some(md5.to_string()),
        });
    }

    let Some((rom, game)) = rom_game else {
        print_skip(progress_bar, "No ROM selected, skipping");
        return Ok(MatchResult {
            state: MatchState::Skipped,
            system: None,
            game: None,
            rom: None,
            hash_algorithm: None,
            hash: None,
        });
    };
    Ok(MatchResult {
        state: MatchState::Valid,
        system: None,
        game: Some(game),
        rom: Some(rom),
        hash_algorithm: Some(HashAlgorithm::Md5.to_string().to_lowercase()),
        hash: Some(md5.to_string()),
    })
}

/// Whether `path`, where an ORE `romfile` would be moved under its game's
/// name, holds another file already: a file the database does not know, as
/// an ORE an earlier version left there, which a move would replace. Both are
/// left where they are.
fn is_taken(progress_bar: &ProgressBar, romfile: &CommonRomfile, path: &Path) -> bool {
    let taken = romfile.path != path && path.exists();
    if taken {
        print_skip(
            progress_bar,
            &format!(
                "\"{}\" is already there, leaving \"{}\"",
                path.display(),
                romfile
            ),
        );
    }
    taken
}

/// Whether `path`, where a disk's CHD `romfile` would be moved, holds another
/// file or a symlink, even one to `romfile`, which the move would replace. A
/// broken symlink holds no file, and is replaced.
fn is_disk_chd_path_taken(
    progress_bar: &ProgressBar,
    romfile: &CommonRomfile,
    path: &Path,
) -> bool {
    let taken = path.exists() && !is_own_place(&romfile.path, path);
    if taken {
        print_skip(
            progress_bar,
            &format!(
                "\"{}\" is already there, not replacing it with \"{}\"",
                path.display(),
                romfile
            ),
        );
    }
    taken
}

/// Whether `path` is the file of a disk that `chd_romfile` does not hold.
async fn is_other_disk_place(
    connection: &mut SqliteConnection,
    chd_romfile: &ChdRomfile,
    system: &System,
    path: &Path,
) -> Result<bool> {
    let Some(romfile) = find_romfile_by_file(connection, Some(system.id), path).await? else {
        return Ok(false);
    };
    Ok(find_roms_by_romfile_id(connection, romfile.id)
        .await
        .iter()
        .any(|rom| {
            rom.disk
                && compare_hash_and_size(rom, &chd_romfile.chd_sha1, 0, &HashAlgorithm::Sha1)
                    .is_err()
        }))
}

/// Whether `source` and `destination` are one directory entry, so that moving
/// one to the other replaces nothing: the same name in the same folder, or one
/// file under names that differ in case only. A symlink and its target are two
/// entries: moved over its target, the symlink would destroy it.
fn is_own_place(source: &Path, destination: &Path) -> bool {
    let same_folder = match (source.parent(), destination.parent()) {
        (Some(left), Some(right)) => paths_refer_to_same_file(left, right),
        _ => false,
    };
    (same_folder && source.file_name() == destination.file_name())
        || (!source.is_symlink()
            && !destination.is_symlink()
            && paths_refer_to_same_file(source, destination))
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
    Ok(())
}

async fn trash_or_delete_romfile(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile: &CommonRomfile,
    trash: bool,
    delete: bool,
    match_result: &MatchResult,
) -> Result<()> {
    if delete {
        romfile.delete(progress_bar, false).await?;
    } else if trash {
        let file_name = romfile.path.file_name().unwrap();
        let new_filename = if let (Some(hash_algorithm), Some(hash)) =
            (&match_result.hash_algorithm, &match_result.hash)
        {
            // Append hash info to filename. The name is built from the raw
            // bytes: a file whose name is not valid UTF-8 still keeps it,
            // with the hash appended.
            let stem = romfile.path.file_stem().unwrap_or(file_name);
            let mut filename = OsString::from(stem);
            filename.push(format!(" [{hash_algorithm}:{hash}]"));
            if let Some(extension) = romfile.path.extension() {
                filename.push(".");
                filename.push(extension);
            }
            filename
        } else {
            file_name.to_owned()
        };

        let new_path = get_trash_directory(connection, match_result.system.as_ref())
            .await?
            .join(match_result.state.to_string())
            .join(new_filename);

        // If a file already exists at the trash location, just delete instead
        if new_path.exists() {
            romfile.delete(progress_bar, false).await?;
        } else {
            let system_id = match_result.system.as_ref().map(|s| s.id);
            let new_romfile = romfile
                .rename(progress_bar, &new_path, false)
                .await?
                .with_system(system_id);
            match find_romfile_by_file(connection, system_id, &new_path).await? {
                Some(romfile) => {
                    new_romfile
                        .update(connection, progress_bar, romfile.id)
                        .await?;
                }
                None => {
                    new_romfile
                        .create(connection, progress_bar, RomfileType::Romfile, system_id)
                        .await?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests;
