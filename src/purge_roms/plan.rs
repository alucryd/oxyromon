//! What a purge would do, for the web UI to show before it is confirmed. It
//! lists what [`super::main`] would find now, and a purge given the plan's
//! fingerprint touches nothing else.

use super::*;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::time::SystemTime;

/// Why a file, or its record, would go.
#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
#[cfg_attr(feature = "server", derive(async_graphql::Enum))]
pub(crate) enum Reason {
    /// Its file is gone: only the record is deleted.
    Missing,
    Trashed,
    Orphan,
    /// A Wii U update partition that no WUA uses, or that only those purged do.
    UpdatePartition,
    /// An ORE store that only the OREs purged use: a directory.
    Store,
    Foreign,
}

#[derive(Clone, Debug)]
#[cfg_attr(feature = "server", derive(async_graphql::SimpleObject))]
// Some fields are only read by the GraphQL layer.
#[cfg_attr(not(feature = "server"), allow(dead_code))]
pub(crate) struct Candidate {
    pub reason: Reason,
    /// The ROM directory it is in.
    pub root: String,
    /// Its full path.
    pub path: String,
    /// Its size on disk, 0 when the file is gone.
    pub size: i64,
    /// The row it is the file of, if any.
    #[cfg_attr(feature = "server", graphql(skip))]
    romfile_id: Option<i64>,
    #[cfg_attr(feature = "server", graphql(skip))]
    file: PathBuf,
    #[cfg_attr(feature = "server", graphql(skip))]
    state: State,
}

/// A file's size and time of modification, or why they can't be read: that it
/// is gone is not the same as a directory that can't be searched.
type State = Result<(u64, Option<SystemTime>), ErrorKind>;

fn state(path: &Path) -> State {
    let metadata = path.symlink_metadata().map_err(|error| error.kind())?;
    Ok((metadata.len(), metadata.modified().ok()))
}

#[derive(Debug)]
#[cfg_attr(feature = "server", derive(async_graphql::SimpleObject))]
pub(crate) struct PurgePlan {
    /// Of every candidate and its state on disk.
    pub fingerprint: String,
    pub candidates: Vec<Candidate>,
}

impl PurgePlan {
    pub(super) fn reviewed(self) -> Reviewed {
        let states = self.candidates.into_iter();
        Reviewed(
            states
                .map(|file| ((file.romfile_id, file.file), file.state))
                .collect(),
        )
    }
}

/// The state each file was reviewed in, by its row, if any, and path: another
/// row can come to name the same path.
pub(super) struct Reviewed(HashMap<(Option<i64>, PathBuf), State>);

impl Reviewed {
    pub(super) fn allows(&self, romfile_id: Option<i64>, path: &Path) -> bool {
        let known = self.0.get(&(romfile_id, path.to_path_buf()));
        known.is_some_and(|known| *known == state(path))
    }

    /// Whether `store` was to go. Purging its games changes it on the way.
    pub(super) fn lists(&self, store: &Path) -> bool {
        self.0.contains_key(&(None, store.to_path_buf()))
    }
}

/// The ORE stores that no ORE uses but those `leaving`, each with its size. One
/// that can't be read may use its store, as may one in a folder that can't be.
fn find_unused_stores(leaving: &HashSet<PathBuf>) -> Result<HashMap<PathBuf, u64>> {
    let stores: HashSet<PathBuf> = leaving
        .iter()
        .filter_map(|path| store_of_ore(path))
        .collect();
    let mut unused = HashMap::new();
    for store in stores {
        let is_used = WalkDir::new(store.parent().context("Failed to get parent directory")?)
            .into_iter()
            .any(|entry| {
                let Ok(path) = entry.map(|entry| entry.into_path()) else {
                    return true;
                };
                if !has_extension(&path, ORE_EXTENSION) || leaving.contains(&path) {
                    return false;
                }
                match path.metadata() {
                    Ok(metadata) if !metadata.is_file() => return false,
                    // a link that leads nowhere
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => return false,
                    Ok(_) => {}
                    Err(_) => return true,
                }
                match ore_rs::ore_weights(&[&path]).pop() {
                    Some(ore_rs::OreWeight::Thin { store: used, .. }) => used == store,
                    Some(ore_rs::OreWeight::Standalone) => false,
                    _ => true,
                }
            });
        if !is_used {
            let size = ore_rs::store_size(&store)?;
            unused.insert(store, size);
        }
    }
    Ok(unused)
}

/// What a purge of `selection` would do now.
pub(crate) async fn plan(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    selection: Selection,
) -> Result<PurgePlan> {
    let mut found: Vec<(Reason, PathBuf, Option<i64>)> = vec![];
    let mut leaving: HashSet<i64> = HashSet::new();
    if selection.missing {
        for (romfile, path) in find_missing_romfiles(connection, progress_bar).await? {
            leaving.insert(romfile.id);
            found.push((Reason::Missing, path, Some(romfile.id)));
        }
    }
    for (selected, reason) in [
        (selection.trash, Reason::Trashed),
        (selection.orphan, Reason::Orphan),
    ] {
        if !selected {
            continue;
        }
        let romfiles = match reason {
            Reason::Trashed => find_romfiles_in_trash(connection).await,
            _ => find_orphan_romfiles(connection).await,
        };
        for romfile in with_payloads(connection, romfiles).await? {
            let path = romfile.as_common(connection).await?.path;
            // a row whose file is gone stays, but for --missing
            if path.is_file() && leaving.insert(romfile.id) {
                found.push((reason, path, Some(romfile.id)));
            }
        }
    }
    let rom_directory = get_rom_directory(connection).await;
    if selection.foreign {
        let known = find_known_paths(connection, &rom_directory).await;
        let foreign = find_foreign_files(&rom_directory, &known);
        found.extend(
            foreign
                .into_iter()
                .map(|path| (Reason::Foreign, path, None)),
        );
    }
    let partitions = find_unused_update_partitions(connection, progress_bar, &leaving).await;
    found.extend(
        partitions
            .into_iter()
            .map(|path| (Reason::UpdatePartition, path, None)),
    );

    let leaving = found.iter().map(|(_, path, _)| path.clone()).collect();
    let stores = run_blocking_count(progress_bar, move |_| find_unused_stores(&leaving)).await?;
    found.extend(
        stores
            .keys()
            .map(|store| (Reason::Store, store.clone(), None)),
    );

    let mut roots = vec![rom_directory];
    for system in find_systems(connection).await {
        roots.push(get_system_rom_directory(connection, Some(system.id)).await);
    }
    found.sort();
    let mut hasher = DefaultHasher::new();
    let candidates = found
        .into_iter()
        .map(|(reason, path, romfile_id)| {
            let state = state(&path);
            (reason, romfile_id, &path, state).hash(&mut hasher);
            // the innermost: a system's directory can be inside the global one
            let root = roots
                .iter()
                .filter(|root| path.starts_with(root))
                .max_by_key(|root| root.as_os_str().len());
            Candidate {
                reason,
                root: root.map_or_else(String::new, |root| root.display().to_string()),
                // a name that isn't UTF-8 is escaped, for two never to read alike
                path: path
                    .to_str()
                    .map_or_else(|| format!("{path:?}"), str::to_string),
                size: stores
                    .get(&path)
                    .copied()
                    .or(state.ok().map(|(size, _)| size))
                    .map_or(0, |size| i64::try_from(size).unwrap_or(i64::MAX)),
                romfile_id,
                file: path,
                state,
            }
        })
        .collect();
    Ok(PurgePlan {
        fingerprint: format!("{:016x}", hasher.finish()),
        candidates,
    })
}
