use super::common::{AsCommon, RomDirectories};
use super::config::{CUSTOM_SYSTEM, get_bool};
use super::database::*;
use super::download_dats::find_redump_systems;
use super::mimetype::{ORE_EXTENSION, has_extension};
use super::model::*;
use super::util::get_system_directory;
use async_graphql::dataloader::{DataLoader, Loader};
use async_graphql::{ComplexObject, Context, Error, Object, Result};
use futures::stream::TryStreamExt;
use itertools::Itertools;
use num_traits::FromPrimitive;
use rayon::prelude::*;
use shiratsu_naming::naming::TokenizedName;
use shiratsu_naming::naming::nointro::{NoIntroName, NoIntroToken};
use shiratsu_naming::region::Region;
use sqlx::sqlite::SqliteRow;
use sqlx::{AssertSqlSafe, FromRow, SqlitePool};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, PoisonError};
use std::time::SystemTime;
use tokio::sync::OnceCell;
use tokio::task::spawn_blocking;

async fn system_size(
    ctx: &Context<'_>,
    system_id: i64,
    actual: bool,
    one_region: bool,
) -> Result<i64> {
    let pool = ctx.data_unchecked::<SqlitePool>();
    let sorting = if one_region {
        "AND g.sorting = 1\n                    "
    } else {
        ""
    };
    if actual {
        // The store's index is asked for before anything else — before a
        // connection, above all: the batch that serves the key needs one,
        // and a field holding the pool's five while it waits would starve
        // the batch into the acquire timeout. The key still goes in on the
        // field's first poll, so every size field of a request reaches the
        // loader in the same breath and one read serves them all.
        let store = ctx
            .data_unchecked::<DataLoader<StoreIndexLoader>>()
            .load_one(system_id)
            .await
            .ok()
            .flatten();
        let paths = system_paths(pool, system_id, one_region).await?;
        return Ok(crate::ore::actual_size_loaded(paths, store).await? as i64);
    }
    let mut connection = pool.acquire().await?;
    let sql = format!(
        "
            SELECT COALESCE(SUM(r.size), 0)
            FROM roms AS r
            JOIN games AS g ON r.game_id = g.id
            WHERE r.romfile_id IS NOT NULL
            {}AND g.system_id = {};
        ",
        sorting, system_id
    );
    let row: (i64,) = sqlx::query_as(AssertSqlSafe(sql.as_str()))
        .fetch_one(&mut *connection)
        .await?;
    Ok(row.0)
}

/// The advanced stats of the system's OREs in their store: what they save
/// by dedup and what their parity costs, each game paying its own part.
/// A store shared by grouped systems gives every system its own numbers,
/// which add up across the group to the store's whole. Like the sizes,
/// the field asks for the store by system id and asks first: one
/// request's stats fields share the one index read — and, through the
/// index, the one walk of the ORE headers that computes the savings.
/// A system the preload cannot answer for — a store that would not open,
/// or no store where the settings name one — is asked of the disk, the
/// way the sizes weigh a misplaced file: every ORE of every store it
/// actually lies above is counted, as the MCP does. The walk is not
/// shared there; the edge is rare and the answer is the same number.
async fn store_savings_of(ctx: &Context<'_>, system_id: i64) -> Option<ore_rs::Savings> {
    let pool = ctx.data_unchecked::<SqlitePool>();
    let store = ctx
        .data_unchecked::<DataLoader<StoreIndexLoader>>()
        .load_one(system_id)
        .await
        .ok()
        .flatten();
    if let Some(store) = store {
        return store.savings(system_id).await;
    }
    let paths = system_paths(pool, system_id, false).await.ok()?;
    crate::ore::store_savings_loaded(paths, None).await
}

/// What the files at `paths` weigh, a thin ORE's its share of its store,
/// the system's store index asked of the request's loader so one read
/// serves every share: [`actual_size_loaded`] for a game instead of a system.
async fn paths_size_loaded(
    ctx: &Context<'_>,
    system_id: i64,
    paths: Vec<(PathBuf, u64)>,
) -> Result<i64> {
    let store = ctx
        .data_unchecked::<DataLoader<StoreIndexLoader>>()
        .load_one(system_id)
        .await
        .ok()
        .flatten();
    Ok(crate::ore::actual_size_loaded(paths, store).await? as i64)
}

/// What the OREs among `paths` weigh in full: each one's own bytes, its
/// share of its store, and what it would weigh detached, summed. The
/// request's loader answers for the system's own store; one beneath a
/// directory the preload never heard of — a grouped subsystem moved, a
/// misplaced file — reads itself, as the sizes do. A standalone ORE
/// counts its file: an own size with nothing shared and nothing saved.
/// `None` when no file of the game is an ORE at all, or none of them can
/// be weighed.
async fn game_ore_sizes(
    ctx: &Context<'_>,
    system_id: i64,
    paths: &[(PathBuf, u64)],
) -> Result<Option<(i64, i64, i64)>> {
    let paths: Vec<PathBuf> = paths
        .iter()
        .map(|(path, _)| path)
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == ORE_EXTENSION)
        })
        .cloned()
        .collect();
    if paths.is_empty() {
        return Ok(None);
    }
    let store = ctx
        .data_unchecked::<DataLoader<StoreIndexLoader>>()
        .load_one(system_id)
        .await
        .ok()
        .flatten();
    // The headers read off disk, in one pass: what each ORE is, and the
    // distinct stores a thin one names.
    let (weights, stores) = {
        let paths = paths.clone();
        spawn_blocking(move || {
            let weights = ore_rs::ore_weights(&paths.iter().map(AsRef::as_ref).collect::<Vec<_>>());
            let stores: Vec<PathBuf> = weights
                .iter()
                .filter_map(|weight| match weight {
                    ore_rs::OreWeight::Thin { store, .. } => Some(store.clone()),
                    _ => None,
                })
                .unique()
                .collect();
            (weights, stores)
        })
        .await?
    };
    // One index per store: the preload answers its own, whatever the
    // rest are; the others read themselves.
    let mut indexes: Vec<Arc<ore_rs::Index>> = vec![];
    for store_path in &stores {
        // the preload answers its own store; the rest read themselves
        if let Some(index) = &store
            && index.store == *store_path
        {
            indexes.extend(index.index().await);
            continue;
        }
        let store_path = store_path.clone();
        if let Some(index) =
            spawn_blocking(move || ore_rs::Index::load(&store_path).ok().map(Arc::new)).await?
        {
            indexes.push(index);
        }
    }
    let totals = spawn_blocking(move || {
        let refs: Vec<&ore_rs::Index> = indexes.iter().map(AsRef::as_ref).collect();
        let paths: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
        let sizes = ore_rs::Index::weighed_sizes(&paths, &weights, &refs);
        let weighed = sizes.iter().filter_map(|size| size.as_ref()).count();
        // A game only shows its three figures when every file answered:
        // half a total misleads where no total simply does not.
        (weighed == sizes.len()).then(|| {
            sizes
                .iter()
                .map(|size| size.unwrap())
                .fold((0i64, 0i64, 0i64), |a, size| {
                    (
                        a.0 + i64::try_from(size.own).unwrap_or(i64::MAX),
                        a.1 + i64::try_from(size.share).unwrap_or(i64::MAX),
                        a.2 + i64::try_from(size.standalone).unwrap_or(i64::MAX),
                    )
                })
        })
    })
    .await?;
    Ok(totals)
}

#[ComplexObject]
impl System {
    /// Whether an import that names it adds the files it does not know.
    async fn custom(&self, ctx: &Context<'_>) -> Result<bool> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        let connection = &mut *pool.acquire().await?;
        Ok(get_bool(connection, CUSTOM_SYSTEM, Some(self.id)).await)
    }

    async fn header(&self, ctx: &Context<'_>) -> Result<Option<Header>> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        Ok(find_header_by_system_id(&mut *pool.acquire().await?, self.id).await)
    }
}

#[ComplexObject]
impl Game {
    /// Human readable title, or null when it is identical to `name` and the
    /// client can simply fall back to it.
    async fn description(&self) -> Option<&str> {
        if self.description == self.name {
            None
        } else {
            Some(&self.description)
        }
    }

    async fn system(&self, ctx: &Context<'_>) -> Result<Option<System>> {
        ctx.data_unchecked::<DataLoader<SystemLoader>>()
            .load_one(self.system_id)
            .await
    }
}

#[ComplexObject]
impl Romfile {
    /// Where the file is on the server, `path` being relative to its system's
    /// ROM directory or the global one.
    async fn server_path(&self, ctx: &Context<'_>) -> Result<String> {
        let path = ctx
            .data_unchecked::<DataLoader<ServerPathLoader>>()
            .load_one((self.system_id, self.path.clone()))
            .await?
            .ok_or_else(|| Error::new("No path for this file"))?;
        Ok(path.to_string_lossy().into_owned())
    }
}

#[ComplexObject]
impl Rom {
    async fn game(&self, ctx: &Context<'_>) -> Result<Option<Game>> {
        ctx.data_unchecked::<DataLoader<GameLoader>>()
            .load_one(self.game_id)
            .await
    }

    async fn romfile(&self, ctx: &Context<'_>) -> Result<Option<Romfile>> {
        Ok(match self.romfile_id {
            Some(romfile_id) => {
                ctx.data_unchecked::<DataLoader<RomfileLoader>>()
                    .load_one(romfile_id)
                    .await?
            }
            None => None,
        })
    }

    async fn ignored(&self, ctx: &Context<'_>, system_id: i64) -> Result<bool> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        let system_loader = ctx.data_unchecked::<DataLoader<SystemLoader>>();
        let system = system_loader.load_one(system_id).await?.unwrap();

        let game_loader = ctx.data_unchecked::<DataLoader<GameLoader>>();
        let game = game_loader.load_one(self.game_id).await?.unwrap();

        if game.sorting == Sorting::Ignored as i64 {
            return Ok(true);
        }

        if !system.arcade || self.parent_id.is_none() {
            return Ok(false);
        }

        let merging = Merging::from_i64(system.merging).unwrap();
        let ignored = match merging {
            Merging::Split | Merging::Merged => true,
            Merging::NonMerged => {
                let sql = format!(
                    "
                        SELECT g.bios
                        FROM roms AS r
                        JOIN games AS g ON r.game_id = g.id
                        WHERE r.id = {};
                    ",
                    self.parent_id.unwrap()
                );
                let row: (bool,) = sqlx::query_as(AssertSqlSafe(sql.as_str()))
                    .fetch_one(&mut *pool.acquire().await?)
                    .await?;
                row.0
            }
            Merging::FullNonMerged | Merging::FullMerged => false,
        };
        Ok(ignored)
    }
}

pub struct IdLoader<T: TableRow> {
    pub pool: SqlitePool,
    _marker: PhantomData<T>,
}

impl<T: TableRow> IdLoader<T> {
    pub fn new(pool: SqlitePool) -> Self {
        IdLoader {
            pool,
            _marker: PhantomData,
        }
    }
}

pub type SystemLoader = IdLoader<System>;
pub type GameLoader = IdLoader<Game>;
pub type RomfileLoader = IdLoader<Romfile>;

/// Where romfiles are, by their system and path: the ROM directories are read
/// once for all those a query asks for.
pub struct ServerPathLoader {
    pub pool: SqlitePool,
}

impl Loader<(Option<i64>, String)> for ServerPathLoader {
    type Value = PathBuf;
    type Error = Error;

    async fn load(
        &self,
        romfiles: &[(Option<i64>, String)],
    ) -> Result<HashMap<(Option<i64>, String), Self::Value>, Self::Error> {
        let mut connection = self.pool.acquire().await?;
        let mut directories = RomDirectories::default();
        let mut paths = HashMap::new();
        for romfile in romfiles {
            let (system_id, path) = romfile;
            let resolved = directories.resolve(&mut connection, *system_id, path).await;
            paths.insert(romfile.clone(), resolved);
        }
        Ok(paths)
    }
}

pub(crate) trait TableRow:
    for<'r> FromRow<'r, SqliteRow> + Clone + Send + Sync + Unpin + 'static
{
    const TABLE: &'static str;
    // The `SELECT` list. Plain tables use `*`, but a table may carry computed
    // columns (e.g. `System`'s completion counts) that are not real columns and
    // so are absent from `*` — the loader would then fail to map the row.
    const SELECT: &'static str = "*";
    fn row_id(&self) -> i64;
}

impl TableRow for System {
    const TABLE: &'static str = "systems";
    // Must match the count subqueries the System-mapping queries in database.rs
    // select, so a row loaded this way maps to the full `System`.
    const SELECT: &'static str = "systems.*, \
        (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.completion = 2 AND games.sorting != 2) AS games_complete, \
        (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.sorting != 2) AS games_total";
    fn row_id(&self) -> i64 {
        self.id
    }
}

impl TableRow for Game {
    const TABLE: &'static str = "games";
    fn row_id(&self) -> i64 {
        self.id
    }
}

impl TableRow for Romfile {
    const TABLE: &'static str = "romfiles";
    fn row_id(&self) -> i64 {
        self.id
    }
}

impl<T: TableRow + 'static> Loader<i64> for IdLoader<T> {
    type Value = T;
    type Error = Error;

    async fn load(&self, ids: &[i64]) -> Result<HashMap<i64, Self::Value>, Self::Error> {
        let sql = format!(
            "
        SELECT {}
        FROM {}
        WHERE id in ({})
        ",
            T::SELECT,
            T::TABLE,
            ids.iter().join(",")
        );
        Ok(sqlx::query_as(AssertSqlSafe(sql.as_str()))
            .fetch(&mut *self.pool.acquire().await?)
            .map_ok(|row: T| (row.row_id(), row))
            .try_collect()
            .await?)
    }
}

/// A system's store index, loaded once per GraphQL request: a sizes query
/// reads the same store through every one of its fields, and a big store's
/// index is no small read. Keyed by system, with the store's location
/// resolved here: a field holding its id needs no round trip before it can
/// submit its key, and submitting before any other await is what lets a
/// request batch the reads of all its fields into one. A key that fails to
/// load — a system with no store beneath it above all — simply has no
/// value, as the sizes and the stats treat an unreadable store as an absent one.
#[derive(Clone)]
pub struct StoreIndexLoader {
    pool: SqlitePool,
    /// Indexes read from disk: requests only add to it, the tests below
    /// read it to prove they asked for the same store only once.
    #[cfg_attr(not(test), allow(dead_code))]
    loads: Arc<AtomicUsize>,
    /// Reads the preload served: proves the sizes found the index they
    /// asked for early, not a store whose path disagreed with the system's.
    #[cfg_attr(not(test), allow(dead_code))]
    hits: Arc<AtomicUsize>,
    /// Savings walks run: proves the stats fields of one request shared
    /// the one walk of the system's ORE headers, rather than each paying.
    #[cfg_attr(not(test), allow(dead_code))]
    walks: Arc<AtomicUsize>,
    /// ORE headers read through a preloaded index: proves the total, the
    /// 1G1R and the savings read each one once between them.
    #[cfg_attr(not(test), allow(dead_code))]
    reads: Arc<AtomicUsize>,
}

impl StoreIndexLoader {
    pub fn new(pool: SqlitePool) -> Self {
        Self {
            pool,
            loads: Arc::new(AtomicUsize::new(0)),
            hits: Arc::new(AtomicUsize::new(0)),
            walks: Arc::new(AtomicUsize::new(0)),
            reads: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// How many indexes this loader read from disk: one per store, however
    /// many resolvers of the request asked for it.
    #[cfg(test)]
    pub fn loads(&self) -> usize {
        self.loads.load(Ordering::Relaxed)
    }

    /// How many times the sizes took the preloaded index: once is enough
    /// to prove a store's read served more than the field that asked for it.
    #[cfg(test)]
    pub fn hits(&self) -> usize {
        self.hits.load(Ordering::Relaxed)
    }

    /// How many savings walks ran: one per system whose stats were asked,
    /// however many of its fields asked.
    #[cfg(test)]
    pub fn walks(&self) -> usize {
        self.walks.load(Ordering::Relaxed)
    }

    /// How many ORE headers were read through a preloaded index: one per
    /// ORE, however many sizes of the request asked for it.
    #[cfg(test)]
    pub fn reads(&self) -> usize {
        self.reads.load(Ordering::Relaxed)
    }
}

/// An ORE's sizes, kept across requests while neither its file nor its
/// store's index changes, by their stamps: a refresh of the statistics
/// stats each file rather than reading every header and every index again.
/// shortcut: entries of files since deleted stay until the process ends,
/// a few dozen bytes each; prune them if a library's churn ever shows.
/// Only sizes read are kept: a failed read is tried again next time.
struct Weighed {
    file: (u64, SystemTime),
    index: ore_rs::IndexStamp,
    sizes: ore_rs::Sizes,
}

static WEIGHED: LazyLock<std::sync::Mutex<HashMap<PathBuf, Weighed>>> =
    LazyLock::new(Default::default);

/// A store's index, with the stamp it was loaded under: `None` when its
/// file changed while it was read, so nothing read through it is kept
/// under a stamp that is not its own.
type Stamped = (Option<ore_rs::IndexStamp>, Arc<ore_rs::Index>);

fn load_stamped(store: &Path) -> Option<Stamped> {
    let before = ore_rs::index_stamp(store);
    let index = ore_rs::Index::load(store).ok()?;
    let stamp = before.filter(|before| ore_rs::index_stamp(store) == Some(*before));
    Some((stamp, Arc::new(index)))
}

fn file_stamp(path: &Path) -> Option<(u64, SystemTime)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.len(), meta.modified().ok()?))
}

/// What the systems of one store share within a request: its index, read
/// on the first ORE no cache answers for, and the lock its weighing runs
/// under.
#[derive(Default)]
struct SharedStore {
    index: OnceCell<Option<Stamped>>,
    lock: tokio::sync::Mutex<()>,
}

/// A system's store, with its index read when first needed: sizes that
/// find a different store than the system names read that one
/// themselves. It also remembers the system's savings once they have been
/// asked for: the two stats fields of one request reach this value
/// through the same key, and the walk that answers the first serves the
/// second too.
pub struct StoreIndex {
    pub store: PathBuf,
    shared: Arc<SharedStore>,
    loads: Arc<AtomicUsize>,
    hits: Arc<AtomicUsize>,
    reads: Arc<AtomicUsize>,
    pool: SqlitePool,
    walks: Arc<AtomicUsize>,
    savings: OnceCell<Option<ore_rs::Savings>>,
}

impl StoreIndex {
    /// The store's index, read once a request and only when asked: `None`
    /// when it cannot be read.
    pub async fn index(&self) -> Option<Arc<ore_rs::Index>> {
        self.stamped().await.map(|(_, index)| index)
    }

    /// [`Self::index`], with the stamp it was loaded under.
    async fn stamped(&self) -> Option<Stamped> {
        self.shared
            .index
            .get_or_init(|| async {
                let store = self.store.clone();
                let index = spawn_blocking(move || load_stamped(&store))
                    .await
                    .ok()
                    .flatten();
                if index.is_some() {
                    self.loads.fetch_add(1, Ordering::Relaxed);
                }
                index
            })
            .await
            .clone()
    }

    /// The sizes of the thin OREs at `paths`, whose chunks lie in `store`;
    /// `None` when that store cannot be read. What [`WEIGHED`] still holds
    /// is taken from it; the rest is read, through the preloaded index for
    /// the system's own store, off disk for another, a grouped subsystem's
    /// or a misplaced file's. The own store's weighing runs under its lock,
    /// so passes asking at once wait for the first rather than all reading
    /// the same headers.
    pub async fn sizes_for(
        &self,
        store: &Path,
        paths: Vec<PathBuf>,
    ) -> Option<Vec<Option<ore_rs::Sizes>>> {
        let own = self.store == store;
        let _guard = if own {
            self.hits.fetch_add(1, Ordering::Relaxed);
            Some(self.shared.lock.lock().await)
        } else {
            None
        };
        let paths = Arc::new(paths);
        let (mut found, missing) = {
            let store = store.to_path_buf();
            let paths = paths.clone();
            spawn_blocking(move || {
                let stamp = ore_rs::index_stamp(&store);
                // the files are stat'ed before the cache is locked, so a
                // concurrent request waits on lookups, not on the disk
                let files: Vec<_> = paths.iter().map(|path| file_stamp(path)).collect();
                let weighed = WEIGHED.lock().unwrap_or_else(PoisonError::into_inner);
                let mut found = vec![None; paths.len()];
                let mut missing = Vec::new();
                for (i, (path, file)) in paths.iter().zip(files).enumerate() {
                    match (stamp, file, weighed.get(path)) {
                        (Some(stamp), Some(file), Some(known))
                            if known.index == stamp && known.file == file =>
                        {
                            found[i] = Some(Some(known.sizes))
                        }
                        _ => missing.push((i, file)),
                    }
                }
                (found, missing)
            })
            .await
            .ok()?
        };
        if !missing.is_empty() {
            // Kept under the stamp the index was loaded under, not the one
            // just looked up: the index may predate a rewrite since, and
            // what it gives must not pass for the new one's.
            let (stamp, index) = if own {
                self.stamped().await?
            } else {
                let store = store.to_path_buf();
                spawn_blocking(move || load_stamped(&store))
                    .await
                    .ok()
                    .flatten()?
            };
            self.reads.fetch_add(missing.len(), Ordering::Relaxed);
            let paths = paths.clone();
            let read = spawn_blocking(move || {
                let read: Vec<_> = missing
                    .into_par_iter()
                    .map(|(i, file)| {
                        let sizes = index.game_sizes(&[paths[i].as_path()]).pop().flatten();
                        (i, file, sizes)
                    })
                    .collect();
                let mut weighed = WEIGHED.lock().unwrap_or_else(PoisonError::into_inner);
                for (i, file, sizes) in &read {
                    if let (Some(index), Some(file), Some(sizes)) = (stamp, *file, *sizes) {
                        weighed.insert(paths[*i].clone(), Weighed { file, index, sizes });
                    }
                }
                read
            })
            .await
            .ok()?;
            for (i, _, sizes) in read {
                found[i] = Some(sizes);
            }
        }
        Some(found.into_iter().map(Option::flatten).collect())
    }

    /// The savings of the system named by `system_id`, computed once and
    /// kept: the romfiles, the walk of the ORE headers, and the sum run
    /// once however many stats fields ask. A `None` is kept as readily as
    /// a number — files that live in no readable store save and pay
    /// nothing, on every asking.
    async fn savings(self: &Arc<Self>, system_id: i64) -> Option<ore_rs::Savings> {
        *self
            .savings
            .get_or_init(|| async {
                let paths = system_paths(&self.pool, system_id, false).await.ok()?;
                self.walks.fetch_add(1, Ordering::Relaxed);
                crate::ore::store_savings_loaded(paths, Some(self.clone())).await
            })
            .await
    }
}

/// The files of a system, all of them or its 1G1R games', resolved to
/// absolute paths on a connection given back before anything is weighed:
/// a field holding one while it reads OREs, or waits on another that does,
/// starves the pool into its acquire timeout.
async fn system_paths(
    pool: &SqlitePool,
    system_id: i64,
    one_region: bool,
) -> Result<Vec<(PathBuf, u64)>> {
    let mut connection = pool.acquire().await?;
    let romfiles = find_system_romfiles(&mut connection, system_id, one_region).await?;
    Ok(crate::ore::resolve_romfiles(&mut connection, &romfiles).await)
}

impl Loader<i64> for StoreIndexLoader {
    type Value = Arc<StoreIndex>;
    type Error = Error;

    async fn load(&self, systems: &[i64]) -> Result<HashMap<i64, Self::Value>, Self::Error> {
        let mut connection = self.pool.acquire().await?;
        let mut stores = Vec::new();
        for system_id in systems.iter().unique() {
            if let Some(system) = find_system_by_id_opt(&mut connection, *system_id).await
                && let Ok(store) = crate::ore::system_store(&mut connection, &system).await
            {
                stores.push((*system_id, store));
            }
        }
        drop(connection);
        // Nothing is read here: a store's index waits for the first ORE no
        // cache answers for. Grouped systems share their store's.
        let mut shared: HashMap<PathBuf, Arc<SharedStore>> = HashMap::new();
        let mut indexes = HashMap::new();
        for (system_id, store) in stores {
            if !store.is_dir() {
                continue;
            }
            let shared = shared.entry(store.clone()).or_default().clone();
            indexes.insert(
                system_id,
                Arc::new(StoreIndex {
                    store,
                    shared,
                    loads: self.loads.clone(),
                    hits: self.hits.clone(),
                    reads: self.reads.clone(),
                    pool: self.pool.clone(),
                    walks: self.walks.clone(),
                    savings: OnceCell::new(),
                }),
            );
        }
        Ok(indexes)
    }
}

pub struct QueryRoot;

#[Object]
impl QueryRoot {
    async fn version(&self) -> Result<String> {
        Ok(env!("CARGO_PKG_VERSION").to_string())
    }

    async fn dependencies(&self) -> Result<Vec<Dependency>> {
        Ok(super::info::dependencies()
            .await
            .into_iter()
            .map(|(name, result)| Dependency {
                name: name.to_string(),
                version: result.ok(),
            })
            .collect())
    }

    /// Redump systems the server can fetch: those not yet in the database, or
    /// with `update`, those already in it whose DATs can be refreshed.
    async fn downloadable_systems(
        &self,
        ctx: &Context<'_>,
        #[graphql(default = false)] update: bool,
    ) -> Result<Vec<String>> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        Ok(find_redump_systems(&mut *pool.acquire().await?, update).await)
    }

    async fn system_count(&self, ctx: &Context<'_>) -> Result<i64> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        Ok(count_systems(&mut *pool.acquire().await?).await)
    }

    async fn game_count(&self, ctx: &Context<'_>) -> Result<i64> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        Ok(count_games(&mut *pool.acquire().await?).await)
    }

    async fn rom_count(&self, ctx: &Context<'_>) -> Result<i64> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        Ok(count_roms(&mut *pool.acquire().await?).await)
    }

    /// What `sortRoms` would do now, for one system or all of them.
    async fn sort_plan(
        &self,
        ctx: &Context<'_>,
        system_id: Option<i64>,
    ) -> Result<crate::sort_roms::SortPlan> {
        log::debug!("query::sort_plan({system_id:?})");
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = pool.acquire().await?;
        let system_name = match system_id {
            Some(id) => match find_system_by_id_opt(&mut connection, id).await {
                Some(system) => Some(system.name),
                None => return Err(Error::new(format!("System {id} not found"))),
            },
            None => None,
        };
        let matches = crate::mutation::sort_matches(system_name)?;
        let progress_bar = indicatif::ProgressBar::hidden();
        Ok(crate::sort_roms::plan(&mut connection, &matches, &progress_bar).await?)
    }

    /// What the sort preferences of a system, or the global ones, do to one
    /// title: the one of the game `gameId`, or the most telling. `proposed`
    /// regions stand in for the ones set.
    async fn sort_preview(
        &self,
        ctx: &Context<'_>,
        system_id: Option<i64>,
        game_id: Option<i64>,
        proposed: Option<crate::sort_roms::SortRegions>,
    ) -> Result<crate::sort_roms::SortPreview> {
        log::debug!("query::sort_preview({system_id:?}, {game_id:?}, {proposed:?})");
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = pool.acquire().await?;
        let system = match system_id {
            Some(id) => match find_system_by_id_opt(&mut connection, id).await {
                Some(system) => Some(system),
                None => return Err(Error::new(format!("System {id} not found"))),
            },
            None => None,
        };
        let preview =
            crate::sort_roms::preview(&mut connection, system.as_ref(), game_id, proposed).await?;
        Ok(preview)
    }

    /// What `purgeRoms` would delete now: every file and record, those no
    /// selection names but that go with it included.
    async fn purge_plan(
        &self,
        ctx: &Context<'_>,
        missing: bool,
        orphan: bool,
        trash: bool,
        foreign: bool,
    ) -> Result<crate::purge_roms::PurgePlan> {
        log::debug!("query::purge_plan({missing}, {orphan}, {trash}, {foreign})");
        let pool = ctx.data_unchecked::<SqlitePool>();
        let selection = crate::purge_roms::Selection {
            missing,
            orphan,
            trash,
            foreign,
        };
        let progress_bar = indicatif::ProgressBar::hidden();
        Ok(crate::purge_roms::plan(&mut *pool.acquire().await?, &progress_bar, selection).await?)
    }

    async fn settings(&self, ctx: &Context<'_>) -> Result<Vec<Setting>> {
        log::debug!("query::get settings()");
        let pool = ctx.data_unchecked::<SqlitePool>();
        Ok(find_settings(&mut *pool.acquire().await?, None).await)
    }

    /// What converting a system would find, by target format.
    async fn conversion_plan(
        &self,
        ctx: &Context<'_>,
        system_id: i64,
    ) -> Result<crate::convert_roms::report::Plan> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = pool.acquire().await?;
        let Some(system) = find_system_by_id_opt(&mut connection, system_id).await else {
            return Err(Error::new(format!("System {system_id} not found")));
        };
        Ok(crate::convert_roms::report::plan(&mut connection, &system).await?)
    }

    /// The command line that exports a system, or one of its games, to
    /// `directory`, quoted for `shell`.
    async fn export_command(
        &self,
        ctx: &Context<'_>,
        system_id: i64,
        game_id: Option<i64>,
        format: String,
        directory: String,
        shell: crate::export_roms::command::Shell,
    ) -> Result<String> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = pool.acquire().await?;
        let Some(system) = find_system_by_id_opt(&mut connection, system_id).await else {
            return Err(Error::new(format!("System {system_id} not found")));
        };
        let game = match game_id {
            Some(id) => match find_game_by_id_opt(&mut connection, id).await? {
                Some(game) if game.system_id == system_id => Some(game.name),
                _ => return Err(Error::new(format!("Game {id} not found"))),
            },
            None => None,
        };
        let command = crate::export_roms::command::command;
        Ok(command(
            &system.name,
            game.as_deref(),
            &format,
            &directory,
            shell,
        )?)
    }

    /// The formats `export-roms` takes for a system.
    async fn export_formats(&self, ctx: &Context<'_>, system_id: i64) -> Result<Vec<&'static str>> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = pool.acquire().await?;
        let Some(system) = find_system_by_id_opt(&mut connection, system_id).await else {
            return Err(Error::new(format!("System {system_id} not found")));
        };
        Ok(crate::export_roms::formats(&system).to_vec())
    }

    /// Where a system's files go, whether it has any yet.
    async fn system_directory(&self, ctx: &Context<'_>, system_id: i64) -> Result<Option<String>> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = pool.acquire().await?;
        let Some(system) = find_system_by_id_opt(&mut connection, system_id).await else {
            return Ok(None);
        };
        let directory = get_system_directory(&mut connection, &system).await?;
        Ok(Some(directory.display().to_string()))
    }

    async fn system_settings(&self, ctx: &Context<'_>, system_id: i64) -> Result<Vec<Setting>> {
        log::debug!("query::system_settings({})", system_id);
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut conn = pool.acquire().await?;
        let global = find_settings(&mut conn, None).await;
        let mut overrides = find_settings(&mut conn, Some(system_id)).await;
        // the store settings shown are the ones the store follows
        let store_id =
            crate::ore::settings_system_id(&mut conn, "ORE_STORE", Some(system_id)).await?;
        if store_id != Some(system_id) {
            let is_store = |s: &Setting| crate::ore::STORE_SETTINGS.contains(&s.key.as_str());
            overrides.retain(|s| !is_store(s));
            overrides.extend(
                find_settings(&mut conn, store_id)
                    .await
                    .into_iter()
                    .filter(is_store),
            );
        }
        let mut merged: HashMap<String, Setting> =
            global.into_iter().map(|s| (s.key.clone(), s)).collect();
        for setting in overrides {
            merged.insert(setting.key.clone(), setting);
        }
        let mut result: Vec<Setting> = merged.into_values().collect();
        result.sort_by(|a, b| a.key.cmp(&b.key));
        Ok(result)
    }

    async fn systems(&self, ctx: &Context<'_>) -> Result<Vec<System>> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        Ok(find_systems(&mut *pool.acquire().await?).await)
    }

    /// One system by id, through the loader the games' `system` field
    /// already uses: the info modal asks a single system its DAT and its
    /// counts, and fetching every system to pick a row out of the answer
    /// is not an answer.
    async fn system(&self, ctx: &Context<'_>, system_id: i64) -> Result<Option<System>> {
        ctx.data_unchecked::<DataLoader<SystemLoader>>()
            .load_one(system_id)
            .await
    }

    /// Games of a system, ordered by name.
    ///
    /// `offset` and `limit` let a client pull a large system in pieces rather
    /// than waiting on one multi megabyte response; omitting `limit` returns
    /// everything.
    async fn games(
        &self,
        ctx: &Context<'_>,
        system_id: i64,
        offset: Option<i64>,
        limit: Option<i64>,
    ) -> Result<Vec<Game>> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        let connection = &mut *pool.acquire().await?;
        Ok(match limit {
            Some(limit) => {
                find_games_by_system_id_paged(connection, system_id, offset.unwrap_or(0), limit)
                    .await
            }
            None => find_games_by_system_id(connection, system_id).await,
        })
    }

    async fn game_information(&self, game_name: String) -> Result<GameInformation> {
        let mut title: String = String::new();
        let mut regions: Vec<String> = vec![];
        let mut languages: Vec<String> = vec![];
        let mut release: Option<String> = None;
        let mut flags: Vec<String> = vec![];

        if let Ok(name) = NoIntroName::try_parse(&game_name) {
            for token in name.iter() {
                match token {
                    NoIntroToken::Title(parsed_title) => title = parsed_title.to_string(),
                    NoIntroToken::Region {
                        regions: parsed_regions,
                        ..
                    } => regions.extend(
                        Region::to_normalized_region_string(parsed_regions)
                            .split('-')
                            .map(str::to_string),
                    ),
                    NoIntroToken::Languages(parsed_languages) => {
                        languages.extend(parsed_languages.iter().map(|l| l.code.to_string()))
                    }
                    NoIntroToken::Release { status, .. } => release = Some(status.to_string()),
                    NoIntroToken::Flag { flag, .. } => {
                        flags.extend(flag.split(", ").map(str::to_string))
                    }
                    _ => {}
                }
            }
        }
        Ok(GameInformation {
            title,
            regions,
            languages,
            release,
            flags,
        })
    }

    async fn roms(&self, ctx: &Context<'_>, game_id: i64) -> Result<Vec<Rom>> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        Ok(find_roms_by_game_id_parents(&mut *pool.acquire().await?, game_id).await)
    }

    async fn total_original_size(&self, ctx: &Context<'_>, system_id: i64) -> Result<i64> {
        system_size(ctx, system_id, false, false).await
    }

    async fn one_region_original_size(&self, ctx: &Context<'_>, system_id: i64) -> Result<i64> {
        system_size(ctx, system_id, false, true).await
    }

    async fn total_actual_size(&self, ctx: &Context<'_>, system_id: i64) -> Result<i64> {
        system_size(ctx, system_id, true, false).await
    }

    async fn one_region_actual_size(&self, ctx: &Context<'_>, system_id: i64) -> Result<i64> {
        system_size(ctx, system_id, true, true).await
    }

    /// The games `libraryStats` counts, system by system.
    async fn game_counts(&self, ctx: &Context<'_>) -> Result<Vec<SystemGameCounts>> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        Ok(count_games_by_system(&mut *pool.acquire().await?).await)
    }

    /// The statistics card's figures for the whole library. The sizes and
    /// the store figures add up the systems' own: a shared store's figures
    /// are split between its systems, so their sum counts it once.
    async fn library_stats(&self, ctx: &Context<'_>) -> Result<LibraryStats> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        // The counts, the original sizes and every system's files on one
        // connection, given back before any store is touched.
        let (mut stats, systems) = {
            let mut connection = pool.acquire().await?;
            let stats = count_library(&mut connection).await;
            let mut systems = Vec::new();
            for system in find_systems(&mut connection).await {
                let all = find_system_romfiles(&mut connection, system.id, false).await?;
                let one_region = find_system_romfiles(&mut connection, system.id, true).await?;
                systems.push((
                    system.id,
                    crate::ore::resolve_romfiles(&mut connection, &all).await,
                    crate::ore::resolve_romfiles(&mut connection, &one_region).await,
                ));
            }
            (stats, systems)
        };
        let stores = ctx
            .data_unchecked::<DataLoader<StoreIndexLoader>>()
            .load_many(systems.iter().map(|(system_id, _, _)| *system_id))
            .await
            .unwrap_or_default();
        // Every system at once: a store's weighing runs under its lock, and
        // what one system of a group reads serves the others.
        let weighed = futures::future::try_join_all(systems.into_iter().map(
            |(system_id, all, one_region)| {
                let store = stores.get(&system_id).cloned();
                async move {
                    let (total, one_region, savings) = futures::join!(
                        crate::ore::actual_size_loaded(all.clone(), store.clone()),
                        crate::ore::actual_size_loaded(one_region, store.clone()),
                        crate::ore::store_savings_loaded(all, store),
                    );
                    Ok::<_, Error>((total?, one_region?, savings))
                }
            },
        ))
        .await?;
        for (total, one_region, savings) in weighed {
            stats.total_actual_size += total as i64;
            stats.one_region_actual_size += one_region as i64;
            if let Some(savings) = savings {
                *stats.store_dedup_saved.get_or_insert(0) += savings.dedup_saved as i64;
                *stats.store_parity_cost.get_or_insert(0) += savings.parity as i64;
            }
        }
        Ok(stats)
    }

    async fn store_dedup_saved(&self, ctx: &Context<'_>, system_id: i64) -> Result<Option<i64>> {
        Ok(store_savings_of(ctx, system_id)
            .await
            .map(|savings| savings.dedup_saved as i64))
    }

    async fn store_parity_cost(&self, ctx: &Context<'_>, system_id: i64) -> Result<Option<i64>> {
        Ok(store_savings_of(ctx, system_id)
            .await
            .map(|savings| savings.parity as i64))
    }

    /// The ORE store a system's thin OREs live in: its path and weight,
    /// what it saves and costs as a whole, this system's part of that,
    /// and every system sharing it. `None` when none exists above the
    /// system's directory: the info modal's store section, like the
    /// stats, is an extra an ordinary folder never shows.
    async fn system_store(&self, ctx: &Context<'_>, system_id: i64) -> Result<Option<StoreInfo>> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        // What the database knows, on a connection given back before the
        // store is read: its stats and the system's savings are disk work.
        let (store, systems, shared) = {
            let connection = &mut *pool.acquire().await?;
            let Some(system) = find_system_by_id_opt(connection, system_id).await else {
                return Ok(None);
            };
            let Ok(store) = crate::ore::system_store(connection, &system).await else {
                return Ok(None);
            };
            if !store.is_dir() {
                return Ok(None);
            }
            // Every system whose directory holds this store: the group
            // `GROUP_SUBSYSTEMS` builds, this system named too. The directory
            // walk is disk work, but a system's directory is one stat per
            // system, and only the info modal asks.
            let mut systems = Vec::new();
            let mut shared = false;
            for other in find_systems(connection).await {
                if let Ok(other_store) = crate::ore::system_store(connection, &other).await
                    && other_store == store
                {
                    shared |= other.id == system_id;
                    systems.push(other.name);
                }
            }
            (store, systems, shared)
        };
        let savings = if shared {
            store_savings_of(ctx, system_id).await
        } else {
            None
        };
        let stats = spawn_blocking({
            let store = store.clone();
            move || ore_rs::store_stats(&store)
        })
        .await
        .ok()
        .and_then(|stats| stats.ok());
        let size = spawn_blocking({
            let store = store.clone();
            move || ore_rs::store_size(&store)
        })
        .await
        .ok()
        .and_then(|size| size.ok())
        .unwrap_or(0);
        Ok(stats.map(|stats| StoreInfo {
            path: store.display().to_string(),
            size: size as i64,
            dedup_saved: stats.dedup_saved as i64,
            parity_cost: stats.parity as i64,
            system_dedup_saved: savings.map_or(0, |savings| savings.dedup_saved as i64),
            system_parity_cost: savings.map_or(0, |savings| savings.parity as i64),
            systems,
        }))
    }

    /// What one game weighs: what its DAT declares, what it weighs on
    /// disk, and — its files being thin OREs — what it owns, shares, and
    /// would weigh detached. Asked lazily by the info modal, the store
    /// index served by the same request loader the sizes share.
    async fn game_sizes(&self, ctx: &Context<'_>, game_id: i64) -> Result<GameSizes> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        // The connection goes back before any ORE or store index is read:
        // a field holding one through those starves the pool.
        let (original_size, system_id, paths) = {
            let mut connection = pool.acquire().await?;
            let romfiles = find_romfiles_by_game_id(&mut connection, game_id).await;
            let original_size: i64 = sqlx::query_as::<_, (i64,)>(AssertSqlSafe(
                "SELECT COALESCE(SUM(size), 0) FROM roms WHERE game_id = ?",
            ))
            .bind(game_id)
            .fetch_one(&mut *connection)
            .await
            .map(|row| row.0)?;
            let game = find_game_by_id(&mut connection, game_id).await;
            let paths = crate::ore::resolve_romfiles(&mut connection, &romfiles).await;
            (original_size, game.system_id, paths)
        };
        let actual_size = paths_size_loaded(ctx, system_id, paths.clone()).await?;
        let ore = game_ore_sizes(ctx, system_id, &paths).await?;
        Ok(GameSizes {
            original_size,
            actual_size,
            ore_own: ore.map(|ore| ore.0),
            ore_share: ore.map(|ore| ore.1),
            ore_standalone: ore.map(|ore| ore.2),
        })
    }

    /// Inspect the file holding a ROM, hashing it only on request.
    async fn identify(
        &self,
        ctx: &Context<'_>,
        rom_id: i64,
        #[graphql(default)] files: bool,
    ) -> Result<Vec<String>> {
        let mut connection = ctx.data_unchecked::<SqlitePool>().acquire().await?;
        Ok(crate::identify::stored(&mut connection, rom_id, files).await?)
    }

    /// What the ORE holding a ROM records about itself, and what rebuilding
    /// it with today's keys and settings would change: null when the ROM has
    /// no file or its file is not an ORE. Asked lazily by the ROM info modal.
    async fn ore_details(&self, ctx: &Context<'_>, rom_id: i64) -> Result<Option<OreDetails>> {
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = pool.acquire().await?;
        let Some(rom) = find_rom_by_id_opt(&mut connection, rom_id).await else {
            return Ok(None);
        };
        let Some(romfile_id) = rom.romfile_id else {
            return Ok(None);
        };
        let Some(romfile) = find_romfile_by_id_opt(&mut connection, romfile_id).await? else {
            return Ok(None);
        };
        if !has_extension(Path::new(&romfile.path), ORE_EXTENSION) {
            return Ok(None);
        }
        let game = find_game_by_id(&mut connection, rom.game_id).await;
        let Some(system) = find_system_by_id_opt(&mut connection, game.system_id).await else {
            return Ok(None);
        };
        let path = romfile.as_common(&mut connection).await?.path;
        Ok(Some(
            crate::ore::ore_details(&mut connection, &system, &path).await?,
        ))
    }
}
