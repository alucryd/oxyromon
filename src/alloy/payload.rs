//! An alloy's files are patch children, like FLUX companions. Their paths
//! relative to the payload folder survive a rename of the base ROM.
use super::*;
use alloy::Op;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use tempfile::TempPath;

pub fn folder(recipe: &Path) -> PathBuf {
    // All a ROM's patches have the same stem. Reserve the plain stem for
    // the first and give each numbered recipe its own folder.
    if has_extension(recipe, TOML_EXTENSION) {
        recipe.with_extension("")
    } else {
        recipe.with_added_extension("files")
    }
}

fn files(recipe: &Recipe) -> BTreeSet<&str> {
    let mut names = BTreeSet::new();
    for op in &recipe.ops {
        match op {
            Op::Add { file, .. }
            | Op::Replace { file, .. }
            | Op::Delta { file, .. }
            | Op::Image { file } => {
                names.insert(file.as_str());
            }
            Op::Take { .. } | Op::Delete { .. } => {}
        }
    }
    names
}

/// The parser checks relative paths. Refuse links at every level, including
/// the root, before moving anything (a relative link could change meaning).
pub fn validate(root: &Path, relative: &Path) -> Result<()> {
    let target = root.join(relative);
    for path in target.ancestors().take_while(|path| path.starts_with(root)) {
        if path.is_symlink() {
            bail!("Link in recipe payload: {}", path.display());
        }
        if path != target && path.try_exists()? && !path.is_dir() {
            bail!("Not a payload directory: {}", path.display());
        }
    }
    Ok(())
}

/// A stored recipe may have a numbered folder. Never pick up the first
/// recipe's files just because both recipes have the same stem.
pub fn use_stored(recipe: &mut Recipe, path: &Path) -> Result<()> {
    let root = folder(path);
    recipe.payload = root.is_dir().then_some(root);
    check_references(recipe)
}

fn check_references(recipe: &Recipe) -> Result<()> {
    let sources = alloy::Sources {
        inputs: vec![],
        payload: recipe.payload.clone(),
    };
    for name in files(recipe) {
        let root = recipe
            .payload
            .as_ref()
            .context("Missing recipe payload folder")?;
        validate(root, Path::new(name))?;
        if !root.join(name).is_file() {
            bail!("Missing recipe payload file \"{name}\"");
        }
        sources.payload_len(name)?;
    }
    Ok(())
}

fn inspect(root: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in walkdir::WalkDir::new(root).follow_root_links(false) {
        let entry = entry?;
        if entry.file_type().is_dir() {
            continue;
        }
        if !entry.file_type().is_file() {
            bail!("Not a regular payload file: {}", entry.path().display());
        }
        let relative = entry.path().strip_prefix(root)?;
        relative.to_str().context("Non-UTF-8 payload path")?;
        paths.push(relative.to_owned());
    }
    Ok(paths)
}

/// What a recipe ZIP may extract to, in all.
const MAX_UNPACKED: u64 = 4 << 30;

/// The entries a recipe ZIP may hold: each becomes a file and a database
/// row, which a byte cap alone does not bound.
const MAX_ENTRIES: usize = 65_536;

/// Extract into a fresh private directory. Never restore links, permissions
/// or paths outside the single recipe and its folder.
pub fn unpack(archive: &Path, directory: &Path) -> Result<PathBuf> {
    unpack_within(archive, directory, MAX_UNPACKED, MAX_ENTRIES)
}

/// [`unpack`], extracting at most `limit` bytes from at most `max_entries`
/// entries.
pub(crate) fn unpack_within(
    archive: &Path,
    directory: &Path,
    limit: u64,
    max_entries: usize,
) -> Result<PathBuf> {
    let mut zip = zip::ZipArchive::new(File::open(archive)?)?;
    if zip.len() > max_entries {
        bail!("Recipe ZIP holds more than {max_entries} entries");
    }
    let mut recipe = None;
    let mut entries = Vec::new();
    for i in 0..zip.len() {
        let entry = zip.by_index(i)?;
        let name = entry.name()?;
        if entry.is_symlink() || name.contains(['\\', ':']) || name.split('/').any(|p| p == "..") {
            bail!("Unsafe recipe ZIP entry: {name}");
        }
        let path = entry.enclosed_name().context("Unsafe recipe ZIP path")?;
        if entry.is_file()
            && path.parent() == Some(Path::new(""))
            && has_extension(&path, TOML_EXTENSION)
        {
            if recipe.is_some() {
                bail!("Multiple recipes in ZIP");
            }
            recipe = Some(path.clone());
        }
        entries.push(path);
    }
    let recipe = recipe.context("Expected a recipe at the root of the ZIP")?;
    let root = recipe.with_extension("");
    let mut remaining = limit;
    for (i, path) in entries.into_iter().enumerate() {
        if path != recipe && !path.starts_with(&root) {
            bail!("Unexpected recipe ZIP entry: {}", path.display());
        }
        let entry = zip.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let target = directory.join(path);
        fs::create_dir_all(target.parent().context("Missing ZIP parent")?)?;
        let mut output = File::create_new(target)?;
        let written = std::io::copy(&mut entry.take(remaining + 1), &mut output)?;
        remaining = remaining
            .checked_sub(written)
            .context("Recipe ZIP exceeds 4 GiB")?;
    }
    Ok(directory.join(recipe))
}

/// [`validate`] for a destination: refuse links at every level, and what
/// lies at `target`, or where a folder it needs goes, unless the import
/// removes it: `from` itself, moved in place, or files of the recipe's
/// `previous` payload, a whole folder of them included.
fn clear(root: &Path, target: &Path, from: &Path, previous: &BTreeMap<PathBuf, i64>) -> Result<()> {
    for dir in target
        .ancestors()
        .skip(1)
        .take_while(|dir| dir.starts_with(root))
    {
        let metadata = match fs::symlink_metadata(dir) {
            Ok(metadata) => metadata,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) =>
            {
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        if metadata.is_symlink() {
            bail!("Link in recipe payload: {}", dir.display());
        }
        if !metadata.is_dir() && (dir == root || !previous.contains_key(dir)) {
            bail!("Not a payload directory: {}", dir.display());
        }
    }
    let metadata = match fs::symlink_metadata(target) {
        Ok(metadata) => metadata,
        // nothing there, or a managed file where its folder goes
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            return Ok(());
        }
        Err(error) => return Err(error.into()),
    };
    if metadata.is_file() && (target == from || previous.contains_key(target)) {
        return Ok(());
    }
    if metadata.is_dir() {
        for entry in walkdir::WalkDir::new(target) {
            let entry = entry?;
            if !entry.file_type().is_dir()
                && !(entry.file_type().is_file() && previous.contains_key(entry.path()))
            {
                bail!("{} already exists", target.display());
            }
        }
        return Ok(());
    }
    bail!("{} already exists", target.display())
}

#[derive(Default)]
pub struct Import {
    root: PathBuf,
    // Key both by destination to distinguish replacements from stale files.
    moves: BTreeMap<PathBuf, PathBuf>,
    previous: BTreeMap<PathBuf, i64>,
    /// Where the previous recipe is: its files are set aside there, the new
    /// folder being on another file system maybe.
    previous_directory: PathBuf,
    source_directories: BTreeSet<PathBuf>,
    /// The copies that take the place of their destination last before the
    /// import is committed. A file imported from its own destination has none.
    staged: BTreeMap<PathBuf, TempPath>,
    /// The sources of the copies put in their place.
    copied: Vec<PathBuf>,
}

impl Import {
    /// Check the entire folder and all destinations before anything changes.
    pub async fn prepare(
        connection: &mut SqliteConnection,
        recipe: Option<&Recipe>,
        destination: &Path,
        existing: Option<(&crate::model::Patch, &CommonRomfile)>,
    ) -> Result<Self> {
        let mut plan = Self {
            root: folder(destination),
            ..Self::default()
        };
        if let Some(recipe) = recipe {
            check_references(recipe)?;
            if let Some(source) = &recipe.payload {
                for relative in inspect(source)? {
                    let from = source.join(&relative);
                    for dir in from
                        .ancestors()
                        .skip(1)
                        .take_while(|dir| dir.starts_with(source))
                    {
                        plan.source_directories.insert(dir.to_owned());
                    }
                    plan.moves.insert(plan.root.join(&relative), from);
                }
            }
        }
        plan.check(connection, recipe.is_some(), destination, existing)
            .await?;
        Ok(plan)
    }

    /// Find the previous payload, and refuse to replace a file that is not the
    /// import's to replace. Done again under the write lock, another import
    /// having had the time of the copies to replace that payload.
    pub async fn check(
        &mut self,
        connection: &mut SqliteConnection,
        is_alloy: bool,
        destination: &Path,
        existing: Option<(&crate::model::Patch, &CommonRomfile)>,
    ) -> Result<()> {
        self.previous.clear();
        if let Some((patch, old)) = existing
            && (is_alloy || is_recipe(&old.path))
        {
            let directory = old.path.parent().context("A patch has a directory")?;
            self.previous_directory = directory.to_owned();
            for child in find_romfiles_by_parent_id(connection, patch.romfile_id).await {
                if child.romfile_type != RomfileType::Patch as i64 {
                    continue;
                }
                let file = child.as_common(connection).await?;
                if is_recipe(&old.path) {
                    let root = folder(&old.path);
                    validate(&root, file.path.strip_prefix(&root)?)?;
                }
                self.previous.insert(file.path, child.id);
            }
        }
        if destination.try_exists()? && existing.is_none_or(|(_, old)| old.path != destination) {
            bail!("{} already exists", destination.display());
        }
        for (target, source) in &self.moves {
            clear(&self.root, target, source, &self.previous)?;
        }
        Ok(())
    }

    /// Copy the files under private names beside the payload folder, where a
    /// rename is enough to put them in their place. Their sources are kept.
    pub async fn stage(&mut self, bar: &ProgressBar) -> Result<()> {
        let directory = self.root.parent().context("Missing payload parent")?;
        for (target, source) in &self.moves {
            if paths_refer_to_same_file(source, target) {
                continue;
            }
            let staged = create_part_file(directory)?.into_temp_path();
            copy_file(bar, source, &staged, true).await?;
            self.staged.insert(target.clone(), staged);
        }
        Ok(())
    }

    /// Store the rows alone: the files change in [`Self::swap`].
    pub async fn store(
        &self,
        connection: &mut SqliteConnection,
        parent: i64,
        system: i64,
    ) -> Result<()> {
        for id in self.previous.values() {
            delete_romfile_by_id(connection, *id).await;
        }
        let root = CommonRomfile::from_path(&self.root)?.with_system(Some(system));
        let root = root.get_relative_path(connection).await?;
        for target in self.moves.keys() {
            let path = root.join(target.strip_prefix(&self.root)?);
            let path = path.to_str().context("Non-UTF-8 payload path")?;
            let size = match self.staged.get(target) {
                Some(staged) => staged.metadata()?.len(),
                None => target.metadata()?.len(),
            };
            let id = create_romfile(connection, path, size, RomfileType::Patch, Some(system))
                .await
                .with_context(|| format!("Failed to store \"{path}\""))?;
            update_romfile_parent(connection, id, Some(parent)).await;
        }
        Ok(())
    }

    /// Put the copies in their place, and the previous payload aside, for as
    /// long as `swap` is not kept.
    pub fn swap(&mut self, swap: &mut Swap) -> Result<()> {
        let staged = std::mem::take(&mut self.staged);
        for path in self.previous.keys() {
            // a file imported from its own destination stays there
            if !self.moves.contains_key(path) || staged.contains_key(path) {
                swap.set_aside(path, &self.previous_directory)?;
            }
        }
        for (target, staged) in staged {
            // a folder where the file goes held only managed files, now
            // aside, and folders: those left empty go too, deepest first,
            // and one that is not, filled meanwhile, fails the import
            if target.is_dir() {
                for entry in walkdir::WalkDir::new(&target).contents_first(true) {
                    let entry = entry?;
                    if entry.file_type().is_dir() {
                        swap.remove_directory(entry.path())?;
                    }
                }
            }
            swap.place(staged, &target)?;
            self.copied.push(self.moves[&target].clone());
        }
        Ok(())
    }

    /// Once the import is committed, delete the files copied, and the folders
    /// left empty. What cannot be deleted is left with a warning.
    pub async fn clean(self, connection: &mut SqliteConnection, bar: &ProgressBar) -> Result<()> {
        let kept = get_kept_directories(connection).await?;
        for path in self.previous.keys() {
            if let Some(directory) = path.parent()
                && let Err(error) = remove_empty_directories(directory, &kept).await
            {
                print_warning(bar, &format!("{error:#}"));
            }
        }
        for source in self.copied {
            // one in the previous payload may be gone, or be a new file's place
            let remains = match source.metadata() {
                Ok(metadata) => metadata.is_file(),
                Err(error) => !matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ),
            };
            if !self.moves.contains_key(&source)
                && remains
                && let Err(error) = remove_file(bar, &source, true).await
            {
                print_warning(bar, &format!("{error:#}"));
            }
        }
        // Only empty directories beneath the original payload, deepest first.
        // The recipe may have been given under another path than a kept one's.
        let mut kept_paths = BTreeSet::new();
        for directory in kept {
            match directory.canonicalize() {
                Ok(path) => {
                    kept_paths.insert(path);
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                // any of the folders may be this one
                Err(error) => {
                    print_warning(
                        bar,
                        &format!(
                            "Failed to read \"{}\", leaving the folders of the files imported: {error}",
                            directory.display()
                        ),
                    );
                    return Ok(());
                }
            }
        }
        for directory in self.source_directories.into_iter().rev() {
            let removed = match directory.canonicalize() {
                Ok(path) if kept_paths.contains(&path) => continue,
                Ok(_) => tokio::fs::remove_dir(&directory).await,
                // it may be a kept one
                Err(error) => Err(error),
            };
            if let Err(error) = removed
                && !matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound
                        | std::io::ErrorKind::NotADirectory
                        | std::io::ErrorKind::DirectoryNotEmpty
                )
            {
                print_warning(
                    bar,
                    &format!("Failed to delete \"{}\": {error}", directory.display()),
                );
            }
        }
        Ok(())
    }
}
