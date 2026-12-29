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
    #[cfg_attr(feature = "server", graphql(skip))]
    file: PathBuf,
    #[cfg_attr(feature = "server", graphql(skip))]
    state: State,
}

/// A file's size and time of modification, or nothing when it is gone.
type State = Option<(u64, Option<SystemTime>)>;

fn state(path: &Path) -> State {
    let metadata = path.symlink_metadata().ok()?;
    Some((metadata.len(), metadata.modified().ok()))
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
        Reviewed(states.map(|file| (file.file, file.state)).collect())
    }
}

/// The state each file was reviewed in.
pub(super) struct Reviewed(HashMap<PathBuf, State>);

impl Reviewed {
    pub(super) fn allows(&self, path: &Path) -> bool {
        self.0.get(path).is_some_and(|known| *known == state(path))
    }
}

/// What a purge of `selection` would do now.
pub(crate) async fn plan(
    connection: &mut SqliteConnection,
    progress_bar: &ProgressBar,
    selection: Selection,
) -> Result<PurgePlan> {
    let mut found: Vec<(Reason, PathBuf)> = vec![];
    let mut leaving: HashSet<i64> = HashSet::new();
    if selection.missing {
        for (romfile, path) in find_missing_romfiles(connection, progress_bar).await? {
            leaving.insert(romfile.id);
            found.push((Reason::Missing, path));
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
                found.push((reason, path));
            }
        }
    }
    let rom_directory = get_rom_directory(connection).await;
    if selection.foreign {
        let known = find_known_paths(connection, &rom_directory).await;
        let foreign = find_foreign_files(&rom_directory, &known);
        found.extend(foreign.into_iter().map(|path| (Reason::Foreign, path)));
    }
    let partitions = find_unused_update_partitions(connection, progress_bar, &leaving).await;
    found.extend(
        partitions
            .into_iter()
            .map(|path| (Reason::UpdatePartition, path)),
    );

    let mut roots = vec![rom_directory];
    for system in find_systems(connection).await {
        roots.push(get_system_rom_directory(connection, Some(system.id)).await);
    }
    found.sort();
    let mut hasher = DefaultHasher::new();
    let candidates = found
        .into_iter()
        .map(|(reason, path)| {
            let state = state(&path);
            (reason, &path, state).hash(&mut hasher);
            // the innermost: a system's directory can be inside the global one
            let root = roots
                .iter()
                .filter(|root| path.starts_with(root))
                .max_by_key(|root| root.as_os_str().len());
            Candidate {
                reason,
                root: root.map_or_else(String::new, |root| root.display().to_string()),
                path: path.display().to_string(),
                size: state.map_or(0, |(size, _)| size as i64),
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
