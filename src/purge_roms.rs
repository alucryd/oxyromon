use super::alloy::{imported_recipes, is_recipe, payload, warn_unbuildable};
use super::common::*;
use super::config::*;
use super::database::*;
use super::mimetype::{ORE_EXTENSION, WUA_EXTENSION, has_extension};
use super::model::{Romfile, RomfileType};
use super::ore::{recount_games, recount_store};
use super::progress::*;
use super::prompt::*;
use super::util::*;
use super::wux::STORE_DIR;
use anyhow::{Context, Result, bail};
use clap::{Arg, ArgAction, ArgMatches, Command};
use indicatif::ProgressBar;
use sqlx::sqlite::SqliteConnection;
use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

mod plan;

use plan::Reviewed;
#[cfg(feature = "server")]
pub(crate) use plan::{PurgePlan, plan};

pub fn subcommand() -> Command {
    Command::new("purge-roms")
        .about("Forget missing ROM files, and permanently delete trashed, orphan and untracked files")
        .after_help(
            "Deleted files can't be restored. Every option but --foreign works on the files \
             oxyromon tracks. Whichever you pick, the update partitions no Wii U WUA uses any \
             more are deleted as well.\nEach deletion is prompted for, and the default answer is No.",
        )
        .arg(
            Arg::new("MISSING")
                .short('m')
                .long("missing")
                .help("Forget the ROM files that are gone from disk")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("ORPHAN")
                .short('o')
                .long("orphan")
                .help("Permanently delete the tracked files no game uses, outside the trash")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("TRASH")
                .short('t')
                .long("trash")
                .help("Permanently delete the tracked files in the trash directories")
                .required(false)
                .action(ArgAction::SetTrue),
        )
        .arg(
            Arg::new("FOREIGN")
                .short('f')
                .long("foreign")
                .help("Permanently delete every file under the global ROM_DIRECTORY that oxyromon doesn't track, saves, manuals and other non-ROM files included")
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
        // the web UI's: the fingerprint of the plan that was reviewed, whose
        // files alone may go
        .arg(
            Arg::new("REVIEWED")
                .long("reviewed")
                .value_name("FINGERPRINT")
                .hide(true)
                .required(false)
                .num_args(1),
        )
}

/// What to purge.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Selection {
    pub missing: bool,
    pub orphan: bool,
    pub trash: bool,
    pub foreign: bool,
}

pub async fn main(
    connection: &mut SqliteConnection,
    matches: &ArgMatches,
    progress_bar: &ProgressBar,
) -> Result<()> {
    let answer_yes = matches.get_flag("YES");
    let selection = Selection {
        missing: matches.get_flag("MISSING"),
        orphan: matches.get_flag("ORPHAN"),
        trash: matches.get_flag("TRASH"),
        foreign: matches.get_flag("FOREIGN"),
    };
    let reviewed = match matches.get_one::<String>("REVIEWED") {
        Some(fingerprint) => {
            let plan = plan::plan(connection, progress_bar, selection).await?;
            if plan.fingerprint != *fingerprint {
                bail!(
                    "The files changed since you reviewed them. Nothing was purged, review again"
                );
            }
            Some(plan.reviewed())
        }
        None => None,
    };
    let mut purge = Purge::new(answer_yes, reviewed);
    let outcome = purge_selection(connection, progress_bar, &mut purge, selection).await;
    // an error that ends the purge doesn't hide the files that already failed
    match (outcome, purge.finish()) {
        (Err(error), Err(failures)) => Err(error.context(failures)),
        (outcome, failures) => outcome.and(failures),
    }
}

async fn purge_selection(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    purge: &mut Purge,
    selection: Selection,
) -> Result<()> {
    let Selection {
        missing,
        orphan,
        trash,
        foreign,
    } = selection;
    if missing {
        purge_missing_romfiles(connection, progress_bar, purge).await?;
    }
    if trash {
        let romfiles = find_romfiles_in_trash(connection).await;
        purge_romfiles(connection, progress_bar, purge, "trashed", romfiles).await?;
    }
    if orphan {
        let romfiles = find_orphan_romfiles(connection).await;
        purge_romfiles(connection, progress_bar, purge, "orphan", romfiles).await?;
    }
    if foreign {
        purge_foreign_romfiles(connection, progress_bar, purge).await?;
    }
    if missing || trash || orphan || foreign {
        purge_unused_update_partitions(connection, progress_bar, purge).await?;
    }
    for system in find_systems(connection).await {
        compute_system_completion(connection, progress_bar, &system).await?;
    }
    Ok(())
}

/// A purge under way.
struct Purge {
    answer_yes: bool,
    /// The files the user reviewed, which alone may go.
    reviewed: Option<Reviewed>,
    /// The files that can't be deleted, each with why.
    failures: Vec<String>,
}

impl Purge {
    fn new(answer_yes: bool, reviewed: Option<Reviewed>) -> Self {
        Self {
            answer_yes,
            reviewed,
            failures: vec![],
        }
    }

    /// Whether the file at `path`, and the row it belongs to if any, are as
    /// they were reviewed, if they had to be.
    fn allows(&self, progress_bar: &ProgressBar, romfile_id: Option<i64>, path: &Path) -> bool {
        let allowed = self
            .reviewed
            .as_ref()
            .is_none_or(|reviewed| reviewed.allows(romfile_id, path));
        if !allowed {
            print_skip(
                progress_bar,
                &format!(
                    "\"{}\" was not reviewed as it is now, keeping it",
                    path.display()
                ),
            );
        }
        allowed
    }

    /// Report a file that can't be deleted, for the others still to be.
    fn fail(&mut self, progress_bar: &ProgressBar, error: &anyhow::Error) {
        let failure = format!("{error:#}");
        print_error(progress_bar, &failure);
        self.failures.push(failure);
    }

    fn finish(self) -> Result<()> {
        const LISTED: usize = 5;
        let count = self.failures.len();
        if count == 0 {
            return Ok(());
        }
        let mut listed = self.failures[..count.min(LISTED)].join("; ");
        if count > LISTED {
            listed.push_str(&format!("; and {} more", count - LISTED));
        }
        bail!("{count} file(s) could not be deleted and remain: {listed}")
    }
}

/// Whether there is no file at `path`: an error when that can't be told, as in
/// a directory that can't be read.
fn is_gone(path: &Path) -> std::io::Result<bool> {
    match path.metadata() {
        Ok(metadata) => Ok(!metadata.is_file()),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(true)
        }
        Err(error) => Err(error),
    }
}

/// The symlink above `path` that leads to no directory, as when the disk it is on is
/// not mounted: what is behind it is away, not missing.
fn find_broken_symlink(path: &Path) -> Option<&Path> {
    path.ancestors()
        .skip(1)
        .find(|directory| directory.is_symlink() && !directory.is_dir())
}

/// Whether `path` is in a legacy update partition store.
fn is_in_update_store(path: &Path) -> bool {
    path.ancestors()
        .skip(1)
        .any(|directory| directory.ends_with(STORE_DIR))
}

/// The rows whose file is gone from disk, each with where it would be.
async fn find_missing_romfiles(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
) -> Result<Vec<(Romfile, PathBuf)>> {
    let romfiles = find_romfiles(connection).await;
    let mut unreachable_directories = HashMap::new();
    let system_ids: HashSet<_> = romfiles.iter().map(|romfile| romfile.system_id).collect();
    for system_id in system_ids {
        let mut directory = unreachable_rom_directory(connection, system_id).await;
        // a system with a directory of its own can have files left under the global one
        if directory.is_none() && system_id.is_some() {
            directory = unreachable_rom_directory(connection, None).await;
        }
        if let Some(directory) = directory {
            unreachable_directories.insert(system_id, directory);
        }
    }
    let mut warned_directories = HashSet::new();
    let mut missing = vec![];
    for romfile in romfiles {
        let path = romfile.as_common(connection).await?.path;
        match is_gone(&path) {
            Ok(true) => {
                // its file is away, not missing: its row waits for it
                let (directory, reason) =
                    if let Some(directory) = unreachable_directories.get(&romfile.system_id) {
                        (directory.as_path(), "is missing or empty")
                    } else if let Some(symlink) = find_broken_symlink(&path) {
                        (symlink, "is a symlink that leads to no directory")
                    } else {
                        missing.push((romfile, path));
                        continue;
                    };
                if warned_directories.insert(directory.to_path_buf()) {
                    print_warning(
                        progress_bar,
                        &format!(
                            "\"{}\" {reason}, as when its disk is not mounted, keeping its ROM files",
                            directory.display()
                        ),
                    );
                }
            }
            Ok(false) => {}
            Err(error) => print_warning(
                progress_bar,
                &format!(
                    "Failed to look for \"{}\", keeping it: {error}",
                    path.display()
                ),
            ),
        }
    }
    Ok(missing)
}

async fn purge_missing_romfiles(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    purge: &mut Purge,
) -> Result<()> {
    print_subheader(progress_bar, "Processing missing ROM files");

    let kept_directories = get_kept_directories(connection).await?;
    let recipes = imported_recipes(connection).await;
    let mut stores = HashSet::new();
    let mut count = 0;

    for (romfile, path) in find_missing_romfiles(connection, progress_bar).await? {
        // looked at again under the write lock, as in purge_romfiles
        let mut transaction = try_begin_immediate_transaction(connection).await?;
        let rows = find_romfiles_by_path(&mut transaction, &romfile.path).await;
        if !rows.iter().any(|row| row.id == romfile.id)
            || !is_gone(&path).unwrap_or(false)
            || !purge.allows(progress_bar, Some(romfile.id), &path)
        {
            continue;
        }
        if let Some(store) = store_of_ore(&path) {
            stores.insert(store);
        }
        warn_unbuildable(&mut transaction, progress_bar, &recipes, romfile.id).await;
        delete_romfile_by_id(&mut transaction, romfile.id).await;
        commit_transaction(transaction).await;
        if let Some(directory) = path.parent() {
            remove_empty_directories(directory, &kept_directories).await?;
        }
        count += 1;
    }

    if count > 0 {
        print_success(
            progress_bar,
            &format!("Deleted {} missing ROM file(s) from the database", count),
        );
    }

    recount_stores(progress_bar, purge, stores).await
}

/// `romfiles`, trashed or orphan, with the payload files of the recipes among
/// them, which go with their recipe only.
async fn with_payloads(
    connection: &mut SqliteConnection,
    mut romfiles: Vec<Romfile>,
) -> Result<Vec<Romfile>> {
    // A folder named Trash inside a recipe says nothing about whether
    // the recipe itself is trashed. Select the payload by its parent.
    let selected: HashSet<_> = romfiles.iter().map(|file| file.id).collect();
    romfiles.retain(|file| {
        file.romfile_type != RomfileType::Patch as i64
            || file.parent_id.is_none_or(|id| selected.contains(&id))
    });
    let mut children = Vec::new();
    for parent in &romfiles {
        if parent.romfile_type != RomfileType::Romfile as i64 || !is_recipe(Path::new(&parent.path))
        {
            continue;
        }
        let root = payload::folder(&parent.as_common(connection).await?.path);
        for child in find_romfiles_by_parent_id(connection, parent.id).await {
            if child.romfile_type == RomfileType::Patch as i64 {
                let path = child.as_common(connection).await?.path;
                payload::validate(&root, path.strip_prefix(&root)?)?;
                if !selected.contains(&child.id) {
                    children.push(child);
                }
            }
        }
    }
    romfiles.extend(children);
    Ok(romfiles)
}

async fn purge_romfiles(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    purge: &mut Purge,
    label: &str,
    romfiles: Vec<Romfile>,
) -> Result<()> {
    print_subheader(progress_bar, &format!("Processing {} ROM files", label));

    let romfiles = with_payloads(connection, romfiles).await?;
    let mut count = 0;

    if !romfiles.is_empty() {
        print_subheader(progress_bar, "Summary:");
        for romfile in &romfiles {
            print_info(progress_bar, &romfile.path);
        }

        if purge.answer_yes || confirm(false)? {
            let kept_directories = get_kept_directories(connection).await?;
            let recipes = imported_recipes(connection).await;
            let mut stores = HashSet::new();

            for romfile in &romfiles {
                // another run may have changed it while the prompt waited: the
                // write lock lets none do so between this look and the deletion
                let mut transaction = try_begin_immediate_transaction(connection).await?;
                if !is_as_listed(&mut transaction, romfile).await {
                    print_skip(
                        progress_bar,
                        &format!("\"{}\" was moved or is used now, keeping it", romfile.path),
                    );
                    continue;
                }
                let common_romfile = romfile.as_common(&mut transaction).await?;
                if common_romfile.path.is_file()
                    && purge.allows(progress_bar, Some(romfile.id), &common_romfile.path)
                {
                    let path = common_romfile.path.clone();
                    if let Some(store) = store_of_ore(&path) {
                        stores.insert(store);
                    }
                    // Delete the file first, then commit its row's deletion in
                    // its own short transaction: a later failure can no longer
                    // roll a deleted row back to a file already gone (#471).
                    warn_unbuildable(&mut transaction, progress_bar, &recipes, romfile.id).await;
                    if let Err(error) = common_romfile.delete(progress_bar, false).await {
                        purge.fail(progress_bar, &error);
                        continue;
                    }
                    delete_romfile_by_id(&mut transaction, romfile.id).await;
                    commit_transaction(transaction).await;
                    if let Some(directory) = path.parent() {
                        remove_empty_directories(directory, &kept_directories).await?;
                    }
                    count += 1;
                }
            }

            if count > 0 {
                print_success(
                    progress_bar,
                    &format!("Deleted {} {} ROM file(s)", count, label),
                );
            }

            return recount_stores(progress_bar, purge, stores).await;
        }
    }

    Ok(())
}

/// Whether `romfile`, listed as an orphan or as trashed, still is: its row has
/// the same path, and nothing uses it unless it is in the trash.
async fn is_as_listed(connection: &mut SqliteConnection, romfile: &Romfile) -> bool {
    let is_listed = |rows: Vec<Romfile>| rows.iter().any(|row| row.id == romfile.id);
    is_listed(find_romfiles_by_path(connection, &romfile.path).await)
        && !is_listed(
            find_used_romfiles_by_paths(connection, std::slice::from_ref(&romfile.path)).await,
        )
}

/// The files under `rom_directory` that are not `known`. An ORE store's
/// segments and index belong to the thin OREs beneath it, which the database
/// knows, never to it; legacy update partition stores are swept separately.
fn find_foreign_files(rom_directory: &Path, known: &HashSet<PathBuf>) -> Vec<PathBuf> {
    WalkDir::new(rom_directory)
        .into_iter()
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path().to_path_buf())
        .filter(|path| path.is_file() && !known.contains(path))
        .filter(|path| {
            !is_in_update_store(path)
                && !path
                    .components()
                    .any(|component| component.as_os_str() == ore_rs::STORE_DIR)
        })
        .collect()
}

async fn purge_foreign_romfiles(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    purge: &mut Purge,
) -> Result<()> {
    print_subheader(progress_bar, "Processing foreign ROM files");
    let rom_directory = get_rom_directory(connection).await;
    let mut data_version = get_data_version(connection).await?;
    let mut known = find_known_paths(connection, &rom_directory).await;
    let mut emptied_directories: HashSet<PathBuf> = HashSet::new();
    let mut stores = HashSet::new();
    let mut count = 0;
    for path in find_foreign_files(&rom_directory, &known) {
        let relative_path = path
            .strip_prefix(&rom_directory)
            .context("Failed to retrieve relative path")?;
        print_action(
            progress_bar,
            &format!("Foreign file found: \"{}\"", relative_path.display()),
        );
        if purge.answer_yes || confirm(false)? {
            // looked at again under the write lock, as in purge_romfiles
            let mut transaction = try_begin_immediate_transaction(connection).await?;
            let current_version = get_data_version(&mut transaction).await?;
            if current_version != data_version {
                known = find_known_paths(&mut transaction, &rom_directory).await;
                data_version = current_version;
            }
            // a link is still there when its target was deleted before it
            if known.contains(&path) || path.symlink_metadata().is_err() {
                commit_transaction(transaction).await;
                print_skip(
                    progress_bar,
                    &format!(
                        "\"{}\" was moved or is used now, keeping it",
                        relative_path.display()
                    ),
                );
                continue;
            }
            if !purge.allows(progress_bar, None, &path) {
                continue;
            }
            if let Some(store) = store_of_ore(&path) {
                stores.insert(store);
            }
            if let Err(error) = remove_file(progress_bar, &path, false).await {
                purge.fail(progress_bar, &error);
                continue;
            }
            commit_transaction(transaction).await;
            if let Some(directory) = path.parent() {
                emptied_directories.insert(directory.to_path_buf());
            }
            count += 1;
        }
    }
    // once the walk is over, so that no directory is deleted while being read
    let kept_directories = get_kept_directories(connection).await?;
    for directory in &emptied_directories {
        remove_empty_directories(directory, &kept_directories).await?;
    }
    if count > 0 {
        print_success(
            progress_bar,
            &format!(
                "Deleted {} foreign ROM file(s) from the ROM directory",
                count
            ),
        );
    }
    recount_stores(progress_bar, purge, stores).await
}

/// Every file some row could refer to, whether it exists or not: each row's
/// path under the global `ROM_DIRECTORY`, which a system's rows written
/// before it had a directory of its own are relative to, as are some written
/// since; and under its system's, or for a row with no system, under every
/// system's, as import stored the rows it trashed before they recorded one.
async fn find_known_paths(
    connection: &mut SqliteConnection,
    rom_directory: &Path,
) -> HashSet<PathBuf> {
    let mut system_rom_directories: HashMap<i64, PathBuf> = HashMap::new();
    for system in find_systems(connection).await {
        let system_rom_directory = get_system_rom_directory(connection, Some(system.id)).await;
        system_rom_directories.insert(system.id, system_rom_directory);
    }
    let all_rom_directories: HashSet<PathBuf> = system_rom_directories.values().cloned().collect();
    let mut known = HashSet::new();
    for romfile in find_romfiles(connection).await {
        known.insert(rom_directory.join(&romfile.path));
        match romfile.system_id {
            Some(system_id) => {
                let system_rom_directory = match system_rom_directories.entry(system_id) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => {
                        entry.insert(get_system_rom_directory(connection, Some(system_id)).await)
                    }
                };
                known.insert(system_rom_directory.join(&romfile.path));
            }
            None => {
                for system_rom_directory in &all_rom_directories {
                    known.insert(system_rom_directory.join(&romfile.path));
                }
            }
        }
    }
    known
}

/// The legacy `.update-partitions` entries that no WUA in the database names,
/// but for those in `leaving`, by row, which the purge takes first. Fails
/// closed: if any WUA cannot be read, there are none.
async fn find_unused_update_partitions(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    leaving: &HashSet<i64>,
) -> Vec<PathBuf> {
    let rom_directory = get_rom_directory(connection).await;
    let entries: Vec<PathBuf> = WalkDir::new(&rom_directory)
        .into_iter()
        .filter_map(|e| e.ok())
        .map(|e| e.path().to_path_buf())
        .filter(|path| is_in_update_store(path))
        .filter(|path| path.is_file())
        .collect();
    if entries.is_empty() {
        return entries;
    }

    // Collect every entry named by any WUA in the database. Fail closed if
    // any WUA cannot be opened or parsed so its entries stay intact.
    let mut referenced: HashSet<String> = HashSet::new();
    let mut rom_directories = RomDirectories::default();
    for romfile in find_romfiles(connection).await {
        if !has_extension(Path::new(&romfile.path), WUA_EXTENSION) || leaving.contains(&romfile.id)
        {
            continue;
        }
        let path = rom_directories
            .resolve(connection, romfile.system_id, &romfile.path)
            .await;
        match wux_rs::store_entries(&path) {
            Ok(entries) => referenced.extend(entries),
            Err(error) => {
                print_warning(
                    progress_bar,
                    &format!(
                        "Failed to read \"{}\", keeping every update partition: {error}",
                        path.display()
                    ),
                );
                return vec![];
            }
        }
    }
    entries
        .into_iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_none_or(|name| !referenced.contains(name))
        })
        .collect()
}

/// Delete the update partitions no WUA uses, and their store directory once
/// empty.
async fn purge_unused_update_partitions(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    purge: &mut Purge,
) -> Result<()> {
    let rom_directory = get_rom_directory(connection).await;
    let kept_directories = get_kept_directories(connection).await?;
    let mut count = 0;
    let mut data_version = get_data_version(connection).await?;
    let mut unused = find_unused_update_partitions(connection, progress_bar, &HashSet::new()).await;
    for path in unused.clone() {
        let relative_path = path
            .strip_prefix(&rom_directory)
            .context("Failed to retrieve relative path")?;
        print_action(
            progress_bar,
            &format!(
                "Unused update partition found: \"{}\"",
                relative_path.display()
            ),
        );
        if purge.answer_yes || confirm(false)? {
            // looked at again under the write lock, as in purge_romfiles
            let mut transaction = try_begin_immediate_transaction(connection).await?;
            let current_version = get_data_version(&mut transaction).await?;
            if current_version != data_version {
                unused =
                    find_unused_update_partitions(&mut transaction, progress_bar, &HashSet::new())
                        .await;
                data_version = current_version;
            }
            if !unused.contains(&path) {
                print_skip(
                    progress_bar,
                    &format!("\"{}\" is used now, keeping it", relative_path.display()),
                );
            } else if purge.allows(progress_bar, None, &path) {
                match remove_file(progress_bar, &path, false).await {
                    Ok(()) => count += 1,
                    Err(error) => purge.fail(progress_bar, &error),
                }
            }
            commit_transaction(transaction).await;
        }
        if let Some(directory) = path.parent() {
            remove_empty_directories(directory, &kept_directories).await?;
        }
    }
    if count > 0 {
        print_success(
            progress_bar,
            &format!("Deleted {} unused update partition(s)", count),
        );
    }
    Ok(())
}

/// The ORE store whose chunks a game at `path` was using, if it had one:
/// a thin ORE names its store in its header, but a deleted file cannot be
/// read, so the nearest store above its path stands in. Only OREs ask.
fn store_of_ore(path: &Path) -> Option<PathBuf> {
    has_extension(path, ORE_EXTENSION)
        .then(|| ore_rs::find_store(path))
        .flatten()
}

/// Count the games of every store in `stores` again: a game purged never
/// gave its chunks back, and the sizes the store reports divide by the
/// references it still holds. One recount per store, however many of its
/// games left. A store no game uses goes, but for one the review didn't list.
async fn recount_stores(
    progress_bar: &ProgressBar,
    purge: &Purge,
    stores: HashSet<PathBuf>,
) -> Result<()> {
    for store in stores {
        let name = store.display().to_string();
        print_action(progress_bar, &format!("Recounting \"{name}\""));
        let recounted = match &purge.reviewed {
            Some(reviewed) if !reviewed.lists(&store) => {
                recount_games(progress_bar, &store).await.map(|_| ())
            }
            _ => recount_store(progress_bar, &store).await.map(|_| ()),
        };
        stop_action(progress_bar);
        // another run may delete it at any time, even as it is read. One that can't be
        // looked at is not known to be gone
        if !matches!(store.try_exists(), Ok(false)) {
            recounted?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
