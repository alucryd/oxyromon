use super::archive;
use super::archive::{ArchiveFile, AsArchive};
use super::chd::{AsChd, ChdRomfile, ChdType, find_gdi_rom};
use super::cia;
use super::common::*;
use super::config::*;
use super::convert_roms::{ConvertOpts, convert_system};
use super::database::*;
use super::mimetype::*;
use super::model::*;
use super::nsz::{AsNsz, load_keys};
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
use nsz_rs::keys::Keys;
use num_traits::FromPrimitive;
use rayon::prelude::*;
use sqlx::sqlite::SqliteConnection;
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::path::PathBuf;
use strsim::jaro_winkler;
use strum::{Display, IntoEnumIterator};
use walkdir::WalkDir;

#[derive(Clone, Copy, Display, PartialEq)]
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
mod new_games;
pub(crate) mod outcome;

use outcome::{
    ImportSummary, RUN, finish_input, gather_extracted, note_failure, note_match, note_member,
    note_needs_choice, note_present, note_stored, summarize, unmatched_inputs,
};

#[derive(Clone)]
struct MatchResult {
    state: MatchState,
    system: Option<System>,
    game: Option<Game>,
    rom: Option<Rom>,
    hash_algorithm: Option<String>,
    hash: Option<String>,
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
                .help(format!("{}. A custom one takes unknown files as new games", super::SYSTEM_HELP))
                .required(false)
                .action(ArgAction::Append),
        )
        .arg(
            Arg::new("TRASH")
                .short('t')
                .long("trash")
                .help("Move the files nothing matches, and copies of imported ones, to the Trash")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("DELETE")
                .short('d')
                .long("delete")
                .help("Permanently delete the files nothing matches, and copies of imported ones")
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

/// Extract the archive at `path` into a folder of `directory` named after it, as
/// a set's folder can tell its game. `None` when it is anything else.
async fn extract_archive(
    progress_bar: &ProgressBar,
    path: &PathBuf,
    directory: &Path,
) -> Result<Option<PathBuf>> {
    if path.is_dir() {
        return Ok(None);
    }
    let mimetype = get_mimetype(path).await?;
    if !mimetype.is_some_and(|mimetype| ARCHIVE_EXTENSIONS.contains(&mimetype.extension())) {
        return Ok(None);
    }
    // a name of dots alone is that of this directory or the one above
    let name = path.file_stem().unwrap().to_string_lossy();
    let folder = directory.join(name.trim_start_matches('.'));
    create_directory(progress_bar, &folder, true).await?;
    let romfile = CommonRomfile::from_path(path)?;
    for archive_romfile in romfile.as_archive(progress_bar, None).await? {
        archive_romfile.to_common(progress_bar, &folder).await?;
    }
    Ok(Some(folder))
}

fn print_processing(progress_bar: &ProgressBar, path: &Path) {
    print_subheader(
        progress_bar,
        &format!(
            "Processing \"{}\"",
            path.file_name().unwrap().to_string_lossy()
        ),
    );
}

pub async fn main(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<()> {
    import(connection, matches, progress_bar)
        .await?
        .print(progress_bar);
    Ok(())
}

/// Import as asked, and tell what became of each file.
pub(crate) async fn import(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<ImportSummary> {
    RUN.scope(RefCell::default(), async {
        import_paths(connection, matches, progress_bar, load_keys).await?;
        Ok(summarize(connection).await)
    })
    .await
}

async fn import_paths(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
    load_switch_keys: fn() -> nsz_rs::Result<Keys>,
) -> Result<()> {
    // before anything is read: without a DAT, every file would be one that
    // nothing matches, for --delete to delete
    if find_systems(connection).await.is_empty() {
        bail!(
            "No systems to match against. Import a DAT first. No files changed.\n\
             Example: oxyromon import-dats \"Nintendo - Game Boy.dat\""
        );
    }

    // -s is authoritative: matching no system must not fall back to all of them
    let systems: Vec<Option<System>> = match matches.get_many::<String>("SYSTEM") {
        Some(system_names) => {
            let systems = resolve_systems_by_name_like(connection, system_names).await?;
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
        let target = in_place_target(&systems)?;
        Some(in_place::InPlaceIndex::load(connection, target).await)
    } else {
        None
    };

    let custom_systems = match in_place {
        true => vec![],
        false => new_games::custom_systems(connection, progress_bar, &systems).await,
    };
    let mut unknown: Vec<new_games::Unknown> = vec![];
    let options = PathOptions {
        trash,
        delete,
        force,
        unattended_mode,
        as_is,
    };

    let mut system_ids: HashSet<i64> = HashSet::new();
    let mut game_ids: HashSet<i64> = HashSet::new();

    // Collect paths and determine order for CHD imports (children before parents)
    let paths: Vec<PathBuf> = matches
        .get_many::<PathBuf>("ROMS")
        .unwrap()
        .cloned()
        .collect();

    let mut paths_with_priority: Vec<(PathBuf, u8)> = Vec::new();
    for path in paths {
        let priority = import_priority(&path).await;
        paths_with_priority.push((path, priority));
    }
    paths_with_priority.sort_by_key(|(_, priority)| *priority);

    for (path, _) in paths_with_priority {
        let tmp_directory = if in_place {
            None
        } else {
            Some(create_tmp_directory(connection).await?)
        };
        let mut path = get_canonicalized_path(&path).await?;
        let mut extracted = None;
        if let Some(tmp_directory) = &tmp_directory
            && matches.get_flag("EXTRACT")
            && let Some(folder) = extract_archive(progress_bar, &path, tmp_directory.path()).await?
        {
            extracted = Some(path);
            path = folder;
        }
        // several systems decide of a file together: what the first has no use
        // for may be what the second lacks, and a custom one adds it
        let is_shared = systems.len() > 1 || !custom_systems.is_empty();
        let (new_system_ids, new_game_ids) = if (trash || delete) && is_shared {
            let (ids, mut discards) = DISCARDS
                .scope(RefCell::default(), async {
                    let ids = import_path(
                        connection,
                        progress_bar,
                        &systems,
                        &path,
                        options,
                        in_place_index.as_mut(),
                    )
                    .await;
                    (ids, DISCARDS.with(RefCell::take))
                })
                .await;
            let ids = ids?;
            if !custom_systems.is_empty() {
                for path in unmatched_inputs(&path) {
                    discards.remove(&path);
                }
            }
            discard_unanimously(connection, progress_bar, discards, systems.len(), options).await;
            ids
        } else {
            import_path(
                connection,
                progress_bar,
                &systems,
                &path,
                options,
                in_place_index.as_mut(),
            )
            .await?
        };
        let paths = match custom_systems.is_empty() {
            true => vec![],
            false => unmatched_inputs(&path),
        };
        if let Some(archive) = &extracted {
            gather_extracted(archive, &path);
        }
        if !paths.is_empty() {
            unknown.push(new_games::Unknown {
                paths,
                extracted: extracted
                    .zip(tmp_directory)
                    .map(|(archive, tmp_directory)| (archive, path, tmp_directory)),
            });
        }
        system_ids.extend(new_system_ids);
        game_ids.extend(new_game_ids);
    }

    if !unknown.is_empty() {
        let (new_system_ids, new_game_ids) = new_games::add_games(
            connection,
            progress_bar,
            &custom_systems,
            unknown,
            options,
            load_switch_keys,
        )
        .await;
        system_ids.extend(new_system_ids);
        game_ids.extend(new_game_ids);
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

/// What to do with the files of a path, besides importing them.
#[derive(Clone, Copy)]
struct PathOptions {
    trash: bool,
    delete: bool,
    force: bool,
    unattended_mode: UnattendedMode,
    as_is: bool,
}

/// Import the file or folder at `path` into each of `systems` in turn, and
/// give the systems and games its files belong to.
async fn import_path(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    systems: &[Option<System>],
    path: &PathBuf,
    options: PathOptions,
    mut in_place_index: Option<&mut in_place::InPlaceIndex>,
) -> Result<(HashSet<i64>, HashSet<i64>)> {
    let in_place = in_place_index.is_some();
    let mut system_ids: HashSet<i64> = HashSet::new();
    let mut game_ids: HashSet<i64> = HashSet::new();
    for system in systems {
        // moved into the library by the system searched before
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
        let is_folder = path.is_dir();
        if is_folder && !in_place && wux_rs::tmd_path(path).is_some() {
            print_processing(progress_bar, path);
            let ids = import_nus(
                connection,
                progress_bar,
                &system.as_ref(),
                path,
                options.unattended_mode,
            )
            .await;
            finish_input(connection, path, &ids).await;
            if let Some([system_id, game_id]) = ids? {
                system_ids.insert(system_id);
                game_ids.insert(game_id);
            }
        } else if is_folder && !in_place && path.join(PS3_DISC_SFB).is_file() {
            print_processing(progress_bar, path);
            let system_id = import_ps3_folder(
                connection,
                progress_bar,
                system.as_ref(),
                path,
                options.unattended_mode,
            )
            .await;
            finish_input(connection, path, &system_id).await;
            system_ids.extend(system_id?);
        } else {
            let (new_system_ids, new_game_ids) = if is_folder {
                import_folder(
                    connection,
                    progress_bar,
                    &system.as_ref(),
                    &header,
                    path,
                    options.trash,
                    options.delete,
                    options.force,
                    options.unattended_mode,
                    options.as_is,
                    in_place_index.as_deref_mut(),
                )
                .await
            } else {
                let ids = import_rom_with_options(
                    connection,
                    progress_bar,
                    &system.as_ref(),
                    &header,
                    path,
                    options.trash,
                    options.delete,
                    options.force,
                    options.unattended_mode,
                    options.as_is,
                    in_place_index.as_deref_mut(),
                    None,
                    None,
                )
                .await;
                finish_input(connection, path, &ids).await;
                ids?
            };
            system_ids.extend(new_system_ids);
            game_ids.extend(new_game_ids);
        }
        print_separator(progress_bar);
    }
    Ok((system_ids, game_ids))
}

/// A file one of the systems searched has no use for.
struct Discard {
    romfile: CommonRomfile,
    match_result: MatchResult,
}

tokio::task_local! {
    /// While several systems are searched for a path, what each has no use
    /// for, by file: [`trash_or_delete_romfile`] adds to it rather than act.
    static DISCARDS: RefCell<BTreeMap<PathBuf, Vec<Discard>>>;

    /// While a DAT update moves a file, whether another one had its place:
    /// [`note_taken`] tells.
    static PLACE_TAKEN: Cell<bool>;
}

/// Trash or delete the files all `system_count` systems have no use for. One
/// that a system skipped, imported a part of or failed to read is left.
async fn discard_unanimously(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    discards: BTreeMap<PathBuf, Vec<Discard>>,
    system_count: usize,
    options: PathOptions,
) {
    for (path, mut discards) in discards {
        if discards.len() < system_count || !path.exists() {
            continue;
        }
        // one system's duplicate says more of the file than another's miss
        let index = discards
            .iter()
            .position(|discard| discard.match_result.state == MatchState::Duplicate)
            .unwrap_or_default();
        let discard = discards.swap_remove(index);
        // the row of a file in the Trash is written after its move
        let mut transaction = begin_immediate_transaction(connection).await;
        match trash_or_delete_romfile(
            &mut transaction,
            progress_bar,
            &discard.romfile,
            options.trash,
            options.delete,
            &discard.match_result,
        )
        .await
        {
            Ok(()) => commit_transaction(transaction).await,
            Err(e) => {
                print_error(progress_bar, &format!("{e:#}"));
                print_info(progress_bar, "Continuing");
            }
        }
    }
}

/// The one arcade system `--in-place` imports into.
fn in_place_target(systems: &[Option<System>]) -> Result<&System> {
    let [Some(target)] = systems else {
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
    Ok(target)
}

/// When to import `path`: 0 for a CHD with a parent, 1 for another CHD, 2 for
/// anything else, a CHD that can't be read included.
async fn import_priority(path: &Path) -> u8 {
    if !path.is_file() {
        return 2;
    }
    match get_mimetype(&path).await {
        Ok(Some(mimetype)) if mimetype.extension() == CHD_EXTENSION => {}
        _ => return 2,
    }
    let romfile = CommonRomfile {
        path: path.to_path_buf(),
        system_id: None,
    };
    match romfile.parse_chd().await {
        Ok((_, _, _, _, Some(_), _)) => 0,
        Ok(_) => 1,
        Err(_) => 2,
    }
}

/// Import the PlayStation 3 folder `path`, and give its system, unless it was
/// skipped for want of one.
async fn import_ps3_folder(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: Option<&System>,
    path: &PathBuf,
    unattended_mode: UnattendedMode,
) -> Result<Option<i64>> {
    let prompted;
    let system = match system {
        Some(system) => system,
        // A jukebox folder names no system of its own, so without one on the
        // command line there is nothing to resolve it against but a question.
        None if unattended_mode != UnattendedMode::None => {
            print_warning(
                progress_bar,
                "PlayStation 3 folder needs a system, skipping",
            );
            note_needs_choice();
            return Ok(None);
        }
        None => {
            prompted = prompt_for_system_like(connection, None, "%PlayStation 3%").await?;
            &prompted
        }
    };
    import_jbfolder(connection, progress_bar, system, path, unattended_mode)
        .await
        .map(Some)
}

/// Import the files under `path`, and give the systems and games they belong
/// to. A file that can't be imported is reported, and the others still are.
#[allow(clippy::too_many_arguments)]
async fn import_folder(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    header: &Option<Header>,
    path: &Path,
    trash: bool,
    delete: bool,
    force: bool,
    unattended_mode: UnattendedMode,
    as_is: bool,
    mut in_place_index: Option<&mut in_place::InPlaceIndex>,
) -> (HashSet<i64>, HashSet<i64>) {
    let in_place = in_place_index.is_some();
    let mut system_ids: HashSet<i64> = HashSet::new();
    let mut game_ids: HashSet<i64> = HashSet::new();
    let mut sheet_games: HashMap<PathBuf, SheetGames> = HashMap::new();
    let mut walker = WalkDir::new(path).into_iter();
    while let Some(entry) = walker.next() {
        let Ok(entry) = entry else { continue };
        // an ORE store, its thin OREs', or the update partitions of
        // legacy lossless WUAs
        if entry.path().is_dir()
            && (entry.file_name() == ore_rs::STORE_DIR || entry.file_name() == wux_rs::STORE_DIR)
        {
            walker.skip_current_dir();
            continue;
        }
        if in_place && entry.path().is_dir() && entry.file_name() == "Trash" {
            walker.skip_current_dir();
            continue;
        }
        // a NUS title's folder is imported whole
        if !in_place && entry.path().is_dir() && wux_rs::tmd_path(entry.path()).is_some() {
            walker.skip_current_dir();
            print_subheader(
                progress_bar,
                &format!("Processing \"{}\"", entry.file_name().to_string_lossy()),
            );
            let ids = import_nus(
                connection,
                progress_bar,
                system,
                &entry.path(),
                unattended_mode,
            )
            .await;
            finish_input(connection, entry.path(), &ids).await;
            match ids {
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
        // before the files in it, which the walk comes to next
        if !in_place && entry.file_type().is_dir() {
            match find_sheet_games(
                connection,
                progress_bar,
                system,
                entry.path(),
                unattended_mode,
            )
            .await
            {
                Ok(Some(games)) => {
                    sheet_games.insert(entry.path().to_path_buf(), games);
                }
                Ok(None) => {}
                Err(e) => {
                    print_error(progress_bar, &format!("{e:#}"));
                    print_info(progress_bar, "Continuing");
                }
            }
        }
        if entry.path().is_file() {
            let result = import_rom_with_options(
                connection,
                progress_bar,
                system,
                header,
                &entry.path(),
                trash,
                delete,
                force,
                unattended_mode,
                as_is,
                in_place_index.as_deref_mut(),
                None,
                entry
                    .path()
                    .parent()
                    .and_then(|folder| sheet_games.get(folder)),
            )
            .await;
            finish_input(connection, entry.path(), &result).await;
            let (new_system_ids, new_game_ids) = match result {
                Ok(v) => v,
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
    }
    (system_ids, game_ids)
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
    import_rom_with_options(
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
        None,
    )
    .await
}

/// What became of a file a DAT update moves.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Relocation {
    Placed,
    /// Another file has its place, or that of a file it holds.
    PlaceTaken,
    /// No ROM is waiting for it, or several are.
    Unmatched,
}

/// [`import_rom`] for a file whose row a DAT update has just deleted, or a copy
/// made of it: it follows its game even when another ROM's row leads to it
/// through a symlink. Of several games that wait for it, it goes to that of
/// `game_ids`.
pub async fn import_orphan_rom<P: AsRef<Path>>(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    header: &Option<Header>,
    path: &P,
    game_ids: &HashSet<i64>,
) -> Result<Relocation> {
    // what an archive holds for another game still goes to one, rather than to the trash
    let unattended_mode = if game_ids.is_empty() {
        UnattendedMode::Skip
    } else {
        UnattendedMode::First
    };
    let (ids, is_place_taken) = PLACE_TAKEN
        .scope(Cell::new(false), async {
            let ids = import_rom_with_options(
                connection,
                progress_bar,
                &Some(system),
                header,
                path,
                false,
                false,
                false,
                unattended_mode,
                false,
                None,
                Some(game_ids),
                None,
            )
            .await;
            (ids, PLACE_TAKEN.with(Cell::get))
        })
        .await;
    let (_, game_ids) = ids?;
    Ok(if !game_ids.is_empty() {
        Relocation::Placed
    } else if is_place_taken {
        Relocation::PlaceTaken
    } else {
        Relocation::Unmatched
    })
}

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
    relocating: Option<&HashSet<i64>>,
    sheet_games: Option<&SheetGames>,
) -> Result<(HashSet<i64>, HashSet<i64>)> {
    print_subheader(
        progress_bar,
        &format!(
            "Processing \"{}\"",
            path.as_ref().file_name().unwrap().to_string_lossy()
        ),
    );

    let mut transaction = begin_transaction(connection).await;

    // delete empty files immediately unless adopting in place
    let romfile = CommonRomfile::from_path(path)?;
    let size = romfile.get_size(&mut transaction, progress_bar).await?;
    if size == 0 {
        if in_place.is_some() {
            print_skip(progress_bar, "Empty file, skipping");
        } else if relocating.is_none()
            && is_used_file(&mut transaction, progress_bar, &romfile, None).await?
        {
            print_skip(progress_bar, "Empty file, in use by the library");
        } else {
            print_skip(progress_bar, "Empty file, deleting");
            romfile.delete(progress_bar, false).await?;
        }
        note_failure("the file is empty");
        return Ok(Default::default());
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
        note_present();
        return Ok(Default::default());
    }

    let (mimetype, extension) = romfile_format(&romfile.path).await?;

    if let Some(in_place_index) = in_place {
        let is_zip_content = mimetype
            .as_ref()
            .is_some_and(|m| m.extension() == ZIP_EXTENSION);
        let has_lowercase_zip_ext =
            romfile.path.extension().and_then(|ext| ext.to_str()) == Some(ZIP_EXTENSION);
        if !is_zip_content || !has_lowercase_zip_ext {
            print_skip(progress_bar, "Skipping non-ZIP file in --in-place mode");
            note_failure("only ZIP archives are adopted in place");
            return Ok(Default::default());
        }
        let target_system = system.expect("--in-place requires a target arcade system");
        let ids = in_place::import_archive_in_place(
            &mut transaction,
            progress_bar,
            target_system,
            in_place_index,
            romfile,
            force,
        )
        .await?;
        commit_transaction(transaction).await;
        return Ok(ids);
    }

    // as it is, whatever its format
    let format = (!as_is).then_some(extension.as_str());
    let ids = import_format(
        &mut transaction,
        progress_bar,
        system,
        header,
        romfile,
        format,
        trash,
        delete,
        unattended_mode,
        relocating,
        sheet_games,
    )
    .await?;
    commit_transaction(transaction).await;

    Ok(ids)
}

/// The type of the file at `path` by its magic, and the extension that tells
/// its format.
async fn romfile_format(path: &Path) -> Result<(Option<infer::Type>, String)> {
    let mimetype = get_mimetype(&path).await?;
    let path_extension = path
        .extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    let extension = match mimetype {
        // A WUA's magic is at its end; it starts with a zstd block.
        _ if path_extension == WUA_EXTENSION => path_extension,
        Some(mimetype) => mimetype.extension().to_string(),
        None => path_extension,
    };
    Ok((mimetype, extension))
}

/// Import a file of the given `format`, an extension, or as it is without
/// one, and give the systems and games it belongs to. A file a DAT update is
/// `relocating` goes to these games first.
#[allow(clippy::too_many_arguments)]
async fn import_format(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    header: &Option<Header>,
    romfile: CommonRomfile,
    format: Option<&str>,
    trash: bool,
    delete: bool,
    unattended_mode: UnattendedMode,
    relocating: Option<&HashSet<i64>>,
    sheet_games: Option<&SheetGames>,
) -> Result<(HashSet<i64>, HashSet<i64>)> {
    let game_ids: HashSet<i64> = relocating.cloned().unwrap_or_default();
    let relocating = relocating.is_some();
    if format == Some(PUP_EXTENSION)
        && let Some(ids) =
            ps3::import_pup(connection, progress_bar, system, &romfile, relocating).await?
    {
        return Ok(ids);
    }
    let ids = match format {
        Some(extension) if ARCHIVE_EXTENSIONS.contains(&extension) => {
            return import_archive(
                connection,
                progress_bar,
                system,
                header,
                &game_ids,
                romfile,
                extension,
                trash,
                delete,
                unattended_mode,
                relocating,
            )
            .await;
        }
        Some(CIA_EXTENSION) => {
            return import_cia(
                connection,
                progress_bar,
                system,
                &game_ids,
                romfile,
                trash,
                delete,
                unattended_mode,
                relocating,
            )
            .await;
        }
        Some(CHD_EXTENSION) => {
            import_chd_with_options(
                connection,
                progress_bar,
                system,
                &game_ids,
                romfile,
                trash,
                delete,
                unattended_mode,
                relocating,
            )
            .await?
        }
        Some(CSO_EXTENSION) => {
            import_cso(
                connection,
                progress_bar,
                system,
                &game_ids,
                romfile,
                trash,
                delete,
                unattended_mode,
                relocating,
            )
            .await?
        }
        Some(NSZ_EXTENSION) => {
            import_nsz(
                connection,
                progress_bar,
                system,
                &game_ids,
                romfile,
                trash,
                delete,
                unattended_mode,
                relocating,
            )
            .await?
        }
        Some(ORE_EXTENSION) => {
            import_ore(
                connection,
                progress_bar,
                system,
                &game_ids,
                romfile.as_ore()?,
                trash,
                delete,
                unattended_mode,
                relocating,
            )
            .await?
        }
        Some(RVZ_EXTENSION) => {
            import_rvz(
                connection,
                progress_bar,
                system,
                &game_ids,
                romfile,
                trash,
                delete,
                unattended_mode,
                relocating,
            )
            .await?
        }
        // a card's image behind a PSV or VCI header; a BlackFin dump, also
        // a .psv, is imported as it is
        Some(extension @ (PSV_EXTENSION | VCI_EXTENSION)) if romfile.clone().as_psv().is_ok() => {
            import_disc(
                connection,
                progress_bar,
                system,
                &game_ids,
                romfile.as_psv()?,
                extension,
                trash,
                delete,
                unattended_mode,
                relocating,
            )
            .await?
        }
        Some(WUX_EXTENSION) => {
            import_disc(
                connection,
                progress_bar,
                system,
                &game_ids,
                romfile.as_wux()?,
                WUX_EXTENSION,
                trash,
                delete,
                unattended_mode,
                relocating,
            )
            .await?
        }
        // only a lossless WUA, which knows the disc it holds
        Some(WUA_EXTENSION) if romfile.clone().as_wua().is_ok() => {
            import_disc(
                connection,
                progress_bar,
                system,
                &game_ids,
                romfile.as_wua()?,
                WUA_EXTENSION,
                trash,
                delete,
                unattended_mode,
                relocating,
            )
            .await?
        }
        Some(ZSO_EXTENSION) => {
            import_zso(
                connection,
                progress_bar,
                system,
                &game_ids,
                romfile,
                trash,
                delete,
                unattended_mode,
                relocating,
            )
            .await?
        }
        _ => {
            import_other_beside_sheet(
                connection,
                progress_bar,
                system,
                header,
                &game_ids,
                romfile,
                trash,
                delete,
                unattended_mode,
                relocating,
                sheet_games,
            )
            .await?
        }
    };
    Ok(match ids {
        Some([system_id, game_id]) => (HashSet::from([system_id]), HashSet::from([game_id])),
        None => Default::default(),
    })
}

/// Import an ORE, as the CD, title, set of ROMs or single image it holds.
#[allow(clippy::too_many_arguments)]
async fn import_ore(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    ore_romfile: OreRomfile,
    trash: bool,
    delete: bool,
    unattended_mode: UnattendedMode,
    relocating: bool,
) -> Result<Option<[i64; 2]>> {
    if ore_romfile.is_cd()? {
        import_ore_cd(
            connection,
            progress_bar,
            system,
            game_ids,
            ore_romfile,
            trash,
            delete,
            unattended_mode,
            relocating,
        )
        .await
    } else if ore_romfile.is_title()? {
        import_ore_title(
            connection,
            progress_bar,
            system,
            ore_romfile,
            unattended_mode,
            relocating,
        )
        .await
    } else if ore_romfile.is_set()? {
        import_ore_set(
            connection,
            progress_bar,
            system,
            game_ids,
            ore_romfile,
            unattended_mode,
            relocating,
        )
        .await
    } else {
        import_disc(
            connection,
            progress_bar,
            system,
            game_ids,
            ore_romfile,
            ORE_EXTENSION,
            trash,
            delete,
            unattended_mode,
            relocating,
        )
        .await
    }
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
    // each file's row committed the moment it lands: one transaction for them
    // all would roll the rows of files already moved back if a later one failed
    let moved: Result<()> = async {
        for (file_path, rom) in files {
            let mut transaction = begin_immediate_transaction(connection).await;
            let romfile = CommonRomfile::from_path(&file_path)?;
            let new_path = romfile
                .get_sorted_path(&mut transaction, &system, &game, &rom, &None, &None)
                .await?;
            if is_place_taken(&mut transaction, progress_bar, &romfile, &new_path).await? {
                continue;
            }
            if must_stay(
                &mut transaction,
                progress_bar,
                &romfile,
                &[&rom],
                &new_path,
                false,
            )
            .await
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
        }
        Ok(())
    }
    .await;
    if let Err(error) = moved {
        // the files moved before the failure are in: their game's completion
        // with them, which the caller only computes for an import that succeeds
        compute_system_completion(connection, progress_bar, &system).await?;
        return Err(error);
    }
    if path.as_ref().read_dir()?.next().is_none() {
        remove_directory(progress_bar, &path, false).await?;
    }

    Ok(Some([system.id, game.id]))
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

/// The games that the GDI sheet of a folder can be: one, unless nothing tells
/// which.
struct SheetGames {
    game_ids: Vec<i64>,
    /// What the sheet was matched by.
    hash_algorithm: HashAlgorithm,
    /// The library lacks the sheet: the game is imported for the first time.
    is_new: bool,
    /// The system searched, if one is given.
    system_id: Option<i64>,
    /// With `-u skip`, the ROMs of these games that the library lacked before.
    lacked_ids: HashSet<i64>,
}

/// The games that the only GDI sheet right in `folder` can be, imported or not:
/// games can list the same sheet, tracks and `IP.BIN`, so the folder's files are
/// then matched by [`match_sheet_file`] within the game found here. The folder's
/// other files tell those games apart, then the folder's name or the sheet's, then
/// which game still lacks a file. `None` when there is no such sheet or no set lists
/// it: a game of the sheet alone says nothing of the files beside it.
async fn find_sheet_games(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    folder: &Path,
    unattended_mode: UnattendedMode,
) -> Result<Option<SheetGames>> {
    let paths: Vec<PathBuf> = WalkDir::new(folder)
        .min_depth(1)
        .max_depth(1)
        .into_iter()
        .filter_map(|entry| Some(entry.ok()?.into_path()))
        .collect();
    let mut sheet_paths = paths
        .iter()
        .filter(|path| has_extension(path, GDI_EXTENSION) && path.is_file());
    let (Some(sheet_path), None) = (sheet_paths.next(), sheet_paths.next()) else {
        return Ok(None);
    };
    let sheet_romfile = CommonRomfile::from_path(sheet_path)?;
    let system_id = system.map(|system| system.id);
    let mut found = None;
    for hash_algorithm in HashAlgorithm::iter() {
        // importing it, next, tells of a sheet that can't be read
        let Ok((hash, size)) = sheet_romfile
            .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
            .await
        else {
            return Ok(None);
        };
        let mut sheets = find_roms_by_size_and_hash(connection, size, &hash, system_id).await;
        sheets.retain(|rom| has_extension(Path::new(&rom.name), GDI_EXTENSION));
        let ids: Vec<i64> = sheets.iter().map(|rom| rom.game_id).collect();
        let mut games: Vec<(Game, Vec<Rom>)> = vec![];
        for game in find_games_by_ids(connection, &ids).await {
            let roms = find_roms_by_game_id_no_parents(connection, game.id).await;
            if is_gdi_set(&roms) {
                games.push((game, roms));
            }
        }
        if !games.is_empty() {
            found = Some((sheets, games, hash_algorithm));
            break;
        }
    }
    let Some((sheets, mut games, hash_algorithm)) = found else {
        return Ok(None);
    };
    print_subheader(
        progress_bar,
        &format!(
            "Processing \"{}\"",
            folder.file_name().unwrap_or_default().to_string_lossy()
        ),
    );

    // a sheet the library uses is of the game it was imported for
    if let Some(romfile) = find_romfile_by_file(connection, system_id, sheet_path).await? {
        retain_any(&mut games, |_, roms| {
            roms.iter().any(|rom| rom.romfile_id == Some(romfile.id))
        });
    }
    let mut files: Vec<(bool, i64, &PathBuf)> = vec![];
    for path in paths.iter().filter(|path| *path != sheet_path) {
        let is_named = |rom: &Rom| {
            path.file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case(&rom.name))
        };
        if let Ok(metadata) = path.metadata()
            && metadata.is_file()
        {
            let is_unnamed = !games.iter().any(|(_, roms)| roms.iter().any(is_named));
            files.push((is_unnamed, metadata.len() as i64, path));
        }
    }
    // those with a name of the DAT first, as another game's can lie beside them; then by
    // size, as the last track of a disc is by far its largest file and seldom has to be read
    files.sort();
    for (_, size, path) in files {
        let hashes = |roms: &[Rom]| -> HashSet<_> {
            let roms = roms.iter().filter(|rom| rom.size == size);
            roms.map(|rom| (rom.crc.clone(), rom.md5.clone(), rom.sha1.clone()))
                .collect()
        };
        // a file of this size is in all of the games or in none: it can't tell
        let first = hashes(&games[0].1);
        if games.iter().all(|(_, roms)| hashes(roms) == first) {
            continue;
        }
        let romfile = CommonRomfile::from_path(path)?;
        if let Ok((hash, size)) = romfile
            .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
            .await
        {
            retain_any(&mut games, |_, roms| {
                roms.iter()
                    .any(|rom| compare_hash_and_size(rom, &hash, size, &hash_algorithm).is_ok())
            });
        }
    }
    let folder_name = folder.file_name().and_then(OsStr::to_str);
    for name in [folder_name, sheet_path.file_stem().and_then(OsStr::to_str)] {
        retain_any(&mut games, |game, _| Some(game.name.as_str()) == name);
    }
    let is_incomplete = |roms: &[Rom]| roms.iter().any(|rom| rom.romfile_id.is_none());
    retain_any(&mut games, |_, roms| is_incomplete(roms));
    if !games.iter().any(|(_, roms)| is_incomplete(roms)) {
        // any of them has all the files
        games.truncate(1);
    }

    if games.len() > 1 {
        // a game that has the sheet was imported from another folder: which of
        // them a file is for can't be told, whatever the unattended mode
        let mut options = vec![];
        for (game, _) in &games {
            let is_missing = |rom: &&Rom| rom.game_id == game.id && rom.romfile_id.is_none();
            if let Some(sheet) = sheets.iter().find(is_missing) {
                let system = find_system_by_id(connection, game.system_id).await;
                options.push((game.id, game.name.clone(), sheet.name.clone(), system.name));
            }
        }
        let choice = match unattended_mode {
            _ if options.is_empty() => None,
            UnattendedMode::Skip => None,
            UnattendedMode::First => {
                let folder_name = folder_name.unwrap_or_default().to_lowercase();
                let similarity = |name: &str| jaro_winkler(&folder_name, &name.to_lowercase());
                options.sort_by(|a, b| similarity(&b.1).total_cmp(&similarity(&a.1)));
                Some(options.swap_remove(0))
            }
            UnattendedMode::None => prompt_for_roms(&mut options, |(_, game, sheet, system)| {
                format!("{sheet} ({game}) [{system}]")
            })?,
        };
        if let Some((game_id, ..)) = choice {
            games.retain(|(game, _)| game.id == game_id);
        }
    }

    if let [(game, _)] = games.as_slice() {
        print_success(progress_bar, &format!("Matches \"{}\"", game.name));
    }
    let game_ids: Vec<i64> = games.iter().map(|(game, _)| game.id).collect();
    let roms = games.iter().flat_map(|(_, roms)| roms);
    let is_skipping = unattended_mode == UnattendedMode::Skip;
    let lacked = roms.filter(|rom| is_skipping && rom.romfile_id.is_none());
    Ok(Some(SheetGames {
        system_id,
        lacked_ids: lacked.map(|rom| rom.id).collect(),
        is_new: sheets
            .iter()
            .any(|rom| game_ids == [rom.game_id] && rom.romfile_id.is_none()),
        game_ids,
        hash_algorithm,
    }))
}

/// Keep the `games` that `is_kept` says, or all when it says none.
fn retain_any(games: &mut Vec<(Game, Vec<Rom>)>, is_kept: impl Fn(&Game, &[Rom]) -> bool) {
    if games.iter().any(|(game, roms)| is_kept(game, roms)) {
        games.retain(|(game, roms)| is_kept(game, roms));
    }
}

/// What the file of this name, size and hash is in the game of its folder's
/// sheet. `None` when that game has no use for it: it can still be another's. But
/// when the library has the sheet already, the files that the game has are left
/// where they are: matched like any other, those that games share would each go
/// to one that lacks them. A folder's second copy of a file is left too when another
/// game lacks it and nobody can be asked: nothing tells that it is that game's.
async fn match_sheet_file(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    sheet_games: &SheetGames,
    name: Option<&str>,
    size: u64,
    hash: &str,
) -> Option<MatchResult> {
    let mut roms = vec![];
    for game_id in &sheet_games.game_ids {
        roms.extend(find_roms_by_game_id_no_parents(connection, *game_id).await);
    }
    roms.retain(|rom| compare_hash_and_size(rom, hash, size, &sheet_games.hash_algorithm).is_ok());
    let is_listed = !roms.is_empty();
    let is_copy = (roms.iter()).any(|rom| sheet_games.lacked_ids.contains(&rom.id));
    let is_ambiguous = is_copy
        && find_roms_by_size_and_hash(connection, size, hash, sheet_games.system_id)
            .await
            .iter()
            .any(|rom| rom.romfile_id.is_none());
    roms.retain(|rom| rom.romfile_id.is_none());
    let mut match_result = MatchResult {
        state: MatchState::Skipped,
        system: None,
        game: None,
        rom: None,
        hash_algorithm: None,
        hash: None,
    };
    match sheet_games.game_ids.as_slice() {
        _ if !is_listed => return None,
        [game_id] if !roms.is_empty() => {
            let index = roms.iter().position(|rom| Some(rom.name.as_str()) == name);
            let rom = roms.swap_remove(index.unwrap_or(0));
            print_success(progress_bar, &format!("Matches \"{}\"", rom.name));
            let game = find_game_by_id(connection, *game_id).await;
            match_result.state = MatchState::Valid;
            match_result.system = Some(find_system_by_id(connection, game.system_id).await);
            match_result.game = Some(game);
            match_result.rom = Some(rom);
        }
        [_] if sheet_games.is_new && !is_ambiguous => return None,
        [_] if !sheet_games.is_new => {
            print_skip(progress_bar, "Already imported");
            note_present();
        }
        _ => {
            print_warning(progress_bar, "Multiple matches, skipping");
            note_needs_choice();
        }
    }
    Some(match_result)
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
    relocating: bool,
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
    if is_taken(progress_bar, &ore_romfile.romfile, &new_ore_path)
        || must_stay(
            connection,
            progress_bar,
            &ore_romfile.romfile,
            &roms,
            &new_ore_path,
            relocating,
        )
        .await
    {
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
    relocating: bool,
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
        note_failure("it holds other than one whole game");
        print_skip(
            progress_bar,
            &format!(
                "\"{}\" holds other than one whole game, leaving it",
                ore_romfile.romfile
            ),
        );
        return Ok(None);
    }
    let roms: Vec<&Rom> = matched.iter().map(|(rom, ..)| rom).collect();
    let system_directory = get_system_directory(connection, system).await?;
    let new_ore_path = system_directory.join(format!("{}.{}", game.name, ORE_EXTENSION));
    if is_taken(progress_bar, &ore_romfile.romfile, &new_ore_path)
        || must_stay(
            connection,
            progress_bar,
            &ore_romfile.romfile,
            &roms,
            &new_ore_path,
            relocating,
        )
        .await
    {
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
    let ticket = CommonRomfile::from_path(&ticket_path)?;
    let (sha1, size) = ticket
        .get_hash_and_size(connection, progress_bar, 1, 1, &HashAlgorithm::Sha1)
        .await?;
    if !find_roms_without_romfile_by_size_and_sha1(connection, size, &sha1, None, &[], None)
        .await
        .is_empty()
        || count_roms_with_romfile_by_size_and_sha1(connection, size, &sha1, None).await > 0
        // the imported ticket of this title, altered since
        || is_used_file(connection, progress_bar, &ticket, Some(&sha1)).await?
    {
        return Ok(());
    }
    store_ticket(connection, progress_bar, &ticket_path, tmd.title_id).await
}

/// The ROM of the game `parent_id` that the file at `path` of a JB folder is,
/// told from its hash, then its name.
async fn find_jb_rom(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    path: &Path,
    size: u64,
    md5: &str,
    parent_id: i64,
    unattended_mode: UnattendedMode,
) -> Result<Option<Rom>> {
    let mut roms =
        find_roms_without_romfile_by_size_and_md5_and_parent_id(connection, size, md5, parent_id)
            .await;

    if roms.is_empty() {
        if count_roms_with_romfile_by_size_and_md5_and_parent_id(connection, size, md5, parent_id)
            .await
            > 0
        {
            print_skip(progress_bar, "Already imported");
        } else {
            print_warning(progress_bar, "No match");
        }
        return Ok(None);
    }

    // select the only rom, or the first that matches the file name;
    // the name is only a hint: a lossy form matches nothing extra,
    // the hash matched already
    let index = match roms.len() {
        1 => Some(0),
        _ => roms
            .iter()
            .position(|rom| path.to_string_lossy().ends_with(&rom.name)),
    };
    if let Some(index) = index {
        let rom = roms.swap_remove(index);
        print_success(progress_bar, &format!("Matches \"{}\"", rom.name));
        return Ok(Some(rom));
    }

    // Either unattended mode takes the closest name rather than
    // asking: nobody is there to answer, and inside a jukebox
    // folder the file name is the only thing to go on.
    if unattended_mode != UnattendedMode::None {
        // order roms by similarity to the file name, the closest first;
        // the lossy form is a hint only, the hash matched already
        let file_name = path.file_name().unwrap().to_string_lossy().to_lowercase();
        roms.sort_by(|a, b| {
            let a_similarity = jaro_winkler(&file_name, &a.name.to_lowercase());
            let b_similarity = jaro_winkler(&file_name, &b.name.to_lowercase());
            b_similarity.partial_cmp(&a_similarity).unwrap()
        });
        return Ok(Some(roms.swap_remove(0)));
    }

    let chosen = prompt_for_rom(&roms, None)?.map(|rom| rom.id);
    Ok(roms.into_iter().find(|rom| Some(rom.id) == chosen))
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
        note_present();
        return Ok(system.id);
    }

    let mut transaction = begin_transaction(connection).await;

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
    note_match(&sfb_match_result);
    if sfb_match_result.state != MatchState::Valid {
        // TODO: implement sensible trashing or deleting
        commit_transaction(transaction).await;
        return Ok(system.id);
    }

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
                .get_hash_and_size(&mut transaction, progress_bar, 1, 1, &HashAlgorithm::Md5)
                .await?;

            let rom = find_jb_rom(
                &mut transaction,
                progress_bar,
                entry.path(),
                size,
                &md5,
                sfb_rom.parent_id.unwrap(),
                unattended_mode,
            )
            .await?;
            if let Some(rom) = &rom {
                // the system update, kept once for every JB folder listing it
                if rom.name == ird_rs::UPDATE_PATH {
                    ps3::place_update(
                        &mut transaction,
                        progress_bar,
                        system,
                        entry.path(),
                        size,
                        &md5,
                        false,
                    )
                    .await?;
                    continue;
                }

                // put JB files in subdirectories
                let new_path = system_directory.join(&game.name).join(&rom.name);

                if is_place_taken(&mut transaction, progress_bar, &original_romfile, &new_path)
                    .await?
                {
                    continue;
                }
                if must_stay(
                    &mut transaction,
                    progress_bar,
                    &original_romfile,
                    &[rom],
                    &new_path,
                    false,
                )
                .await
                {
                    continue;
                }

                rename_file(progress_bar, &entry.path(), &new_path, false).await?;

                create_or_update_romfile(
                    &mut transaction,
                    progress_bar,
                    &new_path,
                    &[rom],
                    Some(system.id),
                )
                .await?;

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

    commit_transaction(transaction).await;

    Ok(system.id)
}

/// The hash and size of a member of an archive, without its header if the
/// system's files have one.
async fn hash_archive_member(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    member: &archive::ArchiveRomfile,
    header: &Option<Header>,
    tmp_directory: &Path,
    hash_algorithm: &HashAlgorithm,
) -> Result<(String, u64)> {
    let Some(header) = header else {
        return member
            .get_hash_and_size(connection, progress_bar, 1, 1, hash_algorithm)
            .await;
    };
    let romfile = member.to_common(progress_bar, &tmp_directory).await?;
    let hash_and_size = romfile
        .get_headered_hash_and_size(connection, progress_bar, header, 1, 1, hash_algorithm)
        .await?;
    romfile.delete(progress_bar, true).await?;
    Ok(hash_and_size)
}

/// Where an archive of all the `roms` of `game` goes: under the name of its
/// only ROM, or the game's.
fn archive_path(
    system_directory: &Path,
    system: &System,
    game: &Game,
    roms: &[&Rom],
    romfile_extension: &str,
) -> PathBuf {
    if let [rom] = roms
        && !system.arcade
        && !PS3_EXTENSIONS
            .iter()
            .any(|extension| has_extension(Path::new(&rom.name), extension))
    {
        return system_directory
            .join(&rom.name)
            .with_extension(romfile_extension);
    }
    system_directory.join(format!("{}.{}", game.name, romfile_extension))
}

/// Import a member of an archive as a file of its own. False when another file
/// has its place, which is reported.
async fn extract_archive_member(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    member: &archive::ArchiveRomfile,
    rom: &Rom,
    game: &Game,
    system: &System,
    tmp_directory: &Path,
) -> Result<bool> {
    let original_romfile = member.to_common(progress_bar, &tmp_directory).await?;

    let system_directory = get_system_directory(connection, system).await?;

    // put arcade roms, JB folders and GDI sets in subdirectories
    let new_path = if find_gdi_rom(connection, game.id).await.is_some() {
        original_romfile
            .get_sorted_path(connection, system, game, rom, &None, &None)
            .await?
    } else if system.arcade || (game.jbfolder && rom.parent_id.is_some()) {
        let game = find_game_by_id(connection, rom.game_id).await;
        system_directory.join(game.name).join(&rom.name)
    } else {
        system_directory.join(&rom.name)
    };

    if is_place_taken(connection, progress_bar, &original_romfile, &new_path).await? {
        return Ok(false);
    }

    rename_file(progress_bar, &original_romfile.path, &new_path, false).await?;

    create_or_update_romfile(connection, progress_bar, &new_path, &[rom], Some(system.id)).await?;
    Ok(true)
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
    relocating: bool,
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
        note_member(&archive_romfile.path);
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
            let (hash, size) = hash_archive_member(
                connection,
                progress_bar,
                &archive_romfile,
                header,
                tmp_directory.path(),
                hash_algorithm,
            )
            .await?;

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
        if invalid_match_results.len() == hash_algorithms.len() {
            print_warning(progress_bar, "No match");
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

    // beside a duplicate, an archive may hold the only copy of a file the library lacks, or one
    // that was skipped: it goes only when it holds neither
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

            let roms: Vec<&Rom> = roms_games_systems_archive_romfiles
                .iter()
                .map(|(rom, _, _, _)| rom)
                .collect();
            let new_path = archive_path(&system_directory, system, game, &roms, romfile_extension);
            if is_place_taken(connection, progress_bar, &romfile, &new_path).await? {
                return Ok((HashSet::new(), HashSet::new()));
            }
            if must_stay(
                connection,
                progress_bar,
                &romfile,
                &roms,
                &new_path,
                relocating,
            )
            .await
            {
                return Ok((HashSet::new(), HashSet::new()));
            }

            for (rom, _game, _system, archive_romfile) in &roms_games_systems_archive_romfiles {
                if archive_romfile.path != rom.name {
                    archive_romfile.rename_file(progress_bar, &rom.name).await?;
                }
            }

            romfile.rename(progress_bar, &new_path, false).await?;

            create_or_update_romfile(connection, progress_bar, &new_path, &roms, Some(system.id))
                .await?;

            return Ok((new_system_ids, new_game_ids));
        }
    }

    // all other cases
    let matched_count = roms_games_systems_archive_romfiles.len();
    let mut extracted_count = 0;
    // a game none of whose files is extracted is not imported
    new_system_ids.clear();
    new_game_ids.clear();
    for (rom, game, system, archive_romfile) in roms_games_systems_archive_romfiles {
        let extracted = extract_archive_member(
            connection,
            progress_bar,
            &archive_romfile,
            &rom,
            &game,
            &system,
            tmp_directory.path(),
        )
        .await?;
        if extracted {
            extracted_count += 1;
            new_system_ids.insert(system.id);
            new_game_ids.insert(game.id);
        }
    }

    // an archive being relocated has no row anymore, and may hold the only copy
    // of what was not extracted: no game's file, it goes to the trash
    if relocating {
        return Ok((HashSet::new(), HashSet::new()));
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
    let system_id = system.map(|system| system.id);
    let mut roms =
        find_roms_without_romfile_by_size_and_sha1(connection, 0, chd_sha1, system_id, &[], None)
            .await;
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

/// Whether an imported ROM's row, in any system, leads to this CHD, as
/// [`is_used_file`] tells for any file. The SHA-1s in its header also find the
/// row of one whose size and name have both changed.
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
    Ok(is_any_romfile_at(connection, &romfiles, path).await)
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
    let match_result = find_rom_by_size_and_hash(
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
    is_disk: bool,
) -> Result<bool> {
    if is_imported_file && !is_own_place(&chd_romfile.romfile.path, new_chd_path) {
        print_skip(progress_bar, "Already imported");
        note_present();
        return Ok(false);
    }
    if is_disk && is_disk_chd_path_taken(progress_bar, &chd_romfile.romfile, new_chd_path) {
        return Ok(false);
    }
    if !is_disk
        && is_place_taken(connection, progress_bar, &chd_romfile.romfile, new_chd_path).await?
    {
        return Ok(false);
    }

    chd_romfile
        .romfile
        .rename(progress_bar, &new_chd_path, false)
        .await?;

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
/// `content_sizes` are those its ROMs can have, or empty when they are unknown.
#[allow(clippy::too_many_arguments)]
async fn discard_chd(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    chd_romfile: &ChdRomfile,
    is_imported_file: bool,
    trash: bool,
    delete: bool,
    content_sizes: &[u64],
    discard: ChdDiscard<'_>,
) -> Result<()> {
    // the size and name of a row may no longer be its file's, but recompressing a CHD leaves its
    // contents alone: only the rows of ROMs of their sizes are compared, which reads the disk. A
    // disk's ROM has no size, and is only found by the SHA-1 an uncompressed CHD does not record
    let is_imported_file = is_imported_file
        || if trash || delete {
            let content_sizes = if chd_romfile.chd_sha1.is_empty() {
                &[]
            } else {
                content_sizes
            };
            let romfiles = find_linked_chd_romfiles(connection, content_sizes).await;
            is_any_romfile_at(connection, &romfiles, &chd_romfile.romfile.path).await
        } else {
            false
        };
    if is_imported_file {
        if !matches!(discard, ChdDiscard::Duplicate(_)) {
            print_skip(progress_bar, "Already imported");
        }
        note_present();
        return Ok(());
    }
    let disk_duplicate;
    let no_match;
    let match_result = match discard {
        ChdDiscard::DiskDuplicate => {
            print_skip(progress_bar, "Already imported");
            note_present();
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

/// What the tracks of a CD's CHD, extracted one way, match.
struct ChdTrackMatches {
    matched: Vec<(Rom, Game, System)>,
    track_count: usize,
    saw_unknown_track: bool,
    /// The user or the unattended mode chose to leave a track be: the CHD is
    /// left too, and the tracks after that one were not matched
    is_skipped: bool,
}

impl ChdTrackMatches {
    /// The game that all the tracks are of, if they are of one.
    fn single_game(&self) -> Option<(&Game, &System)> {
        let (_, game, system) = self.matched.first()?;
        (self.matched.len() == self.track_count
            && self.matched.iter().all(|(_, other, _)| other.id == game.id))
        .then_some((game, system))
    }
}

async fn match_chd_tracks(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    chd_romfile: &ChdRomfile,
    track_romfiles: &[CommonRomfile],
    unattended_mode: UnattendedMode,
) -> Result<ChdTrackMatches> {
    let mut track_matches = ChdTrackMatches {
        matched: vec![],
        track_count: track_romfiles.len(),
        saw_unknown_track: false,
        is_skipped: false,
    };
    let mut new_game_ids: HashSet<i64> = HashSet::new();
    for track_romfile in track_romfiles {
        let mut is_unknown = true;
        // reversed so SHA1 is tried first
        for hash_algorithm in HashAlgorithm::iter().rev() {
            let (hash, size) = track_romfile
                .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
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
                &track_matches
                    .matched
                    .iter()
                    .map(|(rom, _, _)| rom.id)
                    .collect::<Vec<i64>>(),
                &[chd_romfile
                    .romfile
                    .path
                    .file_stem()
                    .unwrap()
                    .to_str()
                    .unwrap()],
                chd_romfile.romfile.path.file_name().unwrap().to_str(),
                &hash_algorithm,
                unattended_mode,
            )
            .await?;
            match match_result.state {
                MatchState::Valid => {
                    let system = match_result.system.unwrap();
                    let game = match_result.game.unwrap();
                    let rom = match_result.rom.unwrap();
                    new_game_ids.insert(game.id);
                    track_matches.matched.push((rom, game, system));
                    is_unknown = false;
                    break;
                }
                MatchState::Duplicate => {
                    is_unknown = false;
                    break;
                }
                // its other hashes may match: a DAT need not list all three
                MatchState::Invalid => {}
                MatchState::Skipped => {
                    track_matches.is_skipped = true;
                    return Ok(track_matches);
                }
            }
        }
        track_matches.saw_unknown_track |= is_unknown;
    }
    Ok(track_matches)
}

/// The sizes that ROMs can have whose contents are these tracks.
async fn get_content_sizes(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    track_romfiles: &[CommonRomfile],
) -> Result<Vec<u64>> {
    let mut content_sizes = vec![];
    for track_romfile in track_romfiles {
        content_sizes.push(track_romfile.get_size(connection, progress_bar).await?);
    }
    // a DAT may list the whole disc as one BIN
    content_sizes.push(content_sizes.iter().sum());
    Ok(content_sizes)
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
    let chd_romfile = romfile.as_chd().await?;
    // a file being relocated has lost its row, and follows its game whatever other row leads to it
    let is_imported_file =
        !relocating && is_imported_chd(connection, progress_bar, &chd_romfile).await?;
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
            import_cd_chd(
                connection,
                progress_bar,
                system,
                game_ids,
                &chd_romfile,
                is_imported_file,
                disk_duplicate,
                trash,
                delete,
                unattended_mode,
                relocating,
            )
            .await
        }
        ChdType::Dvd | ChdType::Hd | ChdType::Ld => {
            import_image_chd(
                connection,
                progress_bar,
                system,
                game_ids,
                &chd_romfile,
                is_imported_file,
                disk_duplicate,
                trash,
                delete,
                unattended_mode,
            )
            .await
        }
    }
}

/// Import the CHD of a CD, its tracks matched as CUE/BIN, then as a GDI set's.
/// `disk_duplicate` is whether it is a copy of an imported disk.
#[allow(clippy::too_many_arguments)]
async fn import_cd_chd(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    chd_romfile: &ChdRomfile,
    is_imported_file: bool,
    disk_duplicate: bool,
    trash: bool,
    delete: bool,
    unattended_mode: UnattendedMode,
    relocating: bool,
) -> Result<Option<[i64; 2]>> {
    // a delta away from its parent's CHD can't be extracted to match its image
    let is_lone_delta = chd_romfile.parent_sha1.is_some() && chd_romfile.parent_romfile.is_none();
    if is_lone_delta && (disk_duplicate || is_imported_file) {
        discard_chd(
            connection,
            progress_bar,
            chd_romfile,
            is_imported_file,
            trash,
            delete,
            &[],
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
        chd_romfile,
        &cue_bin_romfile.bin_romfiles,
        unattended_mode,
    )
    .await?;
    let mut content_sizes =
        get_content_sizes(connection, progress_bar, &cue_bin_romfile.bin_romfiles).await?;
    // dropped before the next extraction: a disc is large
    drop(tmp_directory);

    // the CHD of a GDI set can extract to other tracks as CUE/BIN than the set's
    let tries_gdi = track_matches.saw_unknown_track && chd_romfile.is_gdrom().await?;
    let mut is_track_missing = false;
    if tries_gdi {
        let was_skipped = track_matches.is_skipped;
        is_track_missing = !track_matches.matched.is_empty();
        let tmp_directory = create_tmp_directory(connection).await?;
        let track_romfiles = match chd_romfile
            .to_tracks(progress_bar, &tmp_directory.path(), GDI_EXTENSION)
            .await
        {
            Ok(track_romfiles) => track_romfiles,
            // nothing tells what it holds, so it is no file to trash or delete
            Err(error) => {
                print_error(progress_bar, &format!("{error:#}"));
                print_skip(progress_bar, "Its GDI tracks can't be read, leaving it");
                note_failure("its GDI tracks can't be read");
                return Ok(None);
            }
        };
        track_matches = match_chd_tracks(
            connection,
            progress_bar,
            system,
            game_ids,
            chd_romfile,
            &track_romfiles,
            unattended_mode,
        )
        .await?;
        track_matches.is_skipped |= was_skipped;
        is_track_missing |= !track_matches.matched.is_empty();
        content_sizes.extend(get_content_sizes(connection, progress_bar, &track_romfiles).await?);
    }

    if let Some((game, system)) = track_matches.single_game()
        // check-roms reads the CHD of a game without a sheet as CUE/BIN, and would trash it
        && (!tries_gdi || find_gdi_rom(connection, game.id).await.is_some())
    {
        let roms: Vec<&Rom> = track_matches
            .matched
            .iter()
            .map(|(rom, _, _)| rom)
            .collect();
        let system_directory = get_system_directory(connection, system).await?;
        let new_chd_path = system_directory.join(format!("{}.{}", game.name, CHD_EXTENSION));
        // is_imported_file misses a CD whose row has another name and size
        if must_stay(
            connection,
            progress_bar,
            &chd_romfile.romfile,
            &roms,
            &new_chd_path,
            relocating,
        )
        .await
        {
            return Ok(None);
        }
        let placed = place_chd(
            connection,
            progress_bar,
            chd_romfile,
            is_imported_file,
            &new_chd_path,
            &roms,
            system,
            false,
        )
        .await?;
        return Ok(placed.then_some([system.id, game.id]));
    }
    if track_matches.is_skipped {
        return Ok(None);
    }
    // whichever way its tracks were cut, a GD-ROM's CHD may hold their only copy, unless
    // the library has it as a disk
    if is_track_missing && !disk_duplicate {
        print_warning(progress_bar, "No match");
        print_skip(
            progress_bar,
            "Some of its tracks match ROMs not imported yet",
        );
        return Ok(None);
    }
    if track_matches.saw_unknown_track || (tries_gdi && disk_duplicate) {
        discard_chd(
            connection,
            progress_bar,
            chd_romfile,
            is_imported_file,
            trash,
            delete,
            &content_sizes,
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

/// Import the CHD of a DVD, hard disk or LaserDisc, matched by its image.
/// `disk_duplicate` is whether it is a copy of an imported disk.
#[allow(clippy::too_many_arguments)]
async fn import_image_chd(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    game_ids: &HashSet<i64>,
    chd_romfile: &ChdRomfile,
    is_imported_file: bool,
    disk_duplicate: bool,
    trash: bool,
    delete: bool,
    unattended_mode: UnattendedMode,
) -> Result<Option<[i64; 2]>> {
    // a delta away from its parent's CHD can't be extracted to match its image
    let is_lone_delta = chd_romfile.parent_sha1.is_some() && chd_romfile.parent_romfile.is_none();
    let content_sizes: &[u64] = match &chd_romfile.size {
        0 => &[],
        size => std::slice::from_ref(size),
    };
    // a copy of an imported disk is matched by the data SHA-1 in its header alone: the
    // other hashes would extract the whole image of what is almost always a duplicate
    let hash_algorithms: Vec<HashAlgorithm> =
        if !disk_duplicate && !(is_lone_delta && is_imported_file) {
            // reversed so SHA1 is tried first
            HashAlgorithm::iter().rev().collect()
        } else if chd_romfile.sha1.is_empty() || chd_romfile.size == 0 {
            discard_chd(
                connection,
                progress_bar,
                chd_romfile,
                is_imported_file,
                trash,
                delete,
                content_sizes,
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
        let match_result = find_rom_by_size_and_hash(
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
                let new_chd_path = chd_destination_path(&system_directory, &system, &game, &rom);
                let placed = place_chd(
                    connection,
                    progress_bar,
                    chd_romfile,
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
                    chd_romfile,
                    is_imported_file,
                    trash,
                    delete,
                    content_sizes,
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
            chd_romfile,
            is_imported_file,
            trash,
            delete,
            content_sizes,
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
    relocating: bool,
) -> Result<(HashSet<i64>, HashSet<i64>)> {
    let tmp_directory = create_tmp_directory(connection).await?;
    let cia_infos = cia::parse_cia(progress_bar, &romfile.path).await?;

    let mut match_results_cia_infos: Vec<(MatchResult, &cia::ArchiveInfo)> = vec![];
    let mut new_system_ids: HashSet<i64> = HashSet::new();
    let mut new_game_ids: HashSet<i64> = HashSet::new();

    let extracted_files =
        cia::extract_files_from_cia(progress_bar, &romfile.path, &tmp_directory.path()).await?;

    let mut saw_unknown_file = false;
    let mut duplicate_match_results: Vec<MatchResult> = vec![];
    for (cia_info, extracted_path) in cia_infos.iter().zip(extracted_files) {
        note_member(&cia_info.path);
        print_action(
            progress_bar,
            &format!(
                "Processing \"{} ({})\"",
                cia_info.path,
                romfile.path.file_name().unwrap().to_string_lossy()
            ),
        );

        let extracted_romfile = CommonRomfile::from_path(&extracted_path)?;
        let mut is_unknown = true;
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
                    is_unknown = false;
                    break;
                }
                MatchState::Duplicate => {
                    duplicate_match_results.push(match_result);
                    is_unknown = false;
                    break;
                }
                // its other hashes may match: a DAT need not list all three
                MatchState::Invalid => {}
                // the user or the unattended mode already chose to leave the file be
                MatchState::Skipped => return Ok((HashSet::new(), HashSet::new())),
            }
        }
        if is_unknown {
            print_warning(progress_bar, "No match");
        }
        saw_unknown_file |= is_unknown;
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
            if is_place_taken(connection, progress_bar, &romfile, &new_path).await? {
                return Ok((HashSet::new(), HashSet::new()));
            }
            if must_stay(
                connection,
                progress_bar,
                &romfile,
                &roms,
                &new_path,
                relocating,
            )
            .await
            {
                return Ok((HashSet::new(), HashSet::new()));
            }

            romfile.rename(progress_bar, &new_path, false).await?;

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
    } else if saw_unknown_file {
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
    relocating: bool,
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
                if is_place_taken(connection, progress_bar, &cso_romfile.romfile, &new_path).await?
                {
                    return Ok(None);
                }
                if must_stay(
                    connection,
                    progress_bar,
                    &cso_romfile.romfile,
                    &[&rom],
                    &new_path,
                    relocating,
                )
                .await
                {
                    return Ok(None);
                }
                cso_romfile
                    .romfile
                    .rename(progress_bar, &new_path, false)
                    .await?;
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
        print_warning(progress_bar, "No match");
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
    relocating: bool,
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
                if is_place_taken(
                    connection,
                    progress_bar,
                    &nsz_romfile.romfile,
                    &new_nsz_path,
                )
                .await?
                {
                    return Ok(None);
                }
                if must_stay(
                    connection,
                    progress_bar,
                    &nsz_romfile.romfile,
                    &[&rom],
                    &new_nsz_path,
                    relocating,
                )
                .await
                {
                    return Ok(None);
                }
                nsz_romfile
                    .romfile
                    .rename(progress_bar, &new_nsz_path, false)
                    .await?;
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
        print_warning(progress_bar, "No match");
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
    relocating: bool,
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
        let mut is_unknown = true;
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
                    is_unknown = false;
                    break;
                }
                MatchState::Duplicate => {
                    is_unknown = false;
                    break;
                }
                // its other hashes may match: a DAT need not list all three
                MatchState::Invalid => {}
                // the user or the unattended mode already chose to leave the file be
                MatchState::Skipped => return Ok(None),
            }
        }
        // a cue sheet unlike the DAT's still leaves its tracks
        invalid |= is_unknown && index > 0;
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
        let roms: Vec<&Rom> = matches.iter().map(|(rom, _, _)| rom).collect();
        let system_directory = get_system_directory(connection, system).await?;
        let new_ore_path = system_directory.join(format!("{}.{}", game.name, ORE_EXTENSION));
        if is_taken(progress_bar, &ore_romfile.romfile, &new_ore_path)
            || must_stay(
                connection,
                progress_bar,
                &ore_romfile.romfile,
                &roms,
                &new_ore_path,
                relocating,
            )
            .await
        {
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
    relocating: bool,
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
                if is_place_taken(
                    connection,
                    progress_bar,
                    &rvz_romfile.romfile,
                    &new_rvz_path,
                )
                .await?
                {
                    return Ok(None);
                }
                if must_stay(
                    connection,
                    progress_bar,
                    &rvz_romfile.romfile,
                    &[&rom],
                    &new_rvz_path,
                    relocating,
                )
                .await
                {
                    return Ok(None);
                }
                rvz_romfile
                    .romfile
                    .rename(progress_bar, &new_rvz_path, false)
                    .await?;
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
        print_warning(progress_bar, "No match");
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
/// lossless WUA or an ORE. A PS Vita card's dump, loose or in its ORE, is
/// matched by its image first, as No-Intro lists it, then whole.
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
    relocating: bool,
) -> Result<Option<[i64; 2]>> {
    // what the file is trashed or deleted for, once nothing takes it
    let mut rejected: Option<MatchResult> = None;
    for (is_whole, hash_algorithm) in [false, true]
        .into_iter()
        .flat_map(|is_whole| HashAlgorithm::iter().map(move |algorithm| (is_whole, algorithm)))
    {
        let is_duplicate = rejected
            .as_ref()
            .is_some_and(|rejected| rejected.state == MatchState::Duplicate);
        if is_duplicate && !is_whole {
            continue;
        }
        let (hash, size) = if is_whole {
            let Some(hash_and_size) = wux_romfile
                .get_whole_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
                .await?
            else {
                break;
            };
            hash_and_size
        } else {
            wux_romfile
                .get_hash_and_size(connection, progress_bar, 1, 1, &hash_algorithm)
                .await?
        };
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
                let new_wux_path = if is_whole && extension != ORE_EXTENSION {
                    // a loose dump is its ROM, so it is named as `--as-is` names it
                    wux_romfile
                        .romfile()
                        .get_sorted_path(connection, &system, &game, &rom, &None, &None)
                        .await?
                } else {
                    get_system_directory(connection, &system)
                        .await?
                        .join(&rom.name)
                        .with_extension(extension)
                };
                if is_place_taken(
                    connection,
                    progress_bar,
                    wux_romfile.romfile(),
                    &new_wux_path,
                )
                .await?
                {
                    return Ok(None);
                }
                if must_stay(
                    connection,
                    progress_bar,
                    wux_romfile.romfile(),
                    &[&rom],
                    &new_wux_path,
                    relocating,
                )
                .await
                {
                    return Ok(None);
                }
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
            // another DAT can list the whole dump of an image already imported, and lack it
            MatchState::Duplicate => {
                // matched whole, its image's row would no longer be found by the hash
                if !is_whole
                    && !relocating
                    && is_used_file(
                        connection,
                        progress_bar,
                        wux_romfile.romfile(),
                        match_result.hash.as_deref(),
                    )
                    .await?
                {
                    return Ok(None);
                }
                rejected = Some(match_result);
                if is_whole {
                    break;
                }
            }
            MatchState::Invalid => {
                rejected.get_or_insert(match_result);
            }
            // the user or the unattended mode already chose to leave the file be
            MatchState::Skipped => {
                rejected = None;
                break;
            }
        }
    }
    if let Some(rejected) = rejected {
        if rejected.state == MatchState::Invalid {
            print_warning(progress_bar, "No match");
        }
        trash_or_delete_romfile(
            connection,
            progress_bar,
            wux_romfile.romfile(),
            trash,
            delete,
            &rejected,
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
    relocating: bool,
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
                if is_place_taken(
                    connection,
                    progress_bar,
                    &zso_romfile.romfile,
                    &new_zso_path,
                )
                .await?
                {
                    return Ok(None);
                }
                if must_stay(
                    connection,
                    progress_bar,
                    &zso_romfile.romfile,
                    &[&rom],
                    &new_zso_path,
                    relocating,
                )
                .await
                {
                    return Ok(None);
                }
                zso_romfile
                    .romfile
                    .rename(progress_bar, &new_zso_path, false)
                    .await?;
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
        print_warning(progress_bar, "No match");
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

/// The CD ORE holding a game's tracks, and its romfile's id, unless a ROM's cue
/// sheet is already in it: the ORE holds one, which another would replace.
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
        let holds_sheet_of_a_rom = find_roms_by_romfile_id(connection, romfile.id)
            .await
            .iter()
            .any(|rom| has_extension(Path::new(&rom.name), CUE_EXTENSION));
        if holds_sheet_of_a_rom {
            continue;
        }
        let ore_romfile = romfile.as_common(connection).await?.as_ore()?;
        if ore_romfile.is_cd()? {
            return Ok(Some((romfile.id, ore_romfile)));
        }
    }
    Ok(None)
}

/// Whether a cue sheet of the same game other than `sheet` has no file.
async fn is_another_sheet_missing(connection: &mut SqliteConnection, sheet: &Rom) -> bool {
    find_roms_without_romfile_by_game_ids(connection, &[sheet.game_id])
        .await
        .iter()
        .any(|rom| rom.id != sheet.id && has_extension(Path::new(&rom.name), CUE_EXTENSION))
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
    relocating: bool,
) -> Result<Option<[i64; 2]>> {
    import_other_beside_sheet(
        connection,
        progress_bar,
        system,
        header,
        game_ids,
        romfile,
        trash,
        delete,
        unattended_mode,
        relocating,
        None,
    )
    .await
}

/// [`import_other`] for a file of a folder whose GDI sheet can be that of
/// `sheet_games`.
#[allow(clippy::too_many_arguments)]
async fn import_other_beside_sheet(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &Option<&System>,
    header: &Option<Header>,
    game_ids: &HashSet<i64>,
    romfile: CommonRomfile,
    trash: bool,
    delete: bool,
    unattended_mode: UnattendedMode,
    relocating: bool,
    sheet_games: Option<&SheetGames>,
) -> Result<Option<[i64; 2]>> {
    let mut hash_algorithms = HashAlgorithm::iter().collect::<Vec<HashAlgorithm>>();
    // the one that found the games of the folder's sheet first, or a game
    // listing another hash would get their files
    if let Some(games) = sheet_games {
        hash_algorithms.sort_by_key(|hash_algorithm| *hash_algorithm != games.hash_algorithm);
    }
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
        let sheet_match = match sheet_games {
            Some(games) if games.hash_algorithm == *hash_algorithm => {
                match_sheet_file(connection, progress_bar, games, rom_name, size, &hash).await
            }
            _ => None,
        };
        let match_result = match sheet_match {
            Some(match_result) => match_result,
            None => {
                find_rom_by_size_and_hash(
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
                .await?
            }
        };
        match match_result.state {
            MatchState::Valid => {
                let system = match_result.system.unwrap();
                let game = match_result.game.unwrap();
                let rom = match_result.rom.unwrap();
                // a CD's cue sheet goes into the ORE holding its tracks, but not one a DAT update
                // moves while another sheet of the game has no file: that may be the ORE's own,
                // until the update imports the ORE again
                if rom.name.ends_with(CUE_EXTENSION)
                    && !(relocating && is_another_sheet_missing(connection, &rom).await)
                    && let Some((ore_romfile_id, ore_romfile)) =
                        find_cd_ore(connection, &game).await?
                {
                    match ore_romfile
                        .replace_cue(connection, progress_bar, &romfile.path, &rom.name)
                        .await
                    {
                        Ok(()) => {
                            update_rom_romfile(connection, rom.id, Some(ore_romfile_id)).await;
                            note_stored([&rom]);
                            if !is_used_file(connection, progress_bar, &romfile, Some(&hash))
                                .await?
                            {
                                romfile.delete(progress_bar, false).await?;
                            }
                            return Ok(Some([system.id, game.id]));
                        }
                        Err(error) => print_warning(progress_bar, &format!("{error:#}")),
                    }
                }
                let new_path = romfile
                    .get_sorted_path(connection, &system, &game, &rom, &None, &None)
                    .await?;
                if is_place_taken(connection, progress_bar, &romfile, &new_path).await? {
                    return Ok(None);
                }
                if must_stay(
                    connection,
                    progress_bar,
                    &romfile,
                    &[&rom],
                    &new_path,
                    relocating,
                )
                .await
                {
                    return Ok(None);
                }
                romfile.rename(progress_bar, &new_path, false).await?;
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
                    &romfile,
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
        print_warning(progress_bar, "No match");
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
    Ok(None)
}

/// [`match_rom_by_size_and_hash`], noting what it found. A file that no hash
/// matches is for the caller to warn of, once.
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
    note_match(&match_result);
    Ok(match_result)
}

/// The one of `roms`, which all match a file, that the file is, when it can be
/// told without asking: `roms` otherwise.
fn pick_rom(
    mut roms: Vec<Rom>,
    game_ids: &HashSet<i64>,
    rom_name: Option<&str>,
    unattended_first: bool,
) -> Result<Rom, Vec<Rom>> {
    if roms.is_empty() {
        return Err(roms);
    }
    // select the rom if there is only one, or if they are all one game's: the same bytes
    // twice in a game, like a CD's identical tracks, so any is right, the file's namesake first
    let index = if roms.iter().all(|rom| rom.game_id == roms[0].game_id) {
        rom_name
            .and_then(|rom_name| roms.iter().position(|rom| rom.name == rom_name))
            .unwrap_or(0)
    // select the first rom from a game that's been previously imported during this session
    } else if let Some(index) = roms.iter().position(|rom| game_ids.contains(&rom.game_id)) {
        index
    // select the rom closest to the file name if unattended mode is first
    } else if let Some(rom_name) = rom_name.filter(|_| unattended_first) {
        let similarity =
            |rom: &Rom| jaro_winkler(&rom_name.to_lowercase(), &rom.name.to_lowercase());
        roms.sort_by(|a, b| similarity(b).partial_cmp(&similarity(a)).unwrap());
        0
    } else {
        return Err(roms);
    };
    Ok(roms.swap_remove(index))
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
    let system_id = system.map(|system| system.id);
    // a ROM another file of the same CHD, ORE or archive took is not a candidate: their
    // files are recorded together once all are matched, so a CD's identical tracks would
    // all take the first
    let unclaimed = |rom: &Rom| !claimed.contains(&rom.id);

    let result = |state, found: Option<(Rom, Game, System)>| {
        let (rom, game, system) = match found {
            Some((rom, game, system)) => (Some(rom), Some(game), Some(system)),
            None => (None, None, None),
        };
        MatchResult {
            state,
            system,
            game,
            rom,
            hash_algorithm: Some(hash_algorithm.to_string().to_lowercase()),
            hash: Some(hash.to_string()),
        }
    };
    let skipped = MatchResult {
        state: MatchState::Skipped,
        system: None,
        game: None,
        rom: None,
        hash_algorithm: None,
        hash: None,
    };

    // first try matching with game and rom names, then with game names only, finally
    // without any. After an update the names can be another game's, and the file's is known
    let is_game_known = !game_ids.is_empty() && PLACE_TAKEN.try_with(|_| ()).is_ok();
    let mut attempts: Vec<(&[&str], Option<&str>)> = vec![];
    if !game_names.is_empty() && !is_game_known {
        if rom_name.is_some() {
            attempts.push((game_names, rom_name));
        }
        attempts.push((game_names, None));
    }
    attempts.push((&[], None));
    let mut roms: Vec<Rom> = vec![];
    for (game_names, name) in attempts {
        roms = match hash_algorithm {
            HashAlgorithm::Crc => {
                find_roms_without_romfile_by_size_and_crc(
                    connection, size, hash, system_id, game_names, name,
                )
                .await
            }
            HashAlgorithm::Md5 => {
                find_roms_without_romfile_by_size_and_md5(
                    connection, size, hash, system_id, game_names, name,
                )
                .await
            }
            HashAlgorithm::Sha1 => {
                find_roms_without_romfile_by_size_and_sha1(
                    connection, size, hash, system_id, game_names, name,
                )
                .await
            }
        };
        roms.retain(unclaimed);
        if !roms.is_empty() {
            break;
        }
    }

    if roms.is_empty() {
        let rom_count = match hash_algorithm {
            HashAlgorithm::Crc => {
                count_roms_with_romfile_by_size_and_crc(connection, size, hash, system_id).await
            }
            HashAlgorithm::Md5 => {
                count_roms_with_romfile_by_size_and_md5(connection, size, hash, system_id).await
            }
            HashAlgorithm::Sha1 => {
                count_roms_with_romfile_by_size_and_sha1(connection, size, hash, system_id).await
            }
        };
        if rom_count > 0 {
            print_skip(progress_bar, "Already imported");
            return Ok(result(MatchState::Duplicate, None));
        }
        return Ok(result(MatchState::Invalid, None));
    }

    let unattended_first = unattended_mode == UnattendedMode::First;
    let found = match pick_rom(roms, game_ids, rom_name, unattended_first) {
        Ok(rom) => {
            let game = find_game_by_id(connection, rom.game_id).await;
            let system = find_system_by_id(connection, game.system_id).await;
            print_success(progress_bar, &format!("Matches \"{}\"", rom.name));
            Some((rom, game, system))
        }
        // Anything unattended that got this far could not be resolved on its own —
        // `first` only picks a match when there is a file name to rank against — so
        // skip rather than falling through to a prompt nobody is there to answer.
        Err(_) if unattended_mode != UnattendedMode::None => {
            print_warning(progress_bar, "Multiple matches, skipping");
            return Ok(skipped);
        }
        Err(roms) => {
            let mut roms_games_systems: Vec<(Rom, Game, System)> = vec![];
            for rom in roms {
                let game = find_game_by_id(connection, rom.game_id).await;
                let system = find_system_by_id(connection, game.system_id).await;
                roms_games_systems.push((rom, game, system));
            }
            prompt_for_roms(
                &mut roms_games_systems,
                |(rom, game, found_in)| match system {
                    Some(_) => format!("{} ({})", rom.name, game.name),
                    None => format!("{} ({}) [{}]", rom.name, game.name, found_in.name),
                },
            )?
        }
    };
    let Some((rom, game, system)) = found else {
        print_skip(progress_bar, "No ROM selected, skipping");
        return Ok(skipped);
    };

    // abort if rom already has a file
    let mut state = MatchState::Valid;
    if let Some(romfile_id) = rom.romfile_id {
        let romfile = find_romfile_by_id(connection, romfile_id).await;
        print_skip(progress_bar, &format!("Duplicate of \"{}\"", romfile.path));
        state = MatchState::Duplicate;
    }
    Ok(result(state, Some((rom, game, system))))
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

/// Another file has the place of the one being imported, at `path`.
fn note_taken(path: &Path) {
    let _ = PLACE_TAKEN.try_with(|is_taken| is_taken.set(true));
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    note_failure(format!("another file is already at \"{name}\""));
}

/// Whether `path`, where an ORE `romfile` would be moved under its game's
/// name, holds another file already: a file the database does not know, as
/// an ORE an earlier version left there, which a move would replace. Both are
/// left where they are.
fn is_taken(progress_bar: &ProgressBar, romfile: &CommonRomfile, path: &Path) -> bool {
    let taken = romfile.path != path && path.exists();
    if taken {
        note_taken(path);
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
        note_taken(path);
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

/// Whether `path`, where `romfile` would be put, holds another file, which it
/// would replace, with a warning: both are left where they are.
async fn is_place_taken(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile: &CommonRomfile,
    path: &Path,
) -> Result<bool> {
    let taken = holds_another_file(connection, progress_bar, romfile, path).await?;
    if taken {
        note_taken(path);
        print_warning(
            progress_bar,
            &format!("\"{}\" is already there, not replacing it", path.display()),
        );
    }
    Ok(taken)
}

/// Trashes or deletes a duplicate or a file nothing matches, as asked. A file
/// the library uses is always left, even damaged: check-roms deals with it.
async fn trash_or_delete_romfile(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile: &CommonRomfile,
    trash: bool,
    delete: bool,
    match_result: &MatchResult,
) -> Result<()> {
    if (trash || delete)
        && DISCARDS
            .try_with(|discards| {
                discards
                    .borrow_mut()
                    .entry(romfile.path.clone())
                    .or_default()
                    .push(Discard {
                        romfile: romfile.clone(),
                        match_result: match_result.clone(),
                    })
            })
            .is_ok()
    {
        return Ok(());
    }
    if (trash || delete)
        && is_used_file(
            connection,
            progress_bar,
            romfile,
            match_result.hash.as_deref(),
        )
        .await?
    {
        // the matcher has said so of a duplicate
        if match_result.state != MatchState::Duplicate {
            print_skip(progress_bar, "In use by the library, leaving it");
        }
        return Ok(());
    }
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
