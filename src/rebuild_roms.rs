use super::archive::*;
use super::common::*;
use super::database::*;
use super::import_roms::{UnattendedMode, import_other};
use super::mimetype::*;
use super::model::*;
use super::progress::*;
use super::prompt::*;
use super::sort_roms::sync_clone_stubs;
use super::util::*;
use anyhow::{Context, Result, bail};
use clap::builder::PossibleValuesParser;
use clap::{Arg, ArgAction, ArgMatches, Command};
use indicatif::ProgressBar;
use num_traits::FromPrimitive;
use sqlx::sqlite::SqliteConnection;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

// in `Merging` order, which the interactive choice relies on
const MERGING_STRATEGIES: &[&str] = &["SPLIT", "NON_MERGED", "FULL_NON_MERGED", "MERGED"];

pub fn subcommand() -> Command {
    Command::new("rebuild-roms")
        .about("Rebuild arcade ROM sets according to the selected strategy")
        .arg(
            Arg::new("MERGING")
                .short('m')
                .long("merging")
                .help("Set the arcade merging strategy")
                .required(false)
                .num_args(1)
                .value_parser(PossibleValuesParser::new(MERGING_STRATEGIES)),
        )
        .arg(
            Arg::new("FORCE")
                .short('f')
                .long("force")
                .help("Force rebuild even if merging strategy is unchanged")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("ALL")
                .short('a')
                .long("all")
                .help("Rebuild all arcade systems")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("YES")
                .short('y')
                .long("yes")
                .help("Automatically say yes to prompts")
                .required(false)
                .action(ArgAction::SetTrue),
        )
}

pub async fn main(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<()> {
    let systems =
        prompt_for_systems(connection, None, true, false, matches.get_flag("ALL")).await?;
    if systems.is_empty() {
        print_warning(progress_bar, "No arcade systems found");
        return Ok(());
    }

    let merging = match matches.get_one::<String>("MERGING").map(String::as_str) {
        Some("SPLIT") => Merging::Split,
        Some("NON_MERGED") => Merging::NonMerged,
        Some("FULL_NON_MERGED") => Merging::FullNonMerged,
        Some("MERGED") => Merging::Merged,
        Some(&_) | None => FromPrimitive::from_usize(select(
            MERGING_STRATEGIES,
            "Please select a merge strategy",
            None,
            None,
        )?)
        .unwrap(),
    };

    for system in systems {
        print_header(progress_bar, &format!("Processing \"{}\"", system.name));
        rebuild_system(
            connection,
            progress_bar,
            &system,
            merging,
            matches.get_flag("FORCE"),
        )
        .await?;
        print_separator(progress_bar);
    }

    Ok(())
}

async fn rebuild_system(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    merging: Merging,
    force: bool,
) -> Result<()> {
    start_action(progress_bar, None);

    recover_missing_roms(connection, progress_bar, system).await?;
    compute_system_completion(connection, progress_bar, system).await?;

    if system.merging == merging as i64 && !force {
        print_skip(progress_bar, "Nothing to do");
        return Ok(());
    }

    // A game is rebuilt from its own files. The completion of the strategy it
    // was last rebuilt with would also count the files a rebuild is to give it,
    // so a clone imported since then would never get them.
    // a clone's stub sits where unmerging writes the clone's own ZIP
    sync_clone_stubs(connection, progress_bar, system, false).await?;
    update_split_games_completion_by_system_id(connection, system.id).await;
    let games = find_full_games_by_system_id(connection, system.id).await;
    let mut all_games = find_games_by_system_id(connection, system.id).await;
    let mut clones_by_parent: HashMap<i64, Vec<i64>> = HashMap::new();
    for game in &all_games {
        if let Some(parent_id) = game.parent_id {
            clones_by_parent.entry(parent_id).or_default().push(game.id);
        }
    }
    let lookup = ArchiveLookup {
        clones_by_parent,
        trash_directories: [
            get_trash_directory(connection, Some(system)).await?,
            get_trash_directory(connection, None).await?,
        ],
    };

    // A merged set is a split one with each clone's files in its parent's ZIP,
    // so the other strategies are reached through split.
    let mut current = Merging::from_i64(system.merging).context("Unknown merging strategy")?;
    if current == Merging::Merged && merging != Merging::Merged {
        for game in &all_games {
            unmerge_game(connection, progress_bar, system, game, &lookup).await?;
        }
        current = Merging::Split;
    }
    let target = match merging {
        Merging::Merged => Merging::Split,
        merging => merging,
    };

    if current != target
        && matches!(current, Merging::NonMerged | Merging::FullNonMerged)
        && matches!(target, Merging::Split | Merging::NonMerged)
    {
        for game in &games {
            trim_game(connection, progress_bar, system, game, target, &lookup).await?;
        }
    }
    if matches!(target, Merging::NonMerged | Merging::FullNonMerged) {
        let compression =
            get_archive_compression(connection, &ArchiveType::Zip, Some(system.id)).await;
        for game in &games {
            expand_game(
                connection,
                progress_bar,
                system,
                game,
                target,
                &compression,
                &lookup,
            )
            .await?;
        }
        for game in find_partial_games_by_system_id(connection, system.id).await {
            print_warning(
                progress_bar,
                &format!(
                    "\"{}\" is missing some of its own files, skipping",
                    game.name
                ),
            );
        }
    }

    if merging == Merging::Merged {
        let mut skipped = 0;
        // parents first, so a clone's file whose name its parent uses goes under `<clone>/`
        all_games.sort_by_key(|game| game.parent_id.is_some());
        for game in &all_games {
            if !merge_game(connection, progress_bar, system, game, &lookup).await? {
                skipped += 1;
            }
        }
        if skipped > 0 {
            print_warning(
                progress_bar,
                &format!(
                    "{} game(s) left in their own sets: convert them to ZIP first",
                    skipped
                ),
            );
        }
    }

    update_system_merging(connection, system.id, merging).await;
    // completion follows the new strategy, which `system` predates
    let system = find_system_by_id(connection, system.id).await;
    compute_system_completion(connection, progress_bar, &system).await?;
    sync_clone_stubs(connection, progress_bar, &system, true).await?;

    Ok(())
}

/// Give the games missing ROMs a copy of those another game of the system has,
/// loose or in its archive.
async fn recover_missing_roms(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
) -> Result<()> {
    let tmp_directory = create_tmp_directory(connection).await?;
    let partial_games = find_partial_games_by_system_id(connection, system.id).await;
    let missing_roms = find_roms_without_romfile_by_game_ids(
        connection,
        &partial_games
            .iter()
            .map(|game| game.id)
            .collect::<Vec<i64>>(),
    )
    .await;
    let mut entries_by_romfile_id: HashMap<i64, Vec<(String, u64, String)>> = HashMap::new();
    let mut hash_caches_by_romfile_id: HashMap<i64, ArchiveHashCache> = HashMap::new();
    let mut game_names_by_id: HashMap<i64, String> = HashMap::new();
    for missing_rom in missing_roms {
        if missing_rom.size == 0 {
            continue;
        }
        if let Some(existing_rom) = find_same_rom(connection, system, &missing_rom).await {
            let romfile_id = existing_rom.romfile_id.unwrap();
            let romfile = find_romfile_by_id(connection, romfile_id)
                .await
                .as_common(connection)
                .await?;
            let mimetype = get_mimetype(&romfile.path).await?;
            let new_romfile = if mimetype.is_some()
                && ARCHIVE_EXTENSIONS.contains(&mimetype.as_ref().unwrap().extension())
            {
                let source_game_name = match game_names_by_id.entry(existing_rom.game_id) {
                    std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert(find_game_by_id(connection, existing_rom.game_id).await.name)
                    }
                };
                let entries = match entries_by_romfile_id.entry(romfile_id) {
                    std::collections::hash_map::Entry::Occupied(entry) => entry.into_mut(),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        entry.insert(parse_archive_entries(&romfile.path).await?)
                    }
                };
                let hash_cache = hash_caches_by_romfile_id
                    .entry(romfile_id)
                    .or_insert_with(|| {
                        ArchiveHashCache::new(
                            false,
                            existing_rom.md5.is_some(),
                            existing_rom.sha1.is_some(),
                        )
                    });
                let (entry_path, size, crc) = resolve_rom_entry_cached(
                    connection,
                    progress_bar,
                    &romfile.path,
                    entries,
                    &existing_rom,
                    Some(source_game_name.as_str()),
                    Some(hash_cache),
                )
                .await?;
                let archive_type = type_of(&romfile.path)?;
                ArchiveRomfile {
                    romfile,
                    path: entry_path,
                    archive_type,
                    size,
                    crc,
                }
                .to_common(progress_bar, &tmp_directory)
                .await?
            } else {
                romfile.copy(progress_bar, &tmp_directory, false).await?
            };
            import_other(
                connection,
                progress_bar,
                &Some(system),
                &None,
                &HashSet::from_iter(vec![missing_rom.game_id]),
                new_romfile,
                false,
                false,
                UnattendedMode::Skip,
                false,
            )
            .await?;
        }
    }
    Ok(())
}

/// A ROM of the system that has its file and is the same as `rom`, by CRC, then
/// by MD5, then by SHA1.
async fn find_same_rom(
    connection: &mut SqliteConnection,
    system: &System,
    rom: &Rom,
) -> Option<Rom> {
    if let Some(crc) = &rom.crc
        && let Some(same_rom) = find_roms_with_romfile_by_size_and_crc_and_system_id(
            connection, rom.size, crc, system.id,
        )
        .await
        .pop()
    {
        return Some(same_rom);
    }
    if let Some(md5) = &rom.md5
        && let Some(same_rom) = find_roms_with_romfile_by_size_and_md5_and_system_id(
            connection, rom.size, md5, system.id,
        )
        .await
        .pop()
    {
        return Some(same_rom);
    }
    let sha1 = rom.sha1.as_ref()?;
    find_roms_with_romfile_by_size_and_sha1_and_system_id(connection, rom.size, sha1, system.id)
        .await
        .pop()
}

async fn expand_game(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    game: &Game,
    merging: Merging,
    compression: &ArchiveCompression,
    lookup: &ArchiveLookup,
) -> Result<()> {
    print_subheader(progress_bar, &format!("Processing \"{}\"", game.name));
    let game_directory = get_system_directory(connection, system)
        .await?
        .join(&game.name);
    let (_, archive_romfile) = find_game_archive(connection, system, game, lookup).await?;
    let mut roms = match merging {
        Merging::NonMerged => {
            find_roms_by_game_id_parents_no_parent_bioses(connection, game.id).await
        }
        Merging::FullNonMerged => find_roms_by_game_id_parents(connection, game.id).await,
        _ => bail!("Not possible"),
    };
    // skip CHDs
    roms.retain(|rom| !rom.disk);
    // find every source rom in the parents first, so a missing one leaves no
    // copied file behind
    let mut sources: Vec<(&Rom, Rom)> = vec![];
    for rom in roms.iter().filter(|rom| rom.romfile_id.is_none()) {
        let source_rom = match rom.parent_id {
            Some(parent_id) => Some(find_rom_by_id(connection, parent_id).await),
            None => None,
        };
        match source_rom {
            Some(source_rom) if source_rom.romfile_id.is_some() => sources.push((rom, source_rom)),
            _ => {
                print_warning(progress_bar, &format!("Missing \"{}\"", rom.name));
                return Ok(());
            }
        }
    }
    let mut transaction = begin_transaction(connection).await;
    for (rom, source_rom) in &sources {
        add_rom(
            &mut transaction,
            progress_bar,
            game,
            rom,
            source_rom,
            &game_directory,
            &archive_romfile,
            compression,
        )
        .await?;
    }
    if let Some(romfile) = archive_romfile {
        romfile
            .as_common(&mut transaction)
            .await?
            .update(&mut transaction, progress_bar, romfile.id)
            .await?;
    }
    commit_transaction(transaction).await;
    Ok(())
}

async fn trim_game(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    game: &Game,
    merging: Merging,
    lookup: &ArchiveLookup,
) -> Result<()> {
    print_subheader(progress_bar, &format!("Processing \"{}\"", game.name));
    let (_, romfile) = find_game_archive(connection, system, game, lookup).await?;
    let roms = match merging {
        Merging::Split => find_roms_by_game_id_parents_only(connection, game.id).await,
        Merging::NonMerged => find_roms_by_game_id_parent_bioses_only(connection, game.id).await,
        _ => bail!("Not possible"),
    };
    let mut transaction = begin_transaction(connection).await;
    for rom in roms.iter().filter(|rom| rom.romfile_id.is_some()) {
        delete_rom(&mut transaction, progress_bar, rom, &romfile).await?;
    }
    if let Some(romfile) = romfile {
        romfile
            .as_common(&mut transaction)
            .await?
            .update(&mut transaction, progress_bar, romfile.id)
            .await?;
    }
    commit_transaction(transaction).await;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn add_rom(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    game: &Game,
    rom: &Rom,
    source_rom: &Rom,
    destination_directory: &Path,
    destination_archive_romfile: &Option<Romfile>,
    compression: &ArchiveCompression,
) -> Result<()> {
    let source_romfile = find_romfile_by_id(connection, source_rom.romfile_id.unwrap())
        .await
        .as_common(connection)
        .await?;
    if let Some(destination_archive_romfile) = destination_archive_romfile {
        if source_romfile.path.extension() == Some(ZIP_EXTENSION.as_ref()) {
            // both source and destination are archives
            let source_game = find_game_by_id(connection, source_rom.game_id).await;
            let entries = parse_archive_entries(&source_romfile.path).await?;
            let (source_entry_name, _, _) = resolve_rom_entry(
                connection,
                progress_bar,
                &source_romfile.path,
                &entries,
                source_rom,
                Some(source_game.name.as_str()),
            )
            .await?;
            copy_files_between_archives(
                progress_bar,
                &source_romfile.path,
                &destination_archive_romfile
                    .as_common(connection)
                    .await?
                    .path,
                &[&source_entry_name],
                &[&rom.name],
            )
            .await?;
        } else {
            // source is file and destination is archive, staged under the clone's
            // ROM name, as the archive may hold another file of the parent's name
            let tmp_directory = create_tmp_directory(connection).await?;
            let staged = tmp_directory.path().join(&rom.name);
            copy_file(progress_bar, &source_romfile.path, &staged, true).await?;
            CommonRomfile::from_path(&staged)?
                .to_archive(
                    progress_bar,
                    &tmp_directory.path(),
                    &destination_archive_romfile
                        .as_common(connection)
                        .await?
                        .path
                        .parent()
                        .unwrap(),
                    &game.name,
                    &ArchiveType::Zip,
                    compression,
                    false,
                )
                .await?;
        }
        update_rom_romfile(connection, rom.id, Some(destination_archive_romfile.id)).await;
    } else if source_romfile.path.extension() == Some(ZIP_EXTENSION.as_ref()) {
        // source is archive and destination is file, extracted elsewhere first, as
        // the clone may have another file of the parent's ROM name
        let source_game = find_game_by_id(connection, source_rom.game_id).await;
        let entries = parse_archive_entries(&source_romfile.path).await?;
        let (entry_path, size, crc) = resolve_rom_entry(
            connection,
            progress_bar,
            &source_romfile.path,
            &entries,
            source_rom,
            Some(source_game.name.as_str()),
        )
        .await?;
        let archive_type = type_of(&source_romfile.path)?;
        let tmp_directory = create_tmp_directory(connection).await?;
        let romfile_id = ArchiveRomfile {
            romfile: source_romfile,
            path: entry_path,
            archive_type,
            size,
            crc,
        }
        .to_common(progress_bar, &tmp_directory.path())
        .await?
        .rename(progress_bar, &destination_directory.join(&rom.name), true)
        .await?
        .create(
            connection,
            progress_bar,
            RomfileType::Romfile,
            Some(game.system_id),
        )
        .await?;
        update_rom_romfile(connection, rom.id, Some(romfile_id)).await;
    } else {
        // source and destination are files, the copy taking the clone's ROM name
        let destination_path = destination_directory.join(&rom.name);
        copy_file(progress_bar, &source_romfile.path, &destination_path, false).await?;
        let romfile_id = CommonRomfile::from_path(&destination_path)?
            .create(
                connection,
                progress_bar,
                RomfileType::Romfile,
                Some(game.system_id),
            )
            .await?;
        update_rom_romfile(connection, rom.id, Some(romfile_id)).await;
    }
    Ok(())
}

async fn find_linked_game_zip(
    connection: &mut SqliteConnection,
    game: &Game,
    roms: Vec<Rom>,
    seen_ids: &mut HashSet<i64>,
    trash_directories: &[PathBuf],
) -> Result<Option<(PathBuf, Romfile)>> {
    for rom in roms {
        if rom.disk {
            continue;
        }
        let Some(romfile_id) = rom.romfile_id else {
            continue;
        };
        if !seen_ids.insert(romfile_id) {
            continue;
        }
        let romfile = find_romfile_by_id(connection, romfile_id).await;
        let common = romfile.as_common(connection).await?;
        if trash_directories
            .iter()
            .any(|directory| common.path.starts_with(directory))
        {
            continue;
        }
        let is_game_zip = common.path.extension().and_then(|ext| ext.to_str())
            == Some(ZIP_EXTENSION)
            && common.path.file_stem().and_then(|stem| stem.to_str()) == Some(game.name.as_str());
        if is_game_zip {
            return Ok(Some((common.path, romfile)));
        }
    }
    Ok(None)
}

/// What [`find_game_archive`] needs to know of a system, worked out once.
struct ArchiveLookup {
    clones_by_parent: HashMap<i64, Vec<i64>>,
    trash_directories: [PathBuf; 2],
}

/// A game's ZIP and the romfile tracking it, if one does: first a ZIP named
/// after the game that its own ROMs are linked to, wherever it is (a flat set
/// adopted in place sits directly under `ROM_DIRECTORY`), then, for a parent,
/// one that its clones' ROMs are linked to, and finally where the system's
/// files go. A ZIP in the trash is never one.
async fn find_game_archive(
    connection: &mut SqliteConnection,
    system: &System,
    game: &Game,
    lookup: &ArchiveLookup,
) -> Result<(PathBuf, Option<Romfile>)> {
    let mut seen_ids = HashSet::new();
    let own_roms = find_roms_by_game_id_no_parents(connection, game.id).await;
    if let Some((path, romfile)) = find_linked_game_zip(
        connection,
        game,
        own_roms,
        &mut seen_ids,
        &lookup.trash_directories,
    )
    .await?
    {
        return Ok((path, Some(romfile)));
    }
    if game.parent_id.is_none()
        && let Some(clone_ids) = lookup.clones_by_parent.get(&game.id)
    {
        for &clone_id in clone_ids {
            let clone_roms = find_roms_by_game_id_no_parents(connection, clone_id).await;
            if let Some((path, romfile)) = find_linked_game_zip(
                connection,
                game,
                clone_roms,
                &mut seen_ids,
                &lookup.trash_directories,
            )
            .await?
            {
                return Ok((path, Some(romfile)));
            }
        }
    }
    let path = get_system_directory(connection, system)
        .await?
        .join(format!("{}.{}", game.name, ZIP_EXTENSION));
    match find_romfile_by_file(connection, Some(system.id), &path).await? {
        Some(romfile) => Ok((romfile.as_common(connection).await?.path, Some(romfile))),
        None => Ok((path, None)),
    }
}

async fn find_or_create_archive_romfile(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    path: &PathBuf,
    romfile: &mut Option<Romfile>,
    system_id: Option<i64>,
) -> Result<i64> {
    if romfile.is_none() {
        let id = CommonRomfile::from_path(path)?
            .create(connection, progress_bar, RomfileType::Romfile, system_id)
            .await?;
        *romfile = Some(find_romfile_by_id(connection, id).await);
    }
    Ok(romfile.as_ref().unwrap().id)
}

/// Moves a clone's own ROMs from its ZIP or loose files into its parent's ZIP,
/// as a merged set files them, and a parent's loose files into its own ZIP.
/// One the ZIP already holds is not copied again, and one whose name it holds
/// with other contents goes under `<clone>/`, as ClrMamePro does. Returns
/// false when the game is left as it is, because one of its files is in an
/// archive other than a ZIP.
///
/// Files are copied outside the transaction, so a failure leaves copies in the
/// parent's ZIP that the database does not know about. Running it again
/// converges: an entry already matching the ROM is reused, not copied.
async fn merge_game(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    game: &Game,
    lookup: &ArchiveLookup,
) -> Result<bool> {
    enum Destination {
        AlreadyPresent,
        Write(String),
    }

    // a parent's archive is its own
    let parent = find_game_by_id(connection, game.parent_id.unwrap_or(game.id)).await;
    let (parent_path, mut parent_romfile) =
        find_game_archive(connection, system, &parent, lookup).await?;
    let parent_romfile_id = parent_romfile.as_ref().map(|romfile| romfile.id);
    let roms: Vec<Rom> = find_roms_by_game_id_no_parents(connection, game.id)
        .await
        .into_iter()
        // skip CHDs
        .filter(|rom| !rom.disk && rom.romfile_id.is_some() && rom.romfile_id != parent_romfile_id)
        .collect();
    if roms.is_empty() {
        return Ok(true);
    }
    print_subheader(progress_bar, &format!("Processing \"{}\"", game.name));

    // a ZIP, or a loose file, as a merged ZIP is imported or a missing file
    // is copied from another game
    let mut sources: Vec<(Rom, CommonRomfile, bool)> = vec![];
    for rom in roms {
        let source = find_romfile_by_id(connection, rom.romfile_id.unwrap())
            .await
            .as_common(connection)
            .await?;
        let extension = source
            .path
            .extension()
            .and_then(|extension| extension.to_str())
            .map(str::to_lowercase);
        let zip = extension.as_deref() == Some(ZIP_EXTENSION);
        if !zip
            && extension
                .as_deref()
                .is_some_and(|extension| ARCHIVE_EXTENSIONS.contains(&extension))
        {
            print_warning(
                progress_bar,
                &format!("\"{}\" is not in a ZIP, skipping", rom.name),
            );
            return Ok(false);
        }
        sources.push((rom, source, zip));
    }
    let tmp_directory = create_tmp_directory(connection).await?;
    let compression = get_archive_compression(connection, &ArchiveType::Zip, Some(system.id)).await;

    if let Some(parent_dir) = parent_path.parent() {
        create_directory(progress_bar, &parent_dir, true).await?;
    }

    let mut entries: Vec<(String, u64, String)> = if parent_path.is_file() {
        CommonRomfile::from_path(&parent_path)?
            .parse_archive(progress_bar, None)
            .await?
    } else {
        vec![]
    };

    let mut transaction = begin_transaction(connection).await;
    for (rom, source, zip) in &sources {
        let (source_name, size, crc) = if *zip {
            let source_entries = source.parse_archive(progress_bar, None).await?;
            resolve_rom_entry(
                &mut transaction,
                progress_bar,
                &source.path,
                &source_entries,
                rom,
                Some(game.name.as_str()),
            )
            .await?
        } else {
            // a loose file was matched on import, so it holds the DAT's CRC
            let crc = rom
                .crc
                .as_ref()
                .with_context(|| format!("\"{}\" has no CRC", rom.name))?
                .to_lowercase();
            (rom.name.clone(), rom.size as u64, crc)
        };
        let fallback_name = format!("{}/{}", game.name, rom.name);
        let mut destination = None;
        for candidate in [rom.name.as_str(), fallback_name.as_str()] {
            match entries.iter().find(|(path, _, _)| path == candidate) {
                None => {
                    destination = Some(Destination::Write(candidate.to_string()));
                    break;
                }
                Some(existing)
                    if archive_entry_matches_rom(
                        &mut transaction,
                        progress_bar,
                        &parent_path,
                        existing,
                        rom,
                    )
                    .await? =>
                {
                    destination = Some(Destination::AlreadyPresent);
                    break;
                }
                Some(_) => {}
            }
        }
        match destination {
            None => bail!(
                "\"{}\" already holds another \"{}\"",
                parent_path.display(),
                fallback_name
            ),
            Some(Destination::AlreadyPresent) => {}
            Some(Destination::Write(destination_name)) if *zip => {
                copy_files_between_archives(
                    progress_bar,
                    &source.path,
                    &parent_path,
                    &[&source_name],
                    &[&destination_name],
                )
                .await?;
                entries.push((destination_name, size, crc));
            }
            Some(Destination::Write(destination_name)) => {
                // staged under its entry name, which the archive takes from its path
                let staged = tmp_directory.path().join(&destination_name);
                copy_file(progress_bar, &source.path, &staged, true).await?;
                CommonRomfile::from_path(&staged)?
                    .to_archive(
                        progress_bar,
                        &tmp_directory.path(),
                        &parent_path.parent().unwrap(),
                        &parent.name,
                        &ArchiveType::Zip,
                        &compression,
                        false,
                    )
                    .await?;
                entries.push((destination_name, size, crc));
            }
        }
        let romfile_id = find_or_create_archive_romfile(
            &mut transaction,
            progress_bar,
            &parent_path,
            &mut parent_romfile,
            Some(game.system_id),
        )
        .await?;
        update_rom_romfile(&mut transaction, rom.id, Some(romfile_id)).await;
    }

    let mut source_ids: Vec<i64> = sources
        .iter()
        .map(|(rom, _, _)| rom.romfile_id.unwrap())
        .collect();
    source_ids.sort_unstable();
    source_ids.dedup();
    for source_id in source_ids {
        prune_archive(&mut transaction, progress_bar, source_id).await?;
    }
    prune_archive(&mut transaction, progress_bar, parent_romfile.unwrap().id).await?;
    commit_transaction(transaction).await;

    // the loose files' game directory, once nothing is left in it
    for (_, source, _) in sources.iter().filter(|(_, _, zip)| !zip) {
        let directory = source.path.parent().unwrap();
        if directory
            .read_dir()
            .is_ok_and(|mut entries| entries.next().is_none())
        {
            remove_directory(progress_bar, &directory, true).await?;
        }
    }
    Ok(true)
}

/// Moves a clone's own ROMs out of its parent's ZIP into its own, undoing
/// `merge_game`.
async fn unmerge_game(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
    game: &Game,
    lookup: &ArchiveLookup,
) -> Result<()> {
    let Some(parent_id) = game.parent_id else {
        return Ok(());
    };
    let parent = find_game_by_id(connection, parent_id).await;
    let (parent_path, parent_romfile) =
        find_game_archive(connection, system, &parent, lookup).await?;
    let Some(parent_romfile) = parent_romfile else {
        return Ok(());
    };
    let roms: Vec<Rom> = find_roms_by_game_id_no_parents(connection, game.id)
        .await
        .into_iter()
        .filter(|rom| rom.romfile_id == Some(parent_romfile.id))
        .collect();
    if roms.is_empty() {
        return Ok(());
    }
    print_subheader(progress_bar, &format!("Processing \"{}\"", game.name));

    let (game_path, mut game_romfile) = find_game_archive(connection, system, game, lookup).await?;
    if let Some(parent_dir) = game_path.parent() {
        create_directory(progress_bar, &parent_dir, true).await?;
    }
    let entries = CommonRomfile::from_path(&parent_path)?
        .parse_archive(progress_bar, None)
        .await?;
    let need_md5 = roms.iter().any(|rom| rom.md5.is_some());
    let need_sha1 = roms.iter().any(|rom| rom.sha1.is_some());
    let mut hash_cache = ArchiveHashCache::new(false, need_md5, need_sha1);
    let mut transaction = begin_transaction(connection).await;
    for rom in &roms {
        let (entry_name, _, _) = resolve_rom_entry_cached(
            &mut transaction,
            progress_bar,
            &parent_path,
            &entries,
            rom,
            Some(game.name.as_str()),
            Some(&mut hash_cache),
        )
        .await?;
        copy_files_between_archives(
            progress_bar,
            &parent_path,
            &game_path,
            &[&entry_name],
            &[&rom.name],
        )
        .await?;
        let romfile_id = find_or_create_archive_romfile(
            &mut transaction,
            progress_bar,
            &game_path,
            &mut game_romfile,
            Some(game.system_id),
        )
        .await?;
        update_rom_romfile(&mut transaction, rom.id, Some(romfile_id)).await;
    }
    prune_archive(&mut transaction, progress_bar, parent_romfile.id).await?;
    prune_archive(&mut transaction, progress_bar, game_romfile.unwrap().id).await?;
    commit_transaction(transaction).await;
    Ok(())
}

/// Deletes the entries of an archive no ROM resolves to any more, and the
/// archive itself once no ROM is left in it, then records its new size.
async fn prune_archive(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    romfile_id: i64,
) -> Result<()> {
    let romfile = find_romfile_by_id(connection, romfile_id).await;
    let common_romfile = romfile.as_common(connection).await?;
    let roms = find_roms_by_romfile_id(connection, romfile_id).await;
    if roms.is_empty() {
        if common_romfile.path.is_file() {
            common_romfile.delete(progress_bar, false).await?;
        }
        delete_romfile_by_id(connection, romfile_id).await;
        return Ok(());
    }
    let archive_romfiles = common_romfile.as_archive(progress_bar, None).await?;
    let entries: Vec<(String, u64, String)> = archive_romfiles
        .iter()
        .map(|entry| (entry.path.clone(), entry.size, entry.crc.clone()))
        .collect();
    let mut game_ids: Vec<i64> = roms.iter().map(|rom| rom.game_id).collect();
    game_ids.sort_unstable();
    game_ids.dedup();
    let games_by_id: HashMap<i64, Game> = find_games_by_ids(connection, &game_ids)
        .await
        .into_iter()
        .map(|game| (game.id, game))
        .collect();
    let need_md5 = roms.iter().any(|rom| rom.md5.is_some());
    let need_sha1 = roms.iter().any(|rom| rom.sha1.is_some());
    let mut hash_cache = ArchiveHashCache::new(false, need_md5, need_sha1);
    let mut used: HashSet<String> = HashSet::new();
    for rom in &roms {
        if !entries
            .iter()
            .any(|(path, _, _)| entry_matches(path, &rom.name))
        {
            continue;
        }
        let game_name = games_by_id.get(&rom.game_id).map(|g| g.name.as_str());
        let (path, _, _) = resolve_rom_entry_cached(
            connection,
            progress_bar,
            &common_romfile.path,
            &entries,
            rom,
            game_name,
            Some(&mut hash_cache),
        )
        .await?;
        used.insert(path);
    }
    for archive_romfile in archive_romfiles
        .iter()
        .filter(|entry| !used.contains(&entry.path))
    {
        archive_romfile.delete_file(progress_bar).await?;
    }
    common_romfile
        .update(connection, progress_bar, romfile_id)
        .await?;
    Ok(())
}

async fn delete_rom(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    rom: &Rom,
    archive_romfile: &Option<Romfile>,
) -> Result<()> {
    if let Some(archive_romfile) = archive_romfile {
        let archive = archive_romfile.as_common(connection).await?;
        archive
            .as_archive(progress_bar, Some(rom))
            .await?
            .first()
            .with_context(|| format!("Failed to find \"{}\" in \"{archive}\"", rom.name))?
            .delete_file(progress_bar)
            .await?;
    } else {
        find_romfile_by_id(connection, rom.romfile_id.unwrap())
            .await
            .as_common(connection)
            .await?
            .delete(progress_bar, false)
            .await?;
    }
    update_rom_romfile(connection, rom.id, None).await;
    Ok(())
}

#[cfg(test)]
pub(crate) mod merged_set;
#[cfg(test)]
mod tests;
