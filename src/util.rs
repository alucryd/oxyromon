use super::common::*;
use super::config::*;
use super::database::*;
use super::mimetype::*;
use super::model::*;
use super::progress::*;
use super::wux::update_nus_games_completion;

use anyhow::{Context, Result, bail};
use indicatif::ProgressBar;
use num_traits::FromPrimitive;
use rayon::prelude::*;
use regex::Regex;
use sqlx::sqlite::SqliteConnection;
use std::cmp::Ordering;
use std::collections::HashSet;
use std::io::{ErrorKind, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;
use tempfile::{TempDir, TempPath};
use tokio::fs;
use tokio::fs::File;

static SYSTEM_NAME_REGEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(Non-Redump - |Unofficial - )?([^()]+)( \(.*\))?$").unwrap());

pub async fn get_canonicalized_path<P: AsRef<Path>>(path: &P) -> Result<PathBuf> {
    let canonicalized_path = path.as_ref().canonicalize().with_context(|| {
        format!(
            "Failed to get canonicalized path for \"{}\"",
            path.as_ref().display()
        )
    })?;
    Ok(canonicalized_path)
}

/// Whether both paths lead to one file, through a symlink or, where the file
/// system ignores case, under another case. Two hard links are two files.
pub fn paths_refer_to_same_file(left: &Path, right: &Path) -> bool {
    if left == right {
        return true;
    }
    match (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

#[cfg(test)]
pub async fn open_file<P: AsRef<Path>>(path: &P) -> Result<File> {
    let file = File::open(path.as_ref())
        .await
        .with_context(|| format!("Failed to open \"{}\"", path.as_ref().display()))?;
    Ok(file)
}

pub fn open_file_sync<P: AsRef<Path>>(path: &P) -> Result<std::fs::File> {
    let file = std::fs::File::open(path.as_ref())
        .with_context(|| format!("Failed to open \"{}\"", path.as_ref().display()))?;
    Ok(file)
}

pub fn get_reader_sync<P: AsRef<Path>>(path: &P) -> Result<std::io::BufReader<std::fs::File>> {
    let f = open_file_sync(path)?;
    Ok(std::io::BufReader::new(f))
}

pub async fn create_file<P: AsRef<Path>>(
    progress_bar: &ProgressBar,
    path: &P,
    quiet: bool,
) -> Result<File> {
    if !quiet {
        print_action(
            progress_bar,
            &format!("Creating \"{}\"", path.as_ref().display()),
        );
    }
    let directory = path.as_ref().parent().unwrap();
    if !directory.is_dir() {
        create_directory(progress_bar, &directory, quiet).await?;
    }
    let file = File::create(path)
        .await
        .with_context(|| format!("Failed to create \"{}\"", path.as_ref().display()))?;
    Ok(file)
}

/// Copies a file, replacing what is at the destination, if anything, only once
/// the copy is whole. Written through, a hard link or a symlink there would
/// empty the file it leads to, the source itself included.
pub async fn copy_file<P: AsRef<Path>, Q: AsRef<Path>>(
    progress_bar: &ProgressBar,
    old_path: &P,
    new_path: &Q,
    quiet: bool,
) -> Result<()> {
    let (old_path, new_path) = (old_path.as_ref(), new_path.as_ref());
    // through a symlinked folder, the source may be there already; a symlink to
    // it is no copy, and is replaced
    if old_path == new_path
        || (!new_path.is_symlink() && paths_refer_to_same_file(old_path, new_path))
    {
        return Ok(());
    }
    let new_directory = new_path.parent().unwrap();
    if !new_directory.is_dir() {
        create_directory(progress_bar, &new_directory, quiet).await?;
    }
    if !quiet {
        print_action(
            progress_bar,
            &format!("Copying to \"{}\"", new_path.display()),
        );
    }
    let failed = || {
        format!(
            "Failed to copy \"{}\" to \"{}\"",
            old_path.display(),
            new_path.display()
        )
    };
    // a new file is written in place, which lets macOS clone it
    if new_path.symlink_metadata().is_err() {
        fs::copy(old_path, new_path).await.with_context(failed)?;
        return Ok(());
    }
    let staged = create_part_file(new_directory)?.into_temp_path();
    fs::copy(old_path, &staged).await.with_context(failed)?;
    staged
        .persist(new_path)
        .map_err(|err| err.error)
        .with_context(failed)?;
    Ok(())
}

/// Whether `path` is a symlink that leads to the same file as `destination`,
/// and not `destination` itself, which the same name in another case can be.
fn is_symlink_to(path: &Path, destination: &Path) -> bool {
    std::fs::read_link(path).is_ok_and(|target| {
        std::fs::read_link(destination).ok() != Some(target)
            && paths_refer_to_same_file(path, destination)
    })
}

/// Moves a file. A symlink to what is at the destination already stays where it
/// is: moved there, it would replace its own target and lead nowhere.
pub async fn rename_file<P: AsRef<Path>, Q: AsRef<Path>>(
    progress_bar: &ProgressBar,
    old_path: &P,
    new_path: &Q,
    quiet: bool,
) -> Result<()> {
    if is_symlink_to(old_path.as_ref(), new_path.as_ref()) {
        if !quiet {
            print_skip(
                progress_bar,
                &format!(
                    "Symlink to \"{}\", leaving both",
                    new_path.as_ref().display()
                ),
            );
        }
        return Ok(());
    }
    if old_path.as_ref() != new_path.as_ref() {
        let new_directory = new_path.as_ref().parent().unwrap();
        if !new_directory.is_dir() {
            create_directory(progress_bar, &new_directory, quiet).await?;
        }
        if !quiet {
            print_action(
                progress_bar,
                &format!("Moving to \"{}\"", new_path.as_ref().display()),
            );
        }
        let result = fs::rename(old_path, new_path).await;
        // rename doesn't work across filesystems: copy beside the
        // destination, rename that over it, then remove the source
        if result.is_err() {
            let (source, destination) = (
                old_path.as_ref().to_path_buf(),
                new_path.as_ref().to_path_buf(),
            );
            tokio::task::spawn_blocking(move || replace_via_sibling(&source, &destination))
                .await
                .context("File move task failed")??;
            remove_file(progress_bar, old_path, quiet).await?;
        }
    }
    Ok(())
}

/// An exclusively created, randomly named file in `parent`, so a planted
/// symlink is never followed; persisted onto its destination when complete.
pub fn create_part_file(parent: &Path) -> Result<tempfile::NamedTempFile> {
    if !parent.is_dir() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("Failed to create \"{}\"", parent.display()))?;
    }
    tempfile::Builder::new()
        .prefix(".oxyromon-")
        .suffix(".part")
        .make_in(parent, |path| {
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(path)
        })
        .with_context(|| {
            format!(
                "Failed to create temporary file in \"{}\"",
                parent.display()
            )
        })
}

/// Files replaced just before a transaction is committed, each by one rename.
/// Dropped, by an error or a panic, it puts them all back, unless it is
/// [kept](Self::keep).
#[derive(Default)]
pub struct Swap {
    steps: Vec<SwapStep>,
    /// The private names, deleted when dropped, by then those of the files that
    /// lost: replaced ones when kept, new ones when put back.
    files: Vec<TempPath>,
}

enum SwapStep {
    CreatedDirectory(PathBuf),
    RemovedDirectory(PathBuf, std::fs::Permissions),
    /// Where a file was, and where it is now.
    Renamed(PathBuf, PathBuf),
}

impl Swap {
    /// Moves the file at `path`, if any, under a private name in `directory`,
    /// on the same file system.
    pub fn set_aside(&mut self, path: &Path, directory: &Path) -> Result<()> {
        if path
            .symlink_metadata()
            .is_err_and(|error| error.kind() == ErrorKind::NotFound)
        {
            return Ok(());
        }
        let aside = create_part_file(directory)?.into_temp_path();
        self.rename(path, &aside)?;
        self.files.push(aside);
        Ok(())
    }

    pub fn remove_directory(&mut self, path: &Path) -> Result<()> {
        let permissions = path.metadata()?.permissions();
        std::fs::remove_dir(path)
            .with_context(|| format!("Failed to delete \"{}\"", path.display()))?;
        self.steps
            .push(SwapStep::RemovedDirectory(path.to_path_buf(), permissions));
        Ok(())
    }

    /// Puts a file staged on the same file system at `path`, where there must
    /// be nothing, not even a broken link, creating the directories it needs.
    pub fn place(&mut self, staged: TempPath, path: &Path) -> Result<()> {
        if path.symlink_metadata().is_ok() {
            bail!("\"{}\" already exists", path.display());
        }
        let missing: Vec<&Path> = path
            .ancestors()
            .skip(1)
            .take_while(|directory| !directory.is_dir())
            .collect();
        for directory in missing.into_iter().rev() {
            std::fs::create_dir(directory)
                .with_context(|| format!("Failed to create \"{}\"", directory.display()))?;
            self.steps
                .push(SwapStep::CreatedDirectory(directory.to_path_buf()));
        }
        self.rename(&staged, path)?;
        self.files.push(staged);
        Ok(())
    }

    fn rename(&mut self, from: &Path, to: &Path) -> Result<()> {
        std::fs::rename(from, to).with_context(|| {
            format!(
                "Failed to move \"{}\" to \"{}\"",
                from.display(),
                to.display()
            )
        })?;
        self.steps
            .push(SwapStep::Renamed(from.to_path_buf(), to.to_path_buf()));
        Ok(())
    }

    /// Once the transaction is committed: deletes the files replaced, or
    /// leaves those it cannot delete with a warning.
    pub fn keep(mut self, progress_bar: &ProgressBar) {
        self.steps.clear();
        for file in self.files.drain(..) {
            let path = file.to_path_buf();
            // the private name of a file put in its place is gone
            if let Err(error) = file.close()
                && error.kind() != ErrorKind::NotFound
            {
                print_warning(
                    progress_bar,
                    &format!("Failed to delete \"{}\": {error}", path.display()),
                );
            }
        }
    }
}

impl Drop for Swap {
    fn drop(&mut self) {
        for step in self.steps.drain(..).rev() {
            let (from, to) = match step {
                // not empty when something else was put in it meanwhile
                SwapStep::CreatedDirectory(directory) => {
                    let _ = std::fs::remove_dir(directory);
                    continue;
                }
                SwapStep::RemovedDirectory(directory, permissions) => {
                    if let Err(error) = std::fs::create_dir(&directory)
                        .and_then(|()| std::fs::set_permissions(&directory, permissions))
                    {
                        log::error!("Failed to recreate \"{}\": {error}", directory.display());
                    }
                    continue;
                }
                SwapStep::Renamed(from, to) => (from, to),
            };
            if let Err(error) = std::fs::rename(&to, &from) {
                log::error!(
                    "Failed to move \"{}\" back to \"{}\": {error}",
                    to.display(),
                    from.display()
                );
                // what could not be put back is not deleted either
                for file in &mut self.files {
                    file.disable_cleanup(true);
                }
            }
        }
    }
}

/// Copies `source` beside `destination` and renames it over it, so the
/// destination is replaced whole or not at all, across filesystems too.
pub fn replace_via_sibling(source_path: &Path, destination: &Path) -> Result<()> {
    let parent = match destination.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    let mut source = open_file_sync(&source_path)?;
    let mut sibling = create_part_file(parent)?;
    let sibling_path = sibling.path().to_path_buf();
    std::io::copy(&mut source, &mut sibling).with_context(|| {
        format!(
            "Failed to copy \"{}\" to \"{}\"",
            source_path.display(),
            sibling_path.display()
        )
    })?;
    sibling
        .flush()
        .with_context(|| format!("Failed to flush \"{}\"", sibling_path.display()))?;
    // as fs::copy does: a move keeps the source's permissions
    let permissions = source
        .metadata()
        .with_context(|| format!("Failed to read \"{}\"", source_path.display()))?
        .permissions();
    sibling
        .as_file()
        .set_permissions(permissions)
        .with_context(|| {
            format!(
                "Failed to set permissions on \"{}\"",
                sibling_path.display()
            )
        })?;
    sibling
        .persist(destination)
        .map_err(|err| err.error)
        .with_context(|| {
            format!(
                "Failed to persist \"{}\" to \"{}\"",
                sibling_path.display(),
                destination.display()
            )
        })?;
    Ok(())
}

pub async fn remove_file<P: AsRef<Path>>(
    progress_bar: &ProgressBar,
    path: &P,
    quiet: bool,
) -> Result<()> {
    if !quiet {
        print_action(
            progress_bar,
            &format!("Deleting \"{}\"", path.as_ref().display()),
        );
    }
    fs::remove_file(path)
        .await
        .with_context(|| format!("Failed to delete \"{}\"", path.as_ref().display()))?;
    Ok(())
}

pub async fn create_directory<P: AsRef<Path>>(
    progress_bar: &ProgressBar,
    path: &P,
    quiet: bool,
) -> Result<()> {
    if !quiet {
        print_action(
            progress_bar,
            &format!("Creating \"{}\"", path.as_ref().display()),
        );
    }
    if !path.as_ref().is_dir() {
        fs::create_dir_all(path)
            .await
            .with_context(|| format!("Failed to create \"{}\"", path.as_ref().display()))?;
    }
    Ok(())
}

/// A fresh temporary directory under an already-resolved parent.
///
/// The server's upload paths resolve `TMP_DIRECTORY` before streaming a body
/// they may have to reject, and release the connection long before the bytes
/// land, so they cannot borrow it again per file. They share this helper with
/// `create_tmp_directory`, keeping every temporary directory on one path.
pub async fn create_tmp_directory_in(parent: &Path) -> Result<TempDir> {
    TempDir::new_in(parent).context("Failed to create temp directory")
}

pub async fn create_tmp_directory(connection: &mut SqliteConnection) -> Result<TempDir> {
    create_tmp_directory_in(&get_tmp_directory(connection).await).await
}

pub async fn remove_directory<P: AsRef<Path>>(
    progress_bar: &ProgressBar,
    path: &P,
    quiet: bool,
) -> Result<()> {
    if !quiet {
        print_action(
            progress_bar,
            &format!("Deleting \"{}\"", path.as_ref().display()),
        );
    }
    fs::remove_dir_all(path)
        .await
        .with_context(|| format!("Failed to delete \"{}\"", path.as_ref().display()))?;
    Ok(())
}

/// Whether a name read from untrusted DAT or IRD input can be joined into a
/// managed directory: a relative path whose every `/` or `\` separated part,
/// the latter because DATs come from Windows tools, is a plain name. JB
/// subfolders, which IRD ROM names describe, are legitimate; traversal,
/// current-directory, absolute paths and drive prefixes are not.
pub fn is_safe_relative_name(name: &str) -> bool {
    // Path folds `.` away and, on Unix, is deaf to `\`: split on both
    // separators and refuse what it hides. An empty `/` part is legitimate,
    // No-Intro names such as ".hack//G.U." have one; an empty `\` part is a
    // Windows separator around an absolute or trailing name, and the empty
    // name splits to one empty part too.
    Path::new(name)
        .components()
        .all(|component| matches!(component, Component::Normal(_)))
        && name.split('\\').all(|part| !part.is_empty())
        && !name
            .split(['/', '\\'])
            // Windows trims a part's trailing dots and spaces: `.. ` is `..` there
            .any(|part| !part.is_empty() && part.trim_end_matches(['.', ' ']).is_empty())
}

pub async fn get_system_directory(
    connection: &mut SqliteConnection,
    system: &System,
) -> Result<PathBuf> {
    let system_name = match &system.custom_name {
        Some(custom_name) => {
            if get_bool(connection, "GROUP_SUBSYSTEMS", Some(system.id)).await {
                SYSTEM_NAME_REGEX
                    .captures(custom_name)
                    .unwrap()
                    .get(2)
                    .unwrap()
                    .as_str()
                    .to_owned()
            } else {
                custom_name.to_owned()
            }
        }
        None => {
            if get_bool(connection, "GROUP_SUBSYSTEMS", Some(system.id)).await {
                SYSTEM_NAME_REGEX
                    .captures(&system.name)
                    .unwrap()
                    .get(2)
                    .unwrap()
                    .as_str()
                    .to_owned()
            } else {
                system.name.trim().to_owned()
            }
        }
    };
    let system_directory = get_system_rom_directory(connection, Some(system.id))
        .await
        .join(system_name);
    Ok(system_directory)
}

pub async fn get_one_region_directory(
    connection: &mut SqliteConnection,
    system: &System,
) -> Result<PathBuf> {
    let one_region_directory = get_system_directory(connection, system).await?.join("1G1R");
    Ok(one_region_directory)
}

pub async fn get_trash_directory(
    connection: &mut SqliteConnection,
    system: Option<&System>,
) -> Result<PathBuf> {
    let trash_directory = match system {
        Some(system) => get_system_directory(connection, system)
            .await?
            .join("Trash"),
        None => get_rom_directory(connection).await.join("Trash"),
    };
    Ok(trash_directory)
}

/// Where `path` goes in `system`'s trash, or the ROM directory's without one:
/// under its file name, or when that is taken, as when an arcade parent and
/// clone own a file of the same name in their own directories, at its path
/// under the system directory, numbered if that is taken too. A file already
/// in the trash stays where it is.
pub async fn get_trash_path(
    connection: &mut SqliteConnection,
    system: Option<&System>,
    path: &Path,
) -> Result<PathBuf> {
    let trash_directory = get_trash_directory(connection, system).await?;
    if path.starts_with(&trash_directory) {
        return Ok(path.to_path_buf());
    }
    let file_name = PathBuf::from(path.file_name().unwrap());
    if !trash_directory.join(&file_name).exists() {
        return Ok(trash_directory.join(file_name));
    }
    let base_directory = match system {
        Some(system) => get_system_directory(connection, system).await?,
        None => get_rom_directory(connection).await,
    };
    let relative_path = match path.strip_prefix(&base_directory) {
        Ok(relative_path) => relative_path.to_path_buf(),
        Err(_) => file_name,
    };
    let mut trash_path = trash_directory.join(&relative_path);
    let mut index = 2;
    while trash_path.exists() {
        let stem = relative_path.file_stem().unwrap().to_string_lossy();
        let name = match relative_path.extension() {
            Some(extension) => format!("{} ({}).{}", stem, index, extension.to_string_lossy()),
            None => format!("{} ({})", stem, index),
        };
        trash_path = trash_directory.join(relative_path.with_file_name(name));
        index += 1;
    }
    Ok(trash_path)
}

/// The directories never removed when a purge or an import empties them: the ROM
/// directory, every system directory and every trash directory.
pub async fn get_kept_directories(connection: &mut SqliteConnection) -> Result<HashSet<PathBuf>> {
    let mut kept_directories = HashSet::from([
        get_rom_directory(connection).await,
        get_trash_directory(connection, None).await?,
    ]);
    for system in find_systems(connection).await {
        kept_directories.insert(get_system_directory(connection, &system).await?);
        kept_directories.insert(get_trash_directory(connection, Some(&system)).await?);
    }
    Ok(kept_directories)
}

/// Deletes the directories a sort, a purge or an import left empty, walking up
/// from `directory` until a kept or non-empty directory, or a symlink, which is
/// never deleted. Directories that no longer exist are walked past.
pub async fn remove_empty_directories(
    directory: &Path,
    kept_directories: &HashSet<PathBuf>,
) -> Result<()> {
    let mut directory = Some(directory);
    while let Some(dir) = directory {
        // never delete a kept directory, even an empty one
        if kept_directories.contains(dir) {
            break;
        }
        // never leave the kept directories: a stale path can point outside of them,
        // and starts_with is also true for a kept directory itself, hence both checks
        if !kept_directories.iter().any(|kept| dir.starts_with(kept)) {
            break;
        }
        // the user made a symlink, so it stays: on Windows remove_dir would delete it
        if dir.is_symlink() {
            break;
        }
        match fs::remove_dir(dir).await {
            Ok(()) => {}
            // already gone, e.g. a game directory deleted by hand before --missing,
            // or a file in its place
            Err(error)
                if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {}
            // not empty: stop climbing. remove_dir cannot recurse, so a file written
            // concurrently ends the walk instead of being deleted with the directory
            Err(error) if error.kind() == ErrorKind::DirectoryNotEmpty => break,
            // a mount point, or one whose parent is read-only, is refused whether files
            // are in it or not, and may have some when it cannot be read
            Err(_) if dir.read_dir().map_or(true, |mut e| e.next().is_some()) => break,
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("Failed to delete \"{}\"", dir.display()));
            }
        }
        directory = dir.parent();
    }
    Ok(())
}

pub fn is_update(progress_bar: &ProgressBar, old_version: &str, new_version: &str) -> bool {
    match new_version.cmp(old_version) {
        Ordering::Less => {
            print_skip(
                progress_bar,
                &format!(
                    "Skipping older version \"{}\" (current: \"{}\")",
                    new_version, old_version
                ),
            );
            false
        }
        Ordering::Equal => {
            print_skip(
                progress_bar,
                &format!("Already up to date (version \"{}\")", new_version),
            );
            false
        }
        Ordering::Greater => {
            print_info(
                progress_bar,
                &format!("Updating from \"{}\" to \"{}\"", old_version, new_version),
            );
            true
        }
    }
}

async fn create_missing_empty_files(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
) -> Result<()> {
    let partial_games = find_partial_games_by_system_id(connection, system.id).await;

    for game in partial_games {
        let missing_roms = find_roms_without_romfile_by_game_ids(connection, &[game.id]).await;

        for rom in missing_roms {
            // Only create files for empty ROMs (size = 0), not for a MAME
            // `<disk>`, whose size its DAT leaves out
            if rom.size == 0 && rom.crc.is_none() && !rom.disk {
                // Create a temporary romfile to get the proper sorted path
                let tmp_path = create_tmp_directory(connection)
                    .await?
                    .path()
                    .join(&rom.name);
                create_file(progress_bar, &tmp_path, false).await?;
                let common_romfile = CommonRomfile::from_path(&tmp_path)?;
                common_romfile
                    .rename(
                        progress_bar,
                        &common_romfile
                            .get_sorted_path(connection, system, &game, &rom, &None, &None)
                            .await?,
                        false,
                    )
                    .await?
                    .create(
                        connection,
                        progress_bar,
                        RomfileType::Romfile,
                        Some(system.id),
                    )
                    .await?;
            }
        }
    }
    Ok(())
}

pub async fn compute_system_completion(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    system: &System,
) -> Result<()> {
    start_action(progress_bar, Some("Computing completion"));

    // Create missing empty files for partial games
    create_missing_empty_files(connection, progress_bar, system).await?;

    if system.arcade {
        let merging = Merging::from_i64(system.merging).unwrap();
        match merging {
            // a merged set files each ROM where a split one does, in its parent's ZIP
            Merging::Split | Merging::Merged => {
                update_split_games_completion_by_system_id(connection, system.id).await;
            }
            Merging::NonMerged => {
                update_non_merged_games_completion_by_system_id(connection, system.id).await;
            }
            Merging::FullNonMerged | Merging::FullMerged => {
                update_games_completion_by_system_id(connection, system.id).await;
            }
        }
    } else {
        update_games_completion_by_system_id(connection, system.id).await;
        update_jbfolder_games_completion_by_system_id(connection, system.id).await;
        update_nus_games_completion(connection, progress_bar, system.id).await?;
    }
    update_system_completion(connection, system.id).await;

    stop_action(progress_bar);

    Ok(())
}

pub async fn find_parent_chd_romfile_by_game(
    connection: &mut SqliteConnection,
    game: &Game,
) -> Option<Romfile> {
    let parent_game = match game.playlist_id {
        Some(playlist_id) => {
            let parent_game = find_first_game_by_playlist_id(connection, playlist_id).await;
            if parent_game.id != game.id {
                Some(parent_game)
            } else {
                None
            }
        }
        None => None,
    };
    match parent_game {
        Some(parent_game) => {
            let roms = find_roms_with_romfile_by_game_ids(connection, &[parent_game.id]).await;
            let mut romfile_ids = roms
                .into_par_iter()
                .map(|rom| rom.romfile_id.unwrap())
                .collect::<Vec<i64>>();
            romfile_ids.dedup();
            find_romfiles_by_ids(connection, &romfile_ids)
                .await
                .into_par_iter()
                .find_first(|romfile| romfile.path.ends_with(CHD_EXTENSION))
        }
        None => None,
    }
}

pub fn compute_alpha_subfolder(name: &str) -> String {
    let first_char = name.chars().next().unwrap();
    if first_char.is_ascii_alphabetic() {
        first_char.to_ascii_uppercase().to_string()
    } else {
        String::from("#")
    }
}

#[cfg(test)]
mod tests;
