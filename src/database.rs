use super::model::*;
use super::util::is_safe_relative_name;
use anyhow::{Result, bail};
use itertools::Itertools;
use sqlx::migrate::Migrator;
use sqlx::prelude::*;
use sqlx::sqlite::{
    SqliteConnectOptions, SqliteConnection, SqliteLockingMode, SqlitePool, SqlitePoolOptions,
    SqliteSynchronous,
};
use sqlx::{Acquire, AssertSqlSafe, Sqlite, Transaction};
use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::convert::TryFrom;
use std::str::FromStr;
use std::time::Duration;

static MIGRATOR: Migrator = sqlx::migrate!();

pub async fn establish_connection(url: &str) -> SqlitePool {
    // long-lived processes — the web server and the MCP server — need a real pool
    let max_connections = if cfg!(any(feature = "server", feature = "mcp")) {
        5
    } else {
        1
    };

    // these pragmas only last for the connection they run on, so they go in
    // the connect options, which the pool applies to every connection it opens.
    // locking stays at Normal in every build: EXCLUSIVE is held until the
    // connection closes, not just per transaction, so a CLI running next to a
    // server would starve it for the length of its whole run. the busy timeout
    // makes most writers wait for the lock instead of failing with SQLITE_BUSY:
    // a deferred transaction that read before another connection committed
    // still fails at once, as WAL can't wait out a stale snapshot.
    let options = SqliteConnectOptions::from_str(url)
        .unwrap_or_else(|_| panic!("Error parsing {}", url))
        .foreign_keys(true)
        .locking_mode(SqliteLockingMode::Normal)
        .busy_timeout(Duration::from_secs(30))
        .synchronous(SqliteSynchronous::Normal)
        .pragma("temp_store", "MEMORY")
        .pragma("mmap_size", "268435456")
        .pragma("cache_size", "10000");

    let pool = SqlitePoolOptions::new()
        .min_connections(1)
        .max_connections(max_connections)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with(options)
        .await
        .unwrap_or_else(|_| panic!("Error connecting to {}", url));

    pool.execute("PRAGMA journal_mode = WAL;")
        .await
        .expect("Failed to set PRAGMA journal_mode");
    pool.execute("PRAGMA auto_vacuum = INCREMENTAL;")
        .await
        .expect("Failed to set PRAGMA auto_vacuum");

    MIGRATOR
        .run(&pool)
        .await
        .expect("Failed to run database migrations");
    // imports refuse unsafe names now: only an upgrade, which sets the flag,
    // can bring old ones, and the flag only clears with them gone
    let mut connection = pool.acquire().await.expect("Failed to acquire connection");
    let pending = sqlx::query!("SELECT pending FROM unsafe_names_check")
        .fetch_optional(&mut *connection)
        .await
        .expect("Error while reading the unsafe names check");
    if pending.is_some() {
        let mut transaction = begin_transaction(&mut connection).await;
        delete_unsafe_names(&mut transaction).await;
        sqlx::query!("DELETE FROM unsafe_names_check")
            .execute(&mut *transaction)
            .await
            .expect("Error while clearing the unsafe names check");
        commit_transaction(transaction).await;
    }
    drop(connection);

    pool
}

/// Delete the systems, games and ROMs whose names climb out of the directory
/// they are joined to, which older versions imported from crafted DATs and
/// IRDs, and which a migration turning `\` into `/` would otherwise arm.
pub async fn delete_unsafe_names(connection: &mut SqliteConnection) {
    let systems = sqlx::query!("SELECT id, name FROM systems")
        .fetch_all(&mut *connection)
        .await
        .expect("Error while finding systems");
    for system in systems.iter().filter(|s| !is_safe_relative_name(&s.name)) {
        log::warn!("Deleting system \"{}\": its name is unsafe", system.name);
        delete_system_by_id(connection, system.id).await;
    }
    let games = sqlx::query!("SELECT id, name FROM games")
        .fetch_all(&mut *connection)
        .await
        .expect("Error while finding games");
    for game in games.iter().filter(|g| !is_safe_relative_name(&g.name)) {
        log::warn!("Deleting game \"{}\": its name is unsafe", game.name);
        sqlx::query!("DELETE FROM games WHERE id = ?", game.id)
            .execute(&mut *connection)
            .await
            .unwrap_or_else(|_| panic!("Error while deleting game with id {}", game.id));
    }
    let roms = sqlx::query!("SELECT id, name FROM roms")
        .fetch_all(&mut *connection)
        .await
        .expect("Error while finding roms");
    for rom in roms.iter().filter(|r| !is_safe_relative_name(&r.name)) {
        log::warn!("Deleting ROM \"{}\": its name is unsafe", rom.name);
        delete_rom_by_id(connection, rom.id).await;
    }
}

pub async fn begin_transaction(connection: &mut SqliteConnection) -> Transaction<'_, Sqlite> {
    Acquire::begin(connection)
        .await
        .expect("Failed to begin transaction")
}

/// Begins a transaction that holds the write lock from the start. A deferred
/// transaction whose read snapshot a concurrent commit went past cannot
/// upgrade to a write, and WAL cannot wait that out, so use this where a
/// write must not fail on a commit racing between the read and the write it
/// follows — as when storing the path of a file that has already moved.
pub async fn begin_immediate_transaction(
    connection: &mut SqliteConnection,
) -> Transaction<'_, Sqlite> {
    try_begin_immediate_transaction(connection)
        .await
        .expect("Failed to begin immediate transaction")
}

/// [`begin_immediate_transaction`] for a caller that has something to undo when
/// another connection keeps the write lock for longer than the busy timeout.
pub async fn try_begin_immediate_transaction(
    connection: &mut SqliteConnection,
) -> Result<Transaction<'_, Sqlite>, sqlx::Error> {
    connection.begin_with("BEGIN IMMEDIATE").await
}

pub async fn commit_transaction(transaction: Transaction<'_, Sqlite>) {
    transaction
        .commit()
        .await
        .expect("Failed to commit transaction");
}

pub async fn optimize_database(pool: SqlitePool) {
    pool.execute(
        "
            PRAGMA incremental_vacuum;
            PRAGMA optimize;
            PRAGMA wal_checkpoint(truncate);
        ",
    )
    .await
    .expect("Failed to optimize the database");
}

/// The database's change counter as this connection sees it: it moves when
/// another connection, in this process or another, commits or resets the
/// write-ahead log, as the truncating checkpoint of `optimize_database` does.
#[cfg(feature = "server")]
pub async fn get_data_version(connection: &mut SqliteConnection) -> anyhow::Result<i64> {
    let version = sqlx::query_scalar::<_, i64>("PRAGMA data_version")
        .fetch_one(connection)
        .await?;
    Ok(version)
}

pub async fn create_system_from_xml(
    connection: &mut SqliteConnection,
    system_xml: &SystemXml,
    custom_name: Option<&String>,
    custom_extension: Option<&String>,
    arcade: bool,
) -> i64 {
    let name = system_xml.name.replace(" (Parent-Clone)", "");
    sqlx::query!(
        "
        INSERT INTO systems (name, custom_name, custom_extension, description, version, url, arcade)
        VALUES (?, ?, ?, ?, ?, ?, ?)
        ",
        name,
        custom_name,
        custom_extension,
        system_xml.description,
        system_xml.version,
        system_xml.url,
        arcade,
    )
    .execute(connection)
    .await
    .expect("Error while creating system")
    .last_insert_rowid()
}

pub async fn update_system_from_xml(
    connection: &mut SqliteConnection,
    id: i64,
    system_xml: &SystemXml,
    custom_name: Option<&String>,
    custom_extension: Option<&String>,
    arcade: bool,
) {
    let name = system_xml.name.replace(" (Parent-Clone)", "");
    sqlx::query!(
        "
        UPDATE systems
        SET name = ?, custom_name = ?, custom_extension = ?, description = ?, version = ?, url = ?, arcade = ?
        WHERE id = ?
        ",
        name,
        custom_name,
        custom_extension,
        system_xml.description,
        system_xml.version,
        system_xml.url,
        arcade,
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while updating system with id {}", id));
}

pub async fn update_system_completion(connection: &mut SqliteConnection, id: i64) {
    sqlx::query!(
        "
        UPDATE systems
        SET completion = CASE
        WHEN NOT EXISTS (
            SELECT 1
            FROM games
            WHERE games.system_id = systems.id
            AND games.completion != 2
            AND games.sorting != 2
        ) THEN 2
        WHEN NOT EXISTS (
            SELECT 1
            FROM games
            WHERE games.system_id = systems.id
            AND games.completion != 0
            AND games.sorting != 2
        ) THEN 0
        ELSE 1
        END
        WHERE id = ?
        ",
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while marking system with id {} as complete", id));
}

pub async fn update_system_merging(connection: &mut SqliteConnection, id: i64, merging: Merging) {
    let merging = merging as i8;
    sqlx::query!(
        "
        UPDATE systems
        SET merging = ?
        WHERE id = ?
        ",
        merging,
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while updating system with id {} merging", merging));
}

pub async fn count_systems(connection: &mut SqliteConnection) -> i64 {
    sqlx::query!(
        "
        SELECT COUNT(id) AS 'count!'
        FROM systems
        ",
    )
    .fetch_one(connection)
    .await
    .expect("Error while counting systems")
    .count
}

pub async fn find_systems(connection: &mut SqliteConnection) -> Vec<System> {
    sqlx::query_as!(
        System,
        "
        SELECT *,
            (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.completion = 2 AND games.sorting != 2) AS games_complete,
            (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.sorting != 2) AS games_total
        FROM systems
        ORDER BY name
        ",
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding systems")
}

/// The library's counts and original sizes for the statistics card, its
/// actual sizes left at zero for the caller to fill.
#[cfg(feature = "server")]
pub async fn count_library(connection: &mut SqliteConnection) -> LibraryStats {
    let row = sqlx::query!(
        r#"
        SELECT
            (SELECT COUNT(*) FROM systems) AS "systems!: i64",
            (SELECT COUNT(*) FROM games WHERE sorting != 2) AS "games!: i64",
            (SELECT COUNT(*) FROM games WHERE sorting != 2 AND completion = 2) AS "games_complete!: i64",
            (SELECT COUNT(*) FROM games WHERE sorting != 2 AND completion = 1) AS "games_incomplete!: i64",
            (SELECT COUNT(*) FROM games WHERE sorting = 2) AS "games_ignored!: i64",
            (SELECT COUNT(*) FROM patches) AS "patches!: i64",
            (SELECT COUNT(*) FROM roms) AS "roms!: i64",
            (SELECT COUNT(DISTINCT romfile_id) FROM roms) AS "romfiles!: i64",
            (SELECT COALESCE(SUM(size), 0) FROM roms WHERE romfile_id IS NOT NULL) AS "total_original_size!: i64",
            (SELECT COALESCE(SUM(roms.size), 0) FROM roms JOIN games ON roms.game_id = games.id WHERE roms.romfile_id IS NOT NULL AND games.sorting = 1) AS "one_region_original_size!: i64"
        "#,
    )
    .fetch_one(connection)
    .await
    .expect("Error while counting the library");
    LibraryStats {
        systems: row.systems,
        games: row.games,
        games_complete: row.games_complete,
        games_incomplete: row.games_incomplete,
        games_ignored: row.games_ignored,
        patches: row.patches,
        roms: row.roms,
        romfiles: row.romfiles,
        total_original_size: row.total_original_size,
        one_region_original_size: row.one_region_original_size,
        ..Default::default()
    }
}

pub async fn find_arcade_systems(connection: &mut SqliteConnection) -> Vec<System> {
    sqlx::query_as!(
        System,
        "
        SELECT *,
            (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.completion = 2 AND games.sorting != 2) AS games_complete,
            (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.sorting != 2) AS games_total
        FROM systems
        WHERE arcade = true
        ORDER BY name
        ",
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding arcade systems")
}

pub async fn find_empty_systems(connection: &mut SqliteConnection) -> Vec<System> {
    sqlx::query_as!(
        System,
        "
        SELECT *,
            (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.completion = 2 AND games.sorting != 2) AS games_complete,
            (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.sorting != 2) AS games_total
        FROM systems
        WHERE systems.completion = 0
        AND NOT EXISTS (
            SELECT 1
            FROM games
            WHERE systems.id = games.system_id
            AND games.completion != 0)
        ORDER BY systems.name
        ",
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding empty systems")
}

pub async fn find_systems_by_url(connection: &mut SqliteConnection, url: &str) -> Vec<System> {
    sqlx::query_as!(
        System,
        "
        SELECT *,
            (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.completion = 2 AND games.sorting != 2) AS games_complete,
            (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.sorting != 2) AS games_total
        FROM systems
        WHERE url = ?
        ORDER BY name
        ",
        url,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding systems with url {}", url))
}

pub async fn find_systems_by_name_like(
    connection: &mut SqliteConnection,
    name: &str,
) -> Vec<System> {
    sqlx::query_as!(
        System,
        "
        SELECT *,
            (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.completion = 2 AND games.sorting != 2) AS games_complete,
            (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.sorting != 2) AS games_total
        FROM systems
        WHERE name LIKE ?
        ",
        name,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding system with name {}", name))
}

/// Resolve a list of user-supplied system name patterns into systems, sorted by
/// id and de-duplicated.
///
/// `Vec::dedup_by_key` only collapses *adjacent* duplicates, so the sort first
/// ensures two overlapping patterns (e.g. `"PlayStation"` and `"PlayStation 3"`)
/// cannot leave the same system id twice in the list and get processed twice.
/// A pattern matching no system is an error, or the command would silently do nothing.
pub async fn resolve_systems_by_name_like(
    connection: &mut SqliteConnection,
    system_names: impl Iterator<Item = impl AsRef<str>>,
) -> Result<Vec<System>> {
    let mut systems: Vec<System> = vec![];
    for system_name in system_names {
        let system_name = system_name.as_ref();
        let mut matching_systems = find_systems_by_name_like(connection, system_name).await;
        if matching_systems.is_empty() {
            bail!("No matching system found for \"{}\"", system_name);
        }
        systems.append(&mut matching_systems);
    }
    systems.sort_by_key(|system| system.id);
    systems.dedup_by_key(|system| system.id);
    Ok(systems)
}

pub async fn find_system_by_id(connection: &mut SqliteConnection, id: i64) -> System {
    sqlx::query_as!(
        System,
        "
        SELECT *,
            (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.completion = 2 AND games.sorting != 2) AS games_complete,
            (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.sorting != 2) AS games_total
        FROM systems
        WHERE id = ?
        ",
        id,
    )
    .fetch_one(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding system with id {}", id))
}

/// The same lookup as `find_system_by_id`, but `None` instead of a panic when
/// the row is missing, for validating ids that come from untrusted input.
pub async fn find_system_by_id_opt(connection: &mut SqliteConnection, id: i64) -> Option<System> {
    sqlx::query_as!(
        System,
        "
        SELECT *,
            (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.completion = 2 AND games.sorting != 2) AS games_complete,
            (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.sorting != 2) AS games_total
        FROM systems
        WHERE id = ?
        ",
        id,
    )
    .fetch_optional(connection)
    .await
    .ok()
    .flatten()
}

pub async fn find_system_by_name(connection: &mut SqliteConnection, name: &str) -> Option<System> {
    let name = name.replace(" (Parent-Clone)", "");
    sqlx::query_as!(
        System,
        "
        SELECT *,
            (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.completion = 2 AND games.sorting != 2) AS games_complete,
            (SELECT COUNT(*) FROM games WHERE games.system_id = systems.id AND games.sorting != 2) AS games_total
        FROM systems
        WHERE name = ?
        ",
        name,
    )
    .fetch_optional(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding system with name {}", name))
}

pub async fn delete_system_by_id(connection: &mut SqliteConnection, id: i64) {
    sqlx::query!(
        "
        DELETE FROM systems
        WHERE id = ?
        ",
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while deleting system with id {}", id));
}

/// A DAT game's categories as stored in `games.categories`: joined with `|`,
/// or none when the DAT gives none.
fn join_categories(categories: &[String]) -> Option<String> {
    if categories.is_empty() {
        None
    } else {
        Some(categories.join("|"))
    }
}

pub async fn create_game_from_xml(
    connection: &mut SqliteConnection,
    game_xml: &GameXml,
    regions: &str,
    system_id: i64,
    parent_id: Option<i64>,
    bios_id: Option<i64>,
    custom: bool,
) -> i64 {
    let categories = join_categories(&game_xml.categories);
    let serials = game_xml.serials.join("|");
    sqlx::query!(
        "
        INSERT INTO games (name, description, comment, device, bios, regions, system_id, parent_id, bios_id, categories, serials, version, custom)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ",
        game_xml.name,
        game_xml.description,
        game_xml.comment,
        game_xml.isdevice,
        game_xml.isbios,
        regions,
        system_id,
        parent_id,
        bios_id,
        categories,
        serials,
        game_xml.version,
        custom,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while creating game with name '{}'", game_xml.name))
    .last_insert_rowid()
}

#[allow(clippy::too_many_arguments)]
pub async fn update_game_from_xml(
    connection: &mut SqliteConnection,
    id: i64,
    game_xml: &GameXml,
    regions: &str,
    system_id: i64,
    parent_id: Option<i64>,
    bios_id: Option<i64>,
    custom: bool,
) {
    let categories = join_categories(&game_xml.categories);
    let serials = game_xml.serials.join("|");
    sqlx::query!(
        "
        UPDATE games
        SET name = ?, description = ?, comment = ?, device = ?, bios = ?, regions = ?, system_id = ?, parent_id = ?, bios_id = ?, categories = ?, serials = ?, version = ?, custom = ?
        WHERE id = ?
        ",
        game_xml.name,
        game_xml.description,
        game_xml.comment,
        game_xml.isdevice,
        game_xml.isbios,
        regions,
        system_id,
        parent_id,
        bios_id,
        categories,
        serials,
        game_xml.version,
        custom,
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while updating game with id {}", id));
}

pub async fn update_games_completion_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) {
    sqlx::query!(
        "
        UPDATE games
        SET completion = CASE
            WHEN NOT EXISTS (
                SELECT 1
                FROM roms
                WHERE roms.game_id = games.id
                AND roms.romfile_id IS NULL
            ) THEN 2
            WHEN NOT EXISTS (
                SELECT 1
                FROM roms
                WHERE roms.game_id = games.id
                AND roms.romfile_id IS NOT NULL
            ) THEN 0
            ELSE 1
        END
        WHERE system_id = ?
        AND jbfolder = false
        ",
        system_id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while marking games as complete"));
}

pub async fn update_split_games_completion_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) {
    sqlx::query!(
        "
        UPDATE games
        SET completion = CASE
            WHEN NOT EXISTS (
                SELECT 1
                FROM roms
                WHERE roms.game_id = games.id
                AND roms.romfile_id IS NULL
                AND roms.parent_id IS NULL
            ) THEN 2
            WHEN NOT EXISTS (
                SELECT 1
                FROM roms
                WHERE roms.game_id = games.id
                AND roms.romfile_id IS NOT NULL
                AND roms.parent_id IS NULL
            ) THEN 0
            ELSE 1
        END
        WHERE system_id = ?
        ",
        system_id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while marking games as complete"));
}

pub async fn update_non_merged_games_completion_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) {
    sqlx::query!(
        "
        UPDATE games
        SET completion = CASE
            WHEN NOT EXISTS (
                SELECT 1
                FROM roms AS r1
                WHERE r1.game_id = games.id
                AND r1.romfile_id IS NULL
                AND (
                    r1.parent_id IS NULL
                    OR EXISTS (
                        SELECT 1
                        FROM roms AS r2
                        JOIN games AS g ON g.id = r2.game_id
                        WHERE r2.id = r1.parent_id
                        AND g.bios = false
                    )
                )
            ) THEN 2
            WHEN NOT EXISTS (
                SELECT 1
                FROM roms AS r1
                WHERE r1.game_id = games.id
                AND r1.romfile_id IS NOT NULL
                AND (
                    r1.parent_id IS NULL
                    OR EXISTS (
                        SELECT 1
                        FROM roms AS r2
                        JOIN games AS g ON g.id = r2.game_id
                        WHERE r2.id = r1.parent_id
                        AND g.bios = false
                    )
                )
            ) THEN 0
            ELSE 1
        END
        WHERE system_id = ?
        ",
        system_id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while marking games as complete"));
}

pub async fn update_jbfolder_games_completion_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) {
    sqlx::query!(
        "
        UPDATE games
        SET completion = CASE
            -- the disc whole, as its ISO
            WHEN EXISTS (
                SELECT 1
                FROM roms
                WHERE roms.game_id = games.id
                AND roms.romfile_id IS NOT NULL
                AND roms.parent_id IS NULL
            ) THEN 2
            WHEN NOT EXISTS (
                SELECT 1
                FROM roms
                WHERE roms.game_id = games.id
                AND roms.romfile_id IS NULL
                AND roms.parent_id IS NOT NULL
                AND roms.name NOT LIKE 'PS3_CONTENT/%'
                AND roms.name NOT LIKE 'PS3_EXTRA/%'
                AND roms.name NOT LIKE 'PS3_UPDATE/%'
            ) THEN 2
            WHEN NOT EXISTS (
                SELECT 1
                FROM roms
                WHERE roms.game_id = games.id
                AND roms.romfile_id IS NOT NULL
            ) THEN 0
            ELSE 1
        END
        WHERE system_id = ?
        AND jbfolder = true
        ",
        system_id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while marking game as complete"));
}

/// The ids of a system's games listing more than one CDN TMD (`tmd.<version>`):
/// a NUS title whose DAT entry spans several versions.
pub async fn find_multi_version_nus_game_ids_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> Vec<i64> {
    sqlx::query_scalar!(
        "
        SELECT games.id
        FROM games
        JOIN roms ON roms.game_id = games.id
        WHERE games.system_id = ?
        AND roms.name LIKE 'tmd.%'
        GROUP BY games.id
        HAVING COUNT(*) > 1
        ",
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding NUS games with system id {}", system_id))
}

pub async fn update_game_completion(
    connection: &mut SqliteConnection,
    id: i64,
    completion: Completion,
) {
    let completion = completion as i64;
    sqlx::query!(
        "
        UPDATE games
        SET completion = ?
        WHERE id = ?
        ",
        completion,
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while updating completion of game with id {}", id));
}

pub trait GameOperations {
    async fn update_sorting(&self, connection: &mut SqliteConnection, sorting: Sorting) -> bool;
}

impl GameOperations for Game {
    async fn update_sorting(&self, connection: &mut SqliteConnection, sorting: Sorting) -> bool {
        let sorting = sorting as i64;
        sqlx::query!(
            "
            UPDATE games
            SET sorting = ?
            WHERE id = ?
            AND sorting != ?
            ",
            sorting,
            self.id,
            sorting,
        )
        .execute(connection)
        .await
        .unwrap_or_else(|_| panic!("Error while updating game sorting for id {}", self.id))
        .rows_affected()
            > 0
    }
}

pub async fn update_game_jbfolder(connection: &mut SqliteConnection, id: i64, jbfolder: bool) {
    sqlx::query!(
        "
        UPDATE games
        SET jbfolder = ?
        WHERE id = ?
        ",
        jbfolder,
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while updating game with id {}", id));
}

/// Keep a game's IRD as imported, replacing any it had.
pub async fn create_or_replace_ird(connection: &mut SqliteConnection, game_id: i64, data: &[u8]) {
    sqlx::query!(
        "
        INSERT INTO irds (game_id, data)
        VALUES (?, ?)
        ON CONFLICT (game_id) DO UPDATE SET data = excluded.data
        ",
        game_id,
        data,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while storing the IRD of game with id {}", game_id));
}

pub async fn find_ird_by_game_id(
    connection: &mut SqliteConnection,
    game_id: i64,
) -> Option<Vec<u8>> {
    sqlx::query_scalar!(
        "
        SELECT data
        FROM irds
        WHERE game_id = ?
        ",
        game_id,
    )
    .fetch_optional(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding the IRD of game with id {}", game_id))
}

pub async fn delete_ird_by_game_id(connection: &mut SqliteConnection, game_id: i64) {
    sqlx::query!(
        "
        DELETE FROM irds
        WHERE game_id = ?
        ",
        game_id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while deleting the IRD of game with id {}", game_id));
}

/// The ROMs named `name` within JB folders, with no file yet, of this size and
/// MD5, in `system_id` when given: a PS3 system update every disc built on that
/// firmware lists.
pub async fn find_child_roms_without_romfile_by_name_and_size_and_md5(
    connection: &mut SqliteConnection,
    name: &str,
    size: u64,
    md5: &str,
    system_id: Option<i64>,
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let md5 = md5.to_lowercase();
    sqlx::query_as!(
        Rom,
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.parent_id IS NOT NULL
        AND r.name = ?
        AND r.size = ?
        AND r.md5 = ?
        AND (? IS NULL OR g.system_id = ?)
        ORDER BY g.name
        ",
        name,
        size,
        md5,
        system_id,
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding roms named {} with MD5 {}", name, md5))
}

/// The file a ROM named `name` within a JB folder, of this size and MD5, is
/// in already, if any, in `system_id` when given: a file is kept in its
/// system's directory, which another system's games must not reach into.
pub async fn find_child_romfile_id_by_name_and_size_and_md5(
    connection: &mut SqliteConnection,
    name: &str,
    size: i64,
    md5: &str,
    system_id: Option<i64>,
) -> Option<i64> {
    let md5 = md5.to_lowercase();
    sqlx::query_scalar!(
        "
        SELECT r.romfile_id AS \"romfile_id!\"
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NOT NULL
        AND r.parent_id IS NOT NULL
        AND r.name = ?
        AND r.size = ?
        AND r.md5 = ?
        AND (? IS NULL OR g.system_id = ?)
        LIMIT 1
        ",
        name,
        size,
        md5,
        system_id,
        system_id,
    )
    .fetch_optional(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding the romfile of {} with MD5 {}",
            name, md5
        )
    })
}

pub async fn update_game_playlist(
    connection: &mut SqliteConnection,
    id: i64,
    playlist_id: Option<i64>,
) {
    sqlx::query!(
        "
        UPDATE games
        SET playlist_id = ?
        WHERE id = ?
        ",
        playlist_id,
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while updating game with id {}", id));
}

pub async fn count_games(connection: &mut SqliteConnection) -> i64 {
    sqlx::query!(
        "
        SELECT COUNT(id) AS 'count!'
        FROM games
        ",
    )
    .fetch_one(connection)
    .await
    .expect("Error while counting games")
    .count
}

pub async fn find_games_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> Vec<Game> {
    sqlx::query_as!(
        Game,
        "
        SELECT *
        FROM games
        WHERE system_id = ?
        ORDER BY name
        ",
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding games with system id {}", system_id))
}

pub async fn find_wanted_games_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> Vec<Game> {
    sqlx::query_as!(
        Game,
        "
        SELECT *
        FROM games
        WHERE system_id = ?
        AND sorting != 2
        ORDER BY name
        ",
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding games with system id {}", system_id))
}

#[cfg(test)]
#[cfg(test)]
pub async fn find_games(connection: &mut SqliteConnection) -> Vec<Game> {
    sqlx::query_as!(
        Game,
        "
        SELECT *
        FROM games
        ORDER BY name
        ",
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding games")
}

/// As [`find_games_by_system_id`], for one slice of a large system.
#[cfg(feature = "server")]
pub async fn find_games_by_system_id_paged(
    connection: &mut SqliteConnection,
    system_id: i64,
    offset: i64,
    limit: i64,
) -> Vec<Game> {
    sqlx::query_as!(
        Game,
        "
        SELECT *
        FROM games
        WHERE system_id = ?
        ORDER BY name
        LIMIT ? OFFSET ?
        ",
        system_id,
        limit,
        offset,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding games with system id {}", system_id))
}

pub async fn find_games_by_ids(connection: &mut SqliteConnection, ids: &[i64]) -> Vec<Game> {
    if ids.is_empty() {
        return vec![];
    }
    let sql = format!(
        "
        SELECT *
        FROM games
        WHERE id IN ({})
        ORDER BY name
        ",
        ids.iter().join(",")
    );
    sqlx::query_as::<_, Game>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .expect("Error while finding games")
}

pub async fn find_parent_games_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> Vec<Game> {
    sqlx::query_as!(
        Game,
        "
        SELECT *
        FROM games
        WHERE system_id = ?
        AND parent_id IS NULL
        ORDER BY name
        ",
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding parent games with system id {}",
            system_id
        )
    })
}

pub async fn find_clone_games_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> Vec<Game> {
    sqlx::query_as!(
        Game,
        "
        SELECT *
        FROM games
        WHERE system_id = ?
        AND parent_id IS NOT NULL
        ORDER BY name
        ",
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding parent games with system id {}",
            system_id
        )
    })
}

pub async fn find_game_by_id(connection: &mut SqliteConnection, id: i64) -> Game {
    sqlx::query_as!(
        Game,
        "
        SELECT *
        FROM games
        WHERE id = ?
        ",
        id,
    )
    .fetch_one(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding game with id {}", id))
}

/// The game `id`, or none when there is no such game: an ID a client gave.
#[cfg(feature = "mcp")]
pub async fn find_game_by_id_opt(
    connection: &mut SqliteConnection,
    id: i64,
) -> Result<Option<Game>, sqlx::Error> {
    sqlx::query_as!(
        Game,
        "
        SELECT *
        FROM games
        WHERE id = ?
        ",
        id,
    )
    .fetch_optional(connection)
    .await
}

pub async fn find_game_by_name_and_bios_and_system_id(
    connection: &mut SqliteConnection,
    name: &str,
    bios: bool,
    system_id: i64,
) -> Option<Game> {
    sqlx::query_as!(
        Game,
        "
        SELECT *
        FROM games
        WHERE name = ?
        AND bios = ?
        AND system_id = ?
        ",
        name,
        bios,
        system_id,
    )
    .fetch_optional(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding games with name {} and system id {}",
            name, system_id
        )
    })
}

pub async fn find_partial_games_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> Vec<Game> {
    sqlx::query_as!(
        Game,
        "
        SELECT *
        FROM games
        WHERE system_id = ?
        AND completion = 1
        ORDER BY name
        ",
        system_id,
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding incomplete games")
}

pub async fn find_full_games_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> Vec<Game> {
    sqlx::query_as!(
        Game,
        "
        SELECT *
        FROM games
        WHERE system_id = ?
        AND completion = 2
        ORDER BY name
        ",
        system_id,
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding complete games")
}

pub async fn find_games_by_name_and_system_id(
    connection: &mut SqliteConnection,
    name: &str,
    system_id: i64,
) -> Vec<Game> {
    sqlx::query_as!(
        Game,
        "
        SELECT *
        FROM games
        WHERE name LIKE ?
        AND system_id = ?
        ORDER BY name
        ",
        name,
        system_id,
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding games")
}

pub async fn find_full_games_by_name_and_system_id(
    connection: &mut SqliteConnection,
    name: &str,
    system_id: i64,
) -> Vec<Game> {
    sqlx::query_as!(
        Game,
        "
        SELECT *
        FROM games
        WHERE name LIKE ?
        AND system_id = ?
        AND completion = 2
        ORDER BY name
        ",
        name,
        system_id,
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding complete games")
}

pub async fn find_full_game_by_exact_name_and_system_id(
    connection: &mut SqliteConnection,
    name: &str,
    system_id: i64,
) -> Option<Game> {
    sqlx::query_as!(
        Game,
        "
        SELECT *
        FROM games
        WHERE name = ?
        AND system_id = ?
        AND completion = 2
        ",
        name,
        system_id,
    )
    .fetch_optional(connection)
    .await
    .expect("Error while finding complete game")
}

pub async fn count_incomplete_games_by_name_and_system_id(
    connection: &mut SqliteConnection,
    name: &str,
    system_id: i64,
) -> i64 {
    sqlx::query!(
        "
        SELECT COUNT(id) AS 'count!'
        FROM games
        WHERE name LIKE ?
        AND system_id = ?
        AND completion != 2
        ",
        name,
        system_id,
    )
    .fetch_one(connection)
    .await
    .expect("Error while counting incomplete games")
    .count
}

pub async fn count_incomplete_games_by_exact_name_and_system_id(
    connection: &mut SqliteConnection,
    name: &str,
    system_id: i64,
) -> i64 {
    sqlx::query!(
        "
        SELECT COUNT(id) AS 'count!'
        FROM games
        WHERE name = ?
        AND system_id = ?
        AND completion != 2
        ",
        name,
        system_id,
    )
    .fetch_one(connection)
    .await
    .expect("Error while counting incomplete games")
    .count
}

pub async fn find_first_game_by_playlist_id(
    connection: &mut SqliteConnection,
    playlist_id: i64,
) -> Game {
    sqlx::query_as!(
        Game,
        "
        SELECT *
        FROM games
        WHERE playlist_id = ?
        ORDER BY name
        LIMIT 1
        ",
        playlist_id,
    )
    .fetch_one(connection)
    .await
    .expect("Error while finding first game by playlist id")
}

pub async fn delete_game_by_name_and_system_id(
    connection: &mut SqliteConnection,
    name: &str,
    system_id: i64,
) {
    sqlx::query!(
        "
        DELETE FROM games
        WHERE name = ?
        AND system_id = ?
        ",
        name,
        system_id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while deleting game with name {} and system_id {}",
            name, system_id
        )
    });
}

/// Unlink the custom games that hang off a game, and their merged ROMs, so
/// that deleting it does not cascade to them.
pub async fn detach_custom_children(connection: &mut SqliteConnection, game_id: i64) {
    sqlx::query!(
        "
        UPDATE roms
        SET parent_id = NULL
        WHERE parent_id IN (SELECT id FROM roms WHERE game_id = ?)
        AND game_id IN (SELECT id FROM games WHERE custom = true)
        ",
        game_id,
    )
    .execute(&mut *connection)
    .await
    .unwrap_or_else(|_| panic!("Error while detaching custom roms from game {}", game_id));
    sqlx::query!(
        "
        UPDATE games
        SET parent_id = CASE WHEN parent_id = ?1 THEN NULL ELSE parent_id END,
            bios_id = CASE WHEN bios_id = ?1 THEN NULL ELSE bios_id END
        WHERE custom = true
        AND (parent_id = ?1 OR bios_id = ?1)
        ",
        game_id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while detaching custom games from game {}", game_id));
}

pub async fn create_rom(
    connection: &mut SqliteConnection,
    name: &str,
    size: i64,
    md5: &str,
    game_id: i64,
    parent_id: Option<i64>,
    original: bool,
) -> i64 {
    sqlx::query!(
        "
        INSERT INTO roms (name, size, md5, game_id, parent_id, original)
        VALUES (?, ?, ?, ?, ?, ?)
        ",
        name,
        size,
        md5,
        game_id,
        parent_id,
        original
    )
    .execute(connection)
    .await
    .expect("Error while creating rom")
    .last_insert_rowid()
}

pub async fn create_rom_from_xml(
    connection: &mut SqliteConnection,
    rom_xml: &RomXml,
    bios: bool,
    disk: bool,
    game_id: i64,
    parent_id: Option<i64>,
    original: bool,
) -> i64 {
    let crc = rom_xml.crc.as_ref().map(|crc| crc.to_lowercase());
    let md5 = rom_xml.md5.as_ref().map(|md5| md5.to_lowercase());
    let sha1 = rom_xml.sha1.as_ref().map(|sha1| sha1.to_lowercase());
    sqlx::query!(
        "
        INSERT INTO roms (name, bios, disk, size, crc, md5, sha1, rom_status, game_id, parent_id, original)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
        ",
        rom_xml.name,
        bios,
        disk,
        rom_xml.size,
        crc,
        md5,
        sha1,
        rom_xml.status,
        game_id,
        parent_id,
        original,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while creating rom with name {}", rom_xml.name))
    .last_insert_rowid()
}

#[allow(clippy::too_many_arguments)]
pub async fn update_rom(
    connection: &mut SqliteConnection,
    id: i64,
    name: &str,
    size: i64,
    md5: &str,
    game_id: i64,
    parent_id: Option<i64>,
    original: bool,
) {
    sqlx::query!(
        "
        UPDATE roms
        SET name = ?, size = ?, md5 = ?, game_id = ?, parent_id = ?, original = ?
        WHERE id = ?
        ",
        name,
        size,
        md5,
        game_id,
        parent_id,
        original,
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while updating rom with id {}", id));
}

#[allow(clippy::too_many_arguments)]
pub async fn update_rom_from_xml(
    connection: &mut SqliteConnection,
    id: i64,
    rom_xml: &RomXml,
    bios: bool,
    disk: bool,
    game_id: i64,
    parent_id: Option<i64>,
    original: bool,
) {
    let crc = rom_xml.crc.as_ref().map(|crc| crc.to_lowercase());
    let md5 = rom_xml.md5.as_ref().map(|md5| md5.to_lowercase());
    let sha1 = rom_xml.sha1.as_ref().map(|sha1| sha1.to_lowercase());
    sqlx::query!(
        "
        UPDATE roms
        SET name = ?, bios = ?, disk = ?, size = ?, crc = ?, md5 = ?, sha1 = ?, rom_status = ?, game_id = ?, parent_id = ?, original = ?
        WHERE id = ?
        ",
        rom_xml.name,
        bios,
        disk,
        rom_xml.size,
        crc,
        md5,
        sha1,
        rom_xml.status,
        game_id,
        parent_id,
        original,
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while updating rom with id {}", id));
}

pub async fn update_rom_romfile(
    connection: &mut SqliteConnection,
    id: i64,
    romfile_id: Option<i64>,
) {
    sqlx::query!(
        "
        UPDATE roms
        SET romfile_id = ?
        WHERE id = ?
        ",
        romfile_id,
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while updating rom with id {}", id));
}

pub async fn find_rom_by_id(connection: &mut SqliteConnection, id: i64) -> Rom {
    sqlx::query_as!(
        Rom,
        "
        SELECT *
        FROM roms
        WHERE id = ?
        ",
        id,
    )
    .fetch_one(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding rom with id {}", id))
}

/// The same lookup as `find_rom_by_id`, but `None` instead of a panic when the
/// row is missing, for validating ids that come from untrusted input.
pub async fn find_rom_by_id_opt(connection: &mut SqliteConnection, id: i64) -> Option<Rom> {
    sqlx::query_as!(
        Rom,
        "
        SELECT *
        FROM roms
        WHERE id = ?
        ",
        id,
    )
    .fetch_optional(connection)
    .await
    .ok()
    .flatten()
}

pub async fn count_roms(connection: &mut SqliteConnection) -> i64 {
    sqlx::query!(
        "
        SELECT COUNT(id) AS 'count!'
        FROM roms
        ",
    )
    .fetch_one(connection)
    .await
    .expect("Error while counting roms")
    .count
}

pub async fn find_roms_by_game_id_no_parents(
    connection: &mut SqliteConnection,
    game_id: i64,
) -> Vec<Rom> {
    sqlx::query_as!(
        Rom,
        "
        SELECT *
        FROM roms
        WHERE game_id = ?
        AND parent_id IS NULL
        ORDER BY name
        ",
        game_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding roms with game id {}", game_id))
}

pub async fn find_roms_by_game_id_parents_no_parent_bioses(
    connection: &mut SqliteConnection,
    game_id: i64,
) -> Vec<Rom> {
    sqlx::query_as!(
        Rom,
        "
        SELECT *
        FROM roms
        WHERE game_id = ?
        AND (
            parent_id IS NULL
            OR (
                parent_id IS NOT NULL
                AND bios = false
            )
        )
        ORDER BY name
        ",
        game_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding roms with game id {}", game_id))
}

pub async fn find_roms_by_game_id_parents(
    connection: &mut SqliteConnection,
    game_id: i64,
) -> Vec<Rom> {
    sqlx::query_as!(
        Rom,
        "
        SELECT *
        FROM roms
        WHERE game_id = ?
        ORDER BY name
        ",
        game_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding roms with game id {}", game_id))
}

pub async fn find_roms_by_game_id_parents_only(
    connection: &mut SqliteConnection,
    game_id: i64,
) -> Vec<Rom> {
    sqlx::query_as!(
        Rom,
        "
        SELECT *
        FROM roms
        WHERE game_id = ?
        AND parent_id IS NOT NULL
        ORDER BY name
        ",
        game_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding roms with game id {}", game_id))
}

pub async fn find_roms_by_game_id_parent_bioses_only(
    connection: &mut SqliteConnection,
    game_id: i64,
) -> Vec<Rom> {
    sqlx::query_as!(
        Rom,
        "
        SELECT *
        FROM roms
        WHERE game_id = ?
        AND parent_id IS NOT NULL
        AND bios = true
        ORDER BY name
        ",
        game_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding roms with game id {}", game_id))
}

pub async fn find_roms_by_parent_id(connection: &mut SqliteConnection, parent_id: i64) -> Vec<Rom> {
    sqlx::query_as!(
        Rom,
        "
        SELECT *
        FROM roms
        WHERE parent_id = ?
        ORDER BY name
        ",
        parent_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding roms with parent id {}", parent_id))
}

pub async fn find_roms_without_romfile_by_game_ids(
    connection: &mut SqliteConnection,
    game_ids: &[i64],
) -> Vec<Rom> {
    let sql = format!(
        "
        SELECT *
        FROM roms
        WHERE romfile_id IS NULL
        AND parent_id IS NULL
        AND game_id IN ({})
        ORDER BY name
        ",
        game_ids.iter().join(", ")
    );
    sqlx::query_as::<_, Rom>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .expect("Error while finding roms with romfile")
}

#[cfg(test)]
pub async fn find_roms_with_romfile_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> Vec<Rom> {
    sqlx::query_as!(
        Rom,
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NOT NULL
        AND g.system_id = ?
        ORDER BY r.name
        ",
        system_id,
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding roms with romfile")
}

#[cfg(test)]
pub async fn find_roms(connection: &mut SqliteConnection) -> Vec<Rom> {
    sqlx::query_as!(
        Rom,
        "
        SELECT *
        FROM roms
        ORDER BY name
        ",
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding roms")
}

pub async fn find_roms_by_romfile_id(
    connection: &mut SqliteConnection,
    romfile_id: i64,
) -> Vec<Rom> {
    sqlx::query_as!(
        Rom,
        "
        SELECT *
        FROM roms
        WHERE romfile_id = ?
        ORDER BY name
        ",
        romfile_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding roms with romfile id {}", romfile_id))
}

pub async fn find_roms_with_romfile_by_game_id(
    connection: &mut SqliteConnection,
    game_id: i64,
) -> Vec<Rom> {
    sqlx::query_as!(
        Rom,
        "
        SELECT *
        FROM roms
        WHERE romfile_id IS NOT NULL
        AND game_id = ?
        ORDER BY name
        ",
        game_id,
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding roms with romfile")
}

pub async fn find_roms_with_romfile_by_game_ids(
    connection: &mut SqliteConnection,
    game_ids: &[i64],
) -> Vec<Rom> {
    let sql = format!(
        "
    SELECT *
    FROM roms
    WHERE romfile_id IS NOT NULL
    AND game_id IN ({})
    ORDER BY name
    ",
        game_ids.iter().join(",")
    );
    sqlx::query_as::<_, Rom>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .expect("Error while finding roms with romfile")
}

pub async fn find_original_roms_with_romfile_by_game_ids(
    connection: &mut SqliteConnection,
    game_ids: &[i64],
) -> Vec<Rom> {
    let sql = format!(
        "
    SELECT *
    FROM roms
    WHERE romfile_id IS NOT NULL
    AND game_id IN ({})
    AND original = true
    ORDER BY name
    ",
        game_ids.iter().join(",")
    );
    sqlx::query_as::<_, Rom>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .expect("Error while finding roms with romfile")
}

pub async fn find_roms_with_romfile_by_size_and_md5_and_system_id(
    connection: &mut SqliteConnection,
    size: i64,
    md5: &str,
    system_id: i64,
) -> Vec<Rom> {
    sqlx::query_as!(
        Rom,
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NOT NULL
        AND r.size = ?
        AND r.md5 = ?
        AND g.system_id = ?
        ORDER BY r.name
        ",
        size,
        md5,
        system_id
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding roms with romfile")
}

pub async fn find_roms_without_romfile_by_size_and_md5(
    connection: &mut SqliteConnection,
    size: u64,
    md5: &str,
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let md5 = md5.to_lowercase();
    sqlx::query_as!(
        Rom,
        "
        SELECT *
        FROM roms
        WHERE romfile_id IS NULL
        AND size = ?
        AND md5 = ?
        AND parent_id IS NULL
        ORDER BY name
        ",
        size,
        md5,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding roms with size {} and MD5 {}",
            size, md5
        )
    })
}

pub async fn find_roms_without_romfile_by_size_and_md5_and_system_id(
    connection: &mut SqliteConnection,
    size: u64,
    md5: &str,
    system_id: i64,
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let md5 = md5.to_lowercase();
    sqlx::query_as!(
        Rom,
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.size = ?
        AND r.md5 = ?
        AND r.parent_id IS NULL
        AND g.system_id = ?
        ORDER BY r.name
        ",
        size,
        md5,
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding roms with size {} and MD5 {} and system id {}",
            size, md5, system_id
        )
    })
}

pub async fn find_roms_without_romfile_by_size_and_md5_and_game_names(
    connection: &mut SqliteConnection,
    size: u64,
    md5: &str,
    game_names: &[&str],
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let md5 = md5.to_lowercase();
    let sql = format!(
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.size = {}
        AND r.md5 = '{}'
        AND r.parent_id IS NULL
        AND g.name IN ({})
        ORDER BY r.name
        ",
        size,
        md5,
        game_names
            .iter()
            .map(|game_name| format!("'{}'", game_name.replace('\'', "''")))
            .join(","),
    );
    sqlx::query_as::<_, Rom>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .unwrap_or_else(|_| {
            panic!(
                "Error while finding roms with size {} and MD5 {} and game names {:?}",
                size, md5, game_names
            )
        })
}

pub async fn find_roms_without_romfile_by_size_and_md5_and_game_names_and_system_id(
    connection: &mut SqliteConnection,
    size: u64,
    md5: &str,
    game_names: &[&str],
    system_id: i64,
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let md5 = md5.to_lowercase();
    let sql = format!(
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.size = {}
        AND r.md5 = '{}'
        AND r.parent_id IS NULL
        AND g.name IN ({})
        AND g.system_id = {}
        ORDER BY r.name
        ",
        size,
        md5,
        game_names
            .iter()
            .map(|game_name| format!("'{}'", game_name.replace('\'', "''")))
            .join(","),
        system_id,
    );
    sqlx::query_as::<_, Rom>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .unwrap_or_else(|_| {
            panic!(
            "Error while finding roms with size {} and MD5 {} and game names {:?} and system id {}",
            size, md5, game_names, system_id
        )
        })
}

pub async fn find_roms_without_romfile_by_name_and_size_and_md5_and_game_names(
    connection: &mut SqliteConnection,
    name: &str,
    size: u64,
    md5: &str,
    game_names: &[&str],
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let md5 = md5.to_lowercase();
    let sql = format!(
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.name = '{}'
        AND r.size = {}
        AND r.md5 = '{}'
        AND r.parent_id IS NULL
        AND g.name IN ({})
        ORDER BY r.name
        ",
        name.replace('\'', "''"),
        size,
        md5,
        game_names
            .iter()
            .map(|game_name| format!("'{}'", game_name.replace('\'', "''")))
            .join(","),
    );
    sqlx::query_as::<_, Rom>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .unwrap_or_else(|_| {
            panic!(
                "Error while finding roms with name {} and size {} and MD5 {} and game names {:?}",
                name, size, md5, game_names
            )
        })
}

pub async fn find_roms_without_romfile_by_name_and_size_and_md5_and_game_names_and_system_id(
    connection: &mut SqliteConnection,
    name: &str,
    size: u64,
    md5: &str,
    game_names: &[&str],
    system_id: i64,
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let md5 = md5.to_lowercase();
    let sql = format!(
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.name = '{}'
        AND r.size = {}
        AND r.md5 = '{}'
        AND r.parent_id IS NULL
        AND g.name IN ({})
        AND g.system_id = {}
        ORDER BY r.name
        ",
        name.replace('\'', "''"),
        size,
        md5,
        game_names
            .iter()
            .map(|game_name| format!("'{}'", game_name.replace('\'', "''")))
            .join(","),
        system_id,
    );
    sqlx::query_as::<_, Rom>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .unwrap_or_else(|_| {
            panic!(
            "Error while finding roms with name {} and size {} and MD5 {} and game names {:?} and system id {}",
            name, size, md5, game_names, system_id
        )
        })
}

pub async fn count_roms_with_romfile_by_size_and_md5(
    connection: &mut SqliteConnection,
    size: u64,
    md5: &str,
) -> i64 {
    let size = i64::try_from(size).unwrap();
    let md5 = md5.to_lowercase();
    sqlx::query!(
        "
        SELECT COUNT(id) AS 'count!'
        FROM roms
        WHERE romfile_id IS NOT NULL
        AND size = ?
        AND md5 = ?
        ",
        size,
        md5,
    )
    .fetch_one(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding roms with size {} and MD5 {}",
            size, md5
        )
    })
    .count
}

pub async fn count_roms_with_romfile_by_size_and_md5_and_system_id(
    connection: &mut SqliteConnection,
    size: u64,
    md5: &str,
    system_id: i64,
) -> i64 {
    let size = i64::try_from(size).unwrap();
    let md5 = md5.to_lowercase();
    sqlx::query!(
        "
        SELECT COUNT(r.id) AS 'count!'
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NOT NULL
        AND r.size = ?
        AND r.md5 = ?
        AND g.system_id = ?
        ",
        size,
        md5,
        system_id,
    )
    .fetch_one(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding roms with size {} and MD5 {} and system id {}",
            size, md5, system_id
        )
    })
    .count
}

pub async fn find_roms_with_romfile_by_size_and_sha1_and_system_id(
    connection: &mut SqliteConnection,
    size: i64,
    sha1: &str,
    system_id: i64,
) -> Vec<Rom> {
    sqlx::query_as!(
        Rom,
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NOT NULL
        AND r.size = ?
        AND r.sha1 = ?
        AND g.system_id = ?
        ORDER BY r.name
        ",
        size,
        sha1,
        system_id
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding roms with romfile")
}

/// The ROMs of any system with this SHA-1 whose file is in the collection:
/// an alloy's inputs, named by their SHA-1 alone.
pub async fn find_roms_with_romfile_by_sha1(
    connection: &mut SqliteConnection,
    sha1: &str,
) -> Vec<Rom> {
    sqlx::query_as!(
        Rom,
        "
        SELECT *
        FROM roms
        WHERE romfile_id IS NOT NULL
        AND sha1 = ?
        ORDER BY name
        ",
        sha1,
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding roms with romfile")
}

pub async fn find_roms_without_romfile_by_size_and_sha1(
    connection: &mut SqliteConnection,
    size: u64,
    sha1: &str,
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let sha1 = sha1.to_lowercase();
    sqlx::query_as!(
        Rom,
        "
        SELECT *
        FROM roms
        WHERE romfile_id IS NULL
        AND size = ?
        AND sha1 = ?
        AND parent_id IS NULL
        ORDER BY name
        ",
        size,
        sha1,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding roms with size {} and SHA1 {}",
            size, sha1
        )
    })
}

pub async fn find_roms_without_romfile_by_size_and_sha1_and_system_id(
    connection: &mut SqliteConnection,
    size: u64,
    sha1: &str,
    system_id: i64,
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let sha1 = sha1.to_lowercase();
    sqlx::query_as!(
        Rom,
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.size = ?
        AND r.sha1 = ?
        AND r.parent_id IS NULL
        AND g.system_id = ?
        ORDER BY r.name
        ",
        size,
        sha1,
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding roms with size {} and SHA1 {} and system id {}",
            size, sha1, system_id
        )
    })
}

pub async fn find_roms_without_romfile_by_size_and_sha1_and_game_names(
    connection: &mut SqliteConnection,
    size: u64,
    sha1: &str,
    game_names: &[&str],
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let sha1 = sha1.to_lowercase();
    let sql = format!(
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.size = {}
        AND r.sha1 = '{}'
        AND r.parent_id IS NULL
        AND g.name IN ({})
        ORDER BY r.name
        ",
        size,
        sha1,
        game_names
            .iter()
            .map(|game_name| format!("'{}'", game_name.replace('\'', "''")))
            .join(","),
    );
    sqlx::query_as::<_, Rom>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .unwrap_or_else(|_| {
            panic!(
                "Error while finding roms with size {} and SHA1 {} and game names {:?}",
                size, sha1, game_names
            )
        })
}

pub async fn find_roms_without_romfile_by_size_and_sha1_and_game_names_and_system_id(
    connection: &mut SqliteConnection,
    size: u64,
    sha1: &str,
    game_names: &[&str],
    system_id: i64,
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let sha1 = sha1.to_lowercase();
    let sql = format!(
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.size = {}
        AND r.sha1 = '{}'
        AND r.parent_id IS NULL
        AND g.name IN ({})
        AND g.system_id = {}
        ORDER BY r.name
        ",
        size,
        sha1,
        game_names
            .iter()
            .map(|game_name| format!("'{}'", game_name.replace('\'', "''")))
            .join(","),
        system_id,
    );
    sqlx::query_as::<_, Rom>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .unwrap_or_else(|_| {
            panic!(
            "Error while finding roms with size {} and SHA1 {} and game names {:?} and system id {}",
            size, sha1, game_names, system_id
        )
    })
}

pub async fn find_roms_without_romfile_by_name_and_size_and_sha1_and_game_names(
    connection: &mut SqliteConnection,
    name: &str,
    size: u64,
    sha1: &str,
    game_names: &[&str],
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let sha1 = sha1.to_lowercase();
    let sql = format!(
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.name = '{}'
        AND r.size = {}
        AND r.sha1 = '{}'
        AND r.parent_id IS NULL
        AND g.name IN ({})
        ORDER BY r.name
        ",
        name.replace('\'', "''"),
        size,
        sha1,
        game_names
            .iter()
            .map(|game_name| format!("'{}'", game_name.replace('\'', "''")))
            .join(","),
    );
    sqlx::query_as::<_, Rom>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .unwrap_or_else(|_| {
            panic!(
                "Error while finding roms with name {} and size {} and SHA1 {} and game names {:?}",
                name, size, sha1, game_names
            )
        })
}

pub async fn find_roms_without_romfile_by_name_and_size_and_sha1_and_game_names_and_system_id(
    connection: &mut SqliteConnection,
    name: &str,
    size: u64,
    sha1: &str,
    game_names: &[&str],
    system_id: i64,
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let sha1 = sha1.to_lowercase();
    let sql = format!(
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.name = '{}'
        AND r.size = {}
        AND r.sha1 = '{}'
        AND r.parent_id IS NULL
        AND g.name IN ({})
        AND g.system_id = {}
        ORDER BY r.name
        ",
        name.replace('\'', "''"),
        size,
        sha1,
        game_names
            .iter()
            .map(|game_name| format!("'{}'", game_name.replace('\'', "''")))
            .join(","),
        system_id,
    );
    sqlx::query_as::<_, Rom>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .unwrap_or_else(|_| {
            panic!(
            "Error while finding roms with name {} and size {} and SHA1 {} and game names {:?} and system id {}",
            name, size, sha1, game_names, system_id
        )
        })
}

pub async fn count_roms_with_romfile_by_size_and_sha1(
    connection: &mut SqliteConnection,
    size: u64,
    sha1: &str,
) -> i64 {
    let size = i64::try_from(size).unwrap();
    let sha1 = sha1.to_lowercase();
    sqlx::query!(
        "
        SELECT COUNT(id) AS 'count!'
        FROM roms
        WHERE romfile_id IS NOT NULL
        AND size = ?
        AND sha1 = ?
        ORDER BY name
        ",
        size,
        sha1,
    )
    .fetch_one(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding roms with size {} and SHA1 {}",
            size, sha1
        )
    })
    .count
}

pub async fn count_roms_with_romfile_by_size_and_sha1_and_system_id(
    connection: &mut SqliteConnection,
    size: u64,
    sha1: &str,
    system_id: i64,
) -> i64 {
    let size = i64::try_from(size).unwrap();
    let sha1 = sha1.to_lowercase();
    sqlx::query!(
        "
        SELECT COUNT(r.id) AS 'count!'
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NOT NULL
        AND r.size = ?
        AND r.sha1 = ?
        AND g.system_id = ?
        ORDER BY r.name
        ",
        size,
        sha1,
        system_id,
    )
    .fetch_one(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding roms with size {} and SHA1 {} and system id {}",
            size, sha1, system_id
        )
    })
    .count
}

pub async fn find_roms_with_romfile_by_size_and_crc_and_system_id(
    connection: &mut SqliteConnection,
    size: i64,
    crc: &str,
    system_id: i64,
) -> Vec<Rom> {
    sqlx::query_as!(
        Rom,
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NOT NULL
        AND r.size = ?
        AND r.crc = ?
        AND g.system_id = ?
        ORDER BY r.name
        ",
        size,
        crc,
        system_id
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding roms with romfile")
}

pub async fn find_roms_without_romfile_by_size_and_crc(
    connection: &mut SqliteConnection,
    size: u64,
    crc: &str,
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let crc = crc.to_lowercase();
    sqlx::query_as!(
        Rom,
        "
        SELECT *
        FROM roms
        WHERE romfile_id IS NULL
        AND size = ?
        AND crc = ?
        AND parent_id IS NULL
        ORDER BY name
        ",
        size,
        crc,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding roms with size {} and CRC {}",
            size, crc
        )
    })
}

pub async fn find_roms_without_romfile_by_size_and_crc_and_system_id(
    connection: &mut SqliteConnection,
    size: u64,
    crc: &str,
    system_id: i64,
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let crc = crc.to_lowercase();
    sqlx::query_as!(
        Rom,
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.size = ?
        AND r.crc = ?
        AND r.parent_id IS NULL
        AND g.system_id = ?
        ORDER BY r.name
        ",
        size,
        crc,
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding roms with size {} and CRC {} and system id {}",
            size, crc, system_id
        )
    })
}

pub async fn find_roms_without_romfile_by_size_and_crc_and_game_names(
    connection: &mut SqliteConnection,
    size: u64,
    crc: &str,
    game_names: &[&str],
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let crc = crc.to_lowercase();
    let sql = format!(
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.size = {}
        AND r.crc = '{}'
        AND r.parent_id IS NULL
        AND g.name IN ({})
        ORDER BY r.name
        ",
        size,
        crc,
        game_names
            .iter()
            .map(|game_name| format!("'{}'", game_name.replace('\'', "''")))
            .join(","),
    );
    sqlx::query_as::<_, Rom>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .unwrap_or_else(|_| {
            panic!(
                "Error while finding roms with size {} and CRC {} and game names {:?}",
                size, crc, game_names
            )
        })
}

pub async fn find_roms_without_romfile_by_size_and_crc_and_game_names_and_system_id(
    connection: &mut SqliteConnection,
    size: u64,
    crc: &str,
    game_names: &[&str],
    system_id: i64,
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let crc = crc.to_lowercase();
    let sql = format!(
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.size = {}
        AND r.crc = '{}'
        AND r.parent_id IS NULL
        AND g.name IN ({})
        AND g.system_id = {}
        ORDER BY r.name
        ",
        size,
        crc,
        game_names
            .iter()
            .map(|game_name| format!("'{}'", game_name.replace('\'', "''")))
            .join(","),
        system_id,
    );
    sqlx::query_as::<_, Rom>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .unwrap_or_else(|_| {
            panic!(
            "Error while finding roms with size {} and CRC {} and game names {:?} and system id {}",
            size, crc, game_names, system_id
        )
        })
}

pub async fn find_roms_without_romfile_by_name_and_size_and_crc_and_game_names(
    connection: &mut SqliteConnection,
    name: &str,
    size: u64,
    crc: &str,
    game_names: &[&str],
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let crc = crc.to_lowercase();
    let sql = format!(
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.name = '{}'
        AND r.size = {}
        AND r.crc = '{}'
        AND r.parent_id IS NULL
        AND g.name IN ({})
        ORDER BY r.name
        ",
        name.replace('\'', "''"),
        size,
        crc,
        game_names
            .iter()
            .map(|game_name| format!("'{}'", game_name.replace('\'', "''")))
            .join(","),
    );
    sqlx::query_as::<_, Rom>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .unwrap_or_else(|_| {
            panic!(
                "Error while finding roms with name {} and size {} and CRC {} and game names {:?}",
                name, size, crc, game_names
            )
        })
}

pub async fn find_roms_without_romfile_by_name_and_size_and_crc_and_game_names_and_system_id(
    connection: &mut SqliteConnection,
    name: &str,
    size: u64,
    crc: &str,
    game_names: &[&str],
    system_id: i64,
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let crc = crc.to_lowercase();
    let sql = format!(
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.name = '{}'
        AND r.size = {}
        AND r.crc = '{}'
        AND r.parent_id IS NULL
        AND g.name IN ({})
        AND g.system_id = {}
        ORDER BY r.name
        ",
        name.replace('\'', "''"),
        size,
        crc,
        game_names
            .iter()
            .map(|game_name| format!("'{}'", game_name.replace('\'', "''")))
            .join(","),
        system_id,
    );
    sqlx::query_as::<_, Rom>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .unwrap_or_else(|_| {
            panic!(
            "Error while finding roms with name {} and size {} and CRC {} and game names {:?} and system id {}",
            name, size, crc, game_names, system_id
        )
        })
}

pub async fn count_roms_with_romfile_by_size_and_crc(
    connection: &mut SqliteConnection,
    size: u64,
    crc: &str,
) -> i64 {
    let size = i64::try_from(size).unwrap();
    let crc = crc.to_lowercase();
    sqlx::query!(
        "
        SELECT COUNT(id) AS 'count!'
        FROM roms
        WHERE romfile_id IS NOT NULL
        AND size = ?
        AND crc = ?
        ",
        size,
        crc,
    )
    .fetch_one(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding roms with size {} and CRC {}",
            size, crc
        )
    })
    .count
}

pub async fn count_roms_with_romfile_by_size_and_crc_and_system_id(
    connection: &mut SqliteConnection,
    size: u64,
    crc: &str,
    system_id: i64,
) -> i64 {
    let size = i64::try_from(size).unwrap();
    let crc = crc.to_lowercase();
    sqlx::query!(
        "
        SELECT COUNT(r.id) AS 'count!'
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NOT NULL
        AND r.size = ?
        AND r.crc = ?
        AND g.system_id = ?
        ",
        size,
        crc,
        system_id,
    )
    .fetch_one(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding roms with size {} and CRC {} and system id {}",
            size, crc, system_id
        )
    })
    .count
}

pub async fn find_sfb_roms_without_romfile_by_name_and_size_and_md5_and_system_id(
    connection: &mut SqliteConnection,
    name: &str,
    size: u64,
    md5: &str,
    system_id: i64,
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let md5 = md5.to_lowercase();
    sqlx::query_as!(
        Rom,
        "
        SELECT r.*
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.name = ?
        AND r.size = ?
        AND r.md5 = ?
        AND r.parent_id IS NOT NULL
        AND g.system_id = ?
        ORDER BY g.name
        ",
        name,
        size,
        md5,
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding roms with name {} and size {} and MD5 {} and system id {}",
            name, size, md5, system_id
        )
    })
}

pub async fn count_sfb_roms_with_romfile_by_name_and_size_and_md5_and_system_id(
    connection: &mut SqliteConnection,
    name: &str,
    size: u64,
    md5: &str,
    system_id: i64,
) -> i64 {
    let size = i64::try_from(size).unwrap();
    let md5 = md5.to_lowercase();
    sqlx::query!(
        "
        SELECT COUNT(r.id) AS 'count!'
        FROM roms AS r
        JOIN games AS g ON r.game_id = g.id
        WHERE r.romfile_id IS NULL
        AND r.name = ?
        AND r.size = ?
        AND r.md5 = ?
        AND r.parent_id IS NOT NULL
        AND g.system_id = ?
        ",
        name,
        size,
        md5,
        system_id,
    )
    .fetch_one(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding roms with name {} and size {} and MD5 {} and system id {}",
            name, size, md5, system_id
        )
    })
    .count
}

pub async fn find_roms_without_romfile_by_size_and_md5_and_parent_id(
    connection: &mut SqliteConnection,
    size: u64,
    md5: &str,
    parent_id: i64,
) -> Vec<Rom> {
    let size = i64::try_from(size).unwrap();
    let md5 = md5.to_lowercase();
    sqlx::query_as!(
        Rom,
        "
        SELECT *
        FROM roms
        WHERE romfile_id IS NULL
        AND size = ?
        AND md5 = ?
        AND parent_id = ?
        ORDER BY name
        ",
        size,
        md5,
        parent_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding roms with size {} and MD5 {} and parent id {}",
            size, md5, parent_id
        )
    })
}

pub async fn count_roms_with_romfile_by_size_and_md5_and_parent_id(
    connection: &mut SqliteConnection,
    size: u64,
    md5: &str,
    parent_id: i64,
) -> i64 {
    let size = i64::try_from(size).unwrap();
    let md5 = md5.to_lowercase();
    sqlx::query!(
        "
        SELECT count(id) AS 'count!'
        FROM roms
        WHERE romfile_id IS NOT NULL
        AND size = ?
        AND md5 = ?
        AND parent_id = ?
        ",
        size,
        md5,
        parent_id,
    )
    .fetch_one(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding roms with size {} and MD5 {} and parent id {}",
            size, md5, parent_id
        )
    })
    .count
}

pub async fn find_rom_by_name_and_game_id(
    connection: &mut SqliteConnection,
    name: &str,
    game_id: i64,
) -> Option<Rom> {
    sqlx::query_as!(
        Rom,
        "
        SELECT *
        FROM roms
        WHERE name = ?
        AND game_id = ?
        ",
        name,
        game_id,
    )
    .fetch_optional(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding rom with name {} and game id {}",
            name, game_id
        )
    })
}

pub async fn find_rom_by_size_and_crc_and_game_ids(
    connection: &mut SqliteConnection,
    size: i64,
    crc: &str,
    game_ids: &[i64],
) -> Vec<Rom> {
    let crc = crc.to_lowercase();
    // Pinned for callers passing a few game IDs. A ROM shared by thousands of
    // machines makes the size and CRC index a scan, and the planner, without
    // statistics in a first import, would not know.
    let sql = format!(
        "
        SELECT *
        FROM roms INDEXED BY roms_game_parent_romfile
        WHERE size = {}
        AND crc = '{}'
        AND game_id IN ({})
        AND parent_id IS NULL
    ",
        size,
        crc,
        game_ids.iter().join(",")
    );
    sqlx::query_as::<_, Rom>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .unwrap_or_else(|_| {
            panic!(
                "Error while finding rom with size {} and CRC {} and game ids {}",
                size,
                crc,
                game_ids.iter().join(",")
            )
        })
}

pub async fn delete_rom_by_name_and_game_id(
    connection: &mut SqliteConnection,
    name: &str,
    game_id: i64,
) {
    sqlx::query!(
        "
        DELETE FROM roms
        WHERE name = ?
        AND game_id = ?
        ",
        name,
        game_id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while deleting rom with name {} and game id {}",
            name, game_id
        )
    });
}

pub async fn delete_rom_by_id(connection: &mut SqliteConnection, id: i64) {
    sqlx::query!(
        "
        DELETE FROM roms
        WHERE id = ?
        ",
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while deleting rom with id {}", id));
}

pub async fn create_patch(
    connection: &mut SqliteConnection,
    name: &str,
    index: i64,
    rom_id: i64,
    romfile_id: i64,
) -> i64 {
    sqlx::query!(
        "
        INSERT INTO patches (name, \"index\", rom_id, romfile_id)
        VALUES (?, ?, ?, ?)
        ",
        name,
        index,
        rom_id,
        romfile_id,
    )
    .execute(connection)
    .await
    .expect("Error while creating patch")
    .last_insert_rowid()
}

// patch application/re-import is not wired up yet, kept for the planned feature
#[allow(dead_code)]
pub async fn update_patch(
    connection: &mut SqliteConnection,
    id: i64,
    name: &str,
    index: i64,
    rom_id: i64,
    romfile_id: i64,
) {
    sqlx::query!(
        "
        UPDATE patches
        SET name = ?, \"index\" = ?, rom_id = ?, romfile_id = ?
        WHERE id = ?
        ",
        name,
        index,
        rom_id,
        romfile_id,
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while updating patch with id {}", id));
}

pub async fn find_patches_by_rom_id(connection: &mut SqliteConnection, rom_id: i64) -> Vec<Patch> {
    sqlx::query_as!(
        Patch,
        "
        SELECT *
        FROM patches
        WHERE rom_id = ?
        ORDER BY \"index\"
        ",
        rom_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding patches with rom id {}", rom_id))
}

pub async fn create_clone_list(
    connection: &mut SqliteConnection,
    name: &str,
    version: &str,
    system_id: i64,
) -> i64 {
    sqlx::query!(
        "
        INSERT INTO clone_lists (name, version, system_id)
        VALUES (?, ?, ?)
        ",
        name,
        version,
        system_id,
    )
    .execute(connection)
    .await
    .expect("Error while creating clone list")
    .last_insert_rowid()
}

pub async fn find_clone_list_version_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> Option<String> {
    sqlx::query_scalar!(
        "
        SELECT version
        FROM clone_lists
        WHERE system_id = ?
        ",
        system_id,
    )
    .fetch_optional(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding clone list with system id {}",
            system_id
        )
    })
}

pub async fn delete_clone_list_by_system_id(connection: &mut SqliteConnection, system_id: i64) {
    sqlx::query!(
        "
        DELETE FROM clone_lists
        WHERE system_id = ?
        ",
        system_id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while deleting clone list with system id {}",
            system_id
        )
    });
}

#[allow(clippy::too_many_arguments)]
pub async fn create_clone_list_title(
    connection: &mut SqliteConnection,
    group_name: &str,
    search_term: &str,
    name_type: CloneListNameType,
    priority: i64,
    match_regions: Option<&str>,
    match_languages: Option<&str>,
    match_string: Option<&str>,
    clone_list_id: i64,
) {
    let name_type = name_type as i8;
    sqlx::query!(
        "
        INSERT INTO clone_list_titles (group_name, search_term, name_type, priority, match_regions, match_languages, match_string, clone_list_id)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?)
        ",
        group_name,
        search_term,
        name_type,
        priority,
        match_regions,
        match_languages,
        match_string,
        clone_list_id,
    )
    .execute(connection)
    .await
    .expect("Error while creating clone list title");
}

pub async fn find_clone_list_titles_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> Vec<CloneListTitle> {
    sqlx::query_as!(
        CloneListTitle,
        "
        SELECT clone_list_titles.id, group_name, search_term, name_type, priority, match_regions, match_languages, match_string
        FROM clone_list_titles
        JOIN clone_lists ON clone_lists.id = clone_list_titles.clone_list_id
        WHERE clone_lists.system_id = ?
        ORDER BY clone_list_titles.id
        ",
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding clone list titles with system id {}",
            system_id
        )
    })
}

pub async fn find_annotation_version_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> Option<String> {
    sqlx::query_scalar!(
        "
        SELECT version
        FROM annotations
        WHERE system_id = ?
        ",
        system_id,
    )
    .fetch_optional(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding annotation with system id {}",
            system_id
        )
    })
}

pub async fn delete_annotation_by_system_id(connection: &mut SqliteConnection, system_id: i64) {
    sqlx::query!(
        "
        DELETE FROM annotations
        WHERE system_id = ?
        ",
        system_id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while deleting annotation with system id {}",
            system_id
        )
    });
}

pub async fn create_annotation(
    connection: &mut SqliteConnection,
    name: &str,
    version: &str,
    system_id: i64,
    video_standard: bool,
) -> i64 {
    sqlx::query!(
        "
        INSERT INTO annotations (name, version, system_id, video_standard)
        VALUES (?, ?, ?, ?)
        ",
        name,
        version,
        system_id,
        video_standard,
    )
    .execute(connection)
    .await
    .expect("Error while creating annotation")
    .last_insert_rowid()
}

pub async fn create_annotation_release(
    connection: &mut SqliteConnection,
    annotation_id: i64,
    sha1: &str,
    name: &str,
    languages: &str,
    refresh_rate: Option<&str>,
) {
    sqlx::query!(
        "
        INSERT INTO annotation_releases (sha1, name, languages, refresh_rate, annotation_id)
        VALUES (?, ?, ?, ?, ?)
        ",
        sha1,
        name,
        languages,
        refresh_rate,
        annotation_id,
    )
    .execute(connection)
    .await
    .expect("Error while creating annotation release");
}

/// The languages annotated for a system's games, keyed by game id and joined
/// across the annotated releases: a release matches a game holding every one
/// of its SHA1s, so a track two regions share doesn't lend one the other's
/// languages, and an annotation isn't linked to a game, so DAT renames leave
/// it matching
pub async fn find_annotated_languages_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> HashMap<i64, Vec<String>> {
    let rows = sqlx::query!(
        "
        WITH releases AS (
            SELECT annotation_releases.sha1, annotation_releases.name, annotation_releases.languages
            FROM annotation_releases
            JOIN annotations ON annotations.id = annotation_releases.annotation_id
            WHERE annotations.system_id = ? AND annotation_releases.languages <> ''
        ),
        release_sizes AS (
            SELECT name, COUNT(DISTINCT sha1) AS size FROM releases GROUP BY name
        )
        SELECT roms.game_id AS \"game_id!\", releases.languages AS \"languages!\"
        FROM releases
        JOIN release_sizes ON release_sizes.name = releases.name
        JOIN roms ON roms.sha1 = releases.sha1
        GROUP BY roms.game_id, releases.name
        HAVING COUNT(DISTINCT releases.sha1) = release_sizes.size
        ",
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding annotated languages with system id {}",
            system_id
        )
    });
    let mut languages_by_game_id: HashMap<i64, Vec<String>> = HashMap::new();
    for row in rows {
        let languages = languages_by_game_id.entry(row.game_id).or_default();
        for language in row.languages.split(',') {
            if !languages.iter().any(|stored| stored == language) {
                languages.push(language.to_string());
            }
        }
    }
    languages_by_game_id
}

/// Whether the annotations imported for a system mark it as having a video
/// standard, the systems where the refresh rate ranks: a system without
/// annotations is not one
pub async fn find_annotation_video_standard_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> bool {
    sqlx::query_scalar!(
        "SELECT video_standard AS \"video_standard: bool\" FROM annotations WHERE system_id = ?",
        system_id,
    )
    .fetch_optional(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding annotation video standard with system id {}",
            system_id
        )
    })
    .unwrap_or(false)
}

/// The refresh rates annotated for a system's games, keyed by game id: a
/// release matches a game holding every one of its SHA1s, as the annotated
/// languages do, and a selectable or 60 Hz annotation outranks a plain 50
/// when a game matches several annotated releases
pub async fn find_annotated_refresh_rates_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> HashMap<i64, String> {
    let rows = sqlx::query!(
        "
        WITH releases AS (
            SELECT annotation_releases.sha1, annotation_releases.name, annotation_releases.refresh_rate
            FROM annotation_releases
            JOIN annotations ON annotations.id = annotation_releases.annotation_id
            WHERE annotations.system_id = ? AND annotation_releases.refresh_rate IS NOT NULL
        ),
        release_sizes AS (
            SELECT name, COUNT(DISTINCT sha1) AS size FROM releases GROUP BY name
        )
        SELECT roms.game_id AS \"game_id!\", releases.refresh_rate AS \"refresh_rate!\"
        FROM releases
        JOIN release_sizes ON release_sizes.name = releases.name
        JOIN roms ON roms.sha1 = releases.sha1
        GROUP BY roms.game_id, releases.name
        HAVING COUNT(DISTINCT releases.sha1) = release_sizes.size
        ",
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding annotated refresh rates with system id {}",
            system_id
        )
    });
    let mut rates_by_game_id: HashMap<i64, String> = HashMap::new();
    for row in rows {
        match rates_by_game_id.entry(row.game_id) {
            Entry::Occupied(mut entry) => {
                if entry.get() == "50" && row.refresh_rate != "50" {
                    entry.insert(row.refresh_rate);
                }
            }
            Entry::Vacant(entry) => {
                entry.insert(row.refresh_rate);
            }
        }
    }
    rates_by_game_id
}

#[cfg(test)]
pub async fn find_annotation_releases_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> Vec<AnnotationRelease> {
    sqlx::query_as!(
        AnnotationRelease,
        "
        SELECT annotation_releases.sha1, annotation_releases.name, annotation_releases.languages, annotation_releases.refresh_rate
        FROM annotation_releases
        JOIN annotations ON annotations.id = annotation_releases.annotation_id
        WHERE annotations.system_id = ?
        ORDER BY annotation_releases.id
        ",
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding annotation releases with system id {}",
            system_id
        )
    })
}

pub async fn create_romfile(
    connection: &mut SqliteConnection,
    path: &str,
    size: u64,
    romfile_type: RomfileType,
    system_id: Option<i64>,
) -> Result<i64, sqlx::Error> {
    let size = i64::try_from(size).unwrap();
    let romfile_type = romfile_type as i8;
    sqlx::query!(
        "
        INSERT INTO romfiles (path, size, romfile_type, system_id)
        VALUES (?, ?, ?, ?)
        ",
        path,
        size,
        romfile_type,
        system_id,
    )
    .execute(connection)
    .await
    .map(|result| result.last_insert_rowid())
}

pub async fn update_romfile(
    connection: &mut SqliteConnection,
    id: i64,
    path: &str,
    size: u64,
    system_id: Option<i64>,
) -> Result<(), sqlx::Error> {
    let size = i64::try_from(size).unwrap();
    sqlx::query!(
        "
        UPDATE romfiles
        SET path = ?, size = ?, system_id = ?
        WHERE id = ?
        ",
        path,
        size,
        system_id,
        id,
    )
    .execute(connection)
    .await
    .map(|_| ())
}

/// Gives a romfile another type, as when a stub is filled with real ROMs.
pub async fn update_romfile_type(
    connection: &mut SqliteConnection,
    id: i64,
    romfile_type: RomfileType,
) {
    let romfile_type = romfile_type as i8;
    sqlx::query!(
        "
        UPDATE romfiles
        SET romfile_type = ?
        WHERE id = ?
        ",
        romfile_type,
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while updating romfile with id {}", id));
}

/// Unlinks a romfile from its system, storing `path` in its place: what
/// keeps the row readable once the system and its settings are gone.
pub async fn detach_romfile(
    connection: &mut SqliteConnection,
    id: i64,
    path: &str,
) -> Result<(), sqlx::Error> {
    sqlx::query!(
        "
        UPDATE romfiles
        SET path = ?, system_id = NULL
        WHERE id = ?
        ",
        path,
        id,
    )
    .execute(connection)
    .await
    .map(|_| ())
}

pub async fn update_romfile_parent(
    connection: &mut SqliteConnection,
    id: i64,
    parent_id: Option<i64>,
) {
    sqlx::query!(
        "
        UPDATE romfiles
        SET parent_id = ?
        WHERE id = ?
        ",
        parent_id,
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while updating romfile with id {}", id));
}

pub async fn find_romfiles(connection: &mut SqliteConnection) -> Vec<Romfile> {
    sqlx::query_as!(
        Romfile,
        "
        SELECT *
        FROM romfiles
        ORDER BY path
        ",
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding romfiles")
}

/// The files holding a NUS title's TMD, under either naming: one per update
/// or DLC in the library, in any system: each its path and its system.
pub async fn find_romfiles_of_tmds(connection: &mut SqliteConnection) -> Vec<(String, i64)> {
    sqlx::query!(
        "
        SELECT DISTINCT romfiles.path, games.system_id
        FROM romfiles
        JOIN roms ON roms.romfile_id = romfiles.id
        JOIN games ON games.id = roms.game_id
        WHERE roms.name = 'title.tmd'
        OR roms.name = 'tmd'
        OR roms.name LIKE 'tmd.%'
        ORDER BY romfiles.path
        ",
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding the romfiles of TMDs")
    .into_iter()
    .map(|row| (row.path, row.system_id))
    .collect()
}

/// The files holding one game: what its ROMs point at, deduplicated, a
/// multi-file game answering with all of its containers. The web's game
/// info modal weighs these and lists them, and MCP tells their OREs.
#[cfg(feature = "mcp")]
pub async fn find_romfiles_by_game_id(
    connection: &mut SqliteConnection,
    game_id: i64,
) -> Vec<Romfile> {
    sqlx::query_as::<_, Romfile>(AssertSqlSafe(
        "
        SELECT DISTINCT romfiles.*
        FROM romfiles
        JOIN roms ON roms.romfile_id = romfiles.id
        WHERE roms.game_id = ?
        ORDER BY romfiles.path
        ",
    ))
    .bind(game_id)
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding romfiles with game id {}", game_id))
}

pub async fn find_romfiles_by_ids(connection: &mut SqliteConnection, ids: &[i64]) -> Vec<Romfile> {
    let sql = format!(
        "
    SELECT *
    FROM romfiles
    WHERE id IN ({})
    ORDER BY path
    ",
        ids.iter().join(",")
    );
    sqlx::query_as::<_, Romfile>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
        .expect("Error while finding romfiles")
}

/// The romfiles of the system's games, with the 1G1R selection or without
/// it: the files the actual sizes weigh and the store savings split. One
/// helper for the web and the MCP, so the two can never show different
/// numbers for one system. `Err`, not a panic: the web's savings treat an
/// unreadable query as an absent store; the sizes and the MCP's
/// `get_system` report the failure themselves.
#[cfg(any(feature = "mcp", feature = "server"))]
pub async fn find_system_romfiles(
    connection: &mut SqliteConnection,
    system_id: i64,
    one_region: bool,
) -> Result<Vec<Romfile>, sqlx::Error> {
    let sorting = if one_region { "AND g.sorting = 1" } else { "" };
    let sql = format!(
        "SELECT * FROM romfiles AS rf WHERE rf.id IN (
             SELECT DISTINCT(r.romfile_id) FROM roms AS r
             JOIN games AS g ON r.game_id = g.id
             WHERE r.romfile_id IS NOT NULL {sorting} AND g.system_id = {system_id})"
    );
    sqlx::query_as::<_, Romfile>(AssertSqlSafe(sql.as_str()))
        .fetch_all(connection)
        .await
}

pub async fn find_romfiles_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> Vec<Romfile> {
    sqlx::query_as!(
        Romfile,
        "
        SELECT *
        FROM romfiles
        WHERE id IN (
            SELECT DISTINCT(romfile_id)
            FROM roms
            WHERE game_id IN (
                SELECT id
                FROM games
                WHERE system_id = ?
            )
        )
        ORDER BY path
        ",
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding romfiles with system id {}", system_id))
}

/// Every romfile recorded as the system's, linked to one of its games or not:
/// those trashed or orphaned since included.
pub async fn find_romfiles_owned_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> Vec<Romfile> {
    sqlx::query_as!(
        Romfile,
        "
        SELECT *
        FROM romfiles
        WHERE system_id = ?
        ORDER BY path
        ",
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding romfiles owned by system id {}",
            system_id
        )
    })
}

pub async fn find_romfiles_by_system_id_and_extension_and_no_parent_id(
    connection: &mut SqliteConnection,
    system_id: i64,
    extension: &str,
) -> Vec<Romfile> {
    let path_like = format!("%.{}", extension);
    sqlx::query_as!(
        Romfile,
        "
        SELECT *
        FROM romfiles
        WHERE id IN (
            SELECT DISTINCT(romfile_id)
            FROM roms
            WHERE game_id IN (
                SELECT id
                FROM games
                WHERE system_id = ?
            )
        )
        AND path LIKE ?
        AND parent_id IS NULL
        ORDER BY path
        ",
        system_id,
        path_like
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding romfiles with system id {}", system_id))
}

pub async fn find_romfiles_by_parent_id(
    connection: &mut SqliteConnection,
    parent_id: i64,
) -> Vec<Romfile> {
    sqlx::query_as!(
        Romfile,
        "
        SELECT *
        FROM romfiles
        WHERE parent_id = ?
        ORDER BY path
        ",
        parent_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding romfiles with parent id {}", parent_id))
}

pub async fn find_orphan_romfiles(connection: &mut SqliteConnection) -> Vec<Romfile> {
    sqlx::query_as!(
        Romfile,
        "
        SELECT *
        FROM romfiles rf
        WHERE NOT EXISTS (
            SELECT r.id
            FROM roms r
            WHERE r.romfile_id = rf.id
        )
        AND NOT EXISTS (
            SELECT g.id
            FROM games g
            WHERE g.playlist_id = rf.id
        )
        -- An imported patch and its derived delta both belong to the ROM.
        AND NOT EXISTS (
            SELECT 1 FROM patches p
            WHERE p.romfile_id = rf.id
               OR (rf.romfile_type = 2 AND p.romfile_id = rf.parent_id)
        )
        -- clone stubs hold no ROM: sort-roms keeps them
        AND rf.romfile_type != 3
        -- trashed files hold none either: only emptying the trash deletes them
        AND rf.path NOT LIKE '%/Trash/%'
        AND rf.path NOT LIKE 'Trash/%'
        ORDER BY path
        ",
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding orphan romfiles")
}

pub async fn find_romfiles_in_trash(connection: &mut SqliteConnection) -> Vec<Romfile> {
    sqlx::query_as!(
        Romfile,
        "
        SELECT *
        FROM romfiles
        WHERE path LIKE '%/Trash/%'
        OR path LIKE 'Trash/%'
        ORDER BY path
        "
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding romfiles in trash")
}

pub async fn find_playlist_romfiles_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> Vec<Romfile> {
    sqlx::query_as!(
        Romfile,
        "
        SELECT *
        FROM romfiles
        WHERE id IN (
            SELECT DISTINCT(playlist_id)
            FROM games
            WHERE system_id = ?
        )
        ORDER BY path
        ",
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding playlist romfiles with system id {}",
            system_id
        )
    })
}

pub async fn find_patch_romfiles_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> Vec<Romfile> {
    sqlx::query_as!(
        Romfile,
        "
        SELECT rf.*
        FROM romfiles rf
        JOIN patches p ON p.romfile_id = rf.id
            OR (rf.romfile_type = 2 AND p.romfile_id = rf.parent_id)
        JOIN roms r ON r.id = p.rom_id
        JOIN games g ON g.id = r.game_id
        WHERE g.system_id = ?
        ORDER BY rf.path;
        ",
        system_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| {
        panic!(
            "Error while finding patch romfiles with system id {}",
            system_id
        )
    })
}

pub async fn find_romfiles_by_path(connection: &mut SqliteConnection, path: &str) -> Vec<Romfile> {
    let mut romfiles = sqlx::query_as!(
        Romfile,
        "
        SELECT *
        FROM romfiles
        WHERE path = ?
        ",
        path,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding romfiles with path {}", path));
    romfiles.sort_by_key(|romfile| romfile.id);
    romfiles
}

/// The CHD romfiles of any system linked to a ROM of one of `rom_sizes`, or to
/// any ROM when there are none.
pub async fn find_linked_chd_romfiles(
    connection: &mut SqliteConnection,
    rom_sizes: &[u64],
) -> Vec<Romfile> {
    let rom_sizes = (!rom_sizes.is_empty()).then(|| serde_json::to_string(rom_sizes).unwrap());
    sqlx::query_as!(
        Romfile,
        "
        SELECT *
        FROM romfiles rf
        WHERE rf.path LIKE '%.chd'
        AND EXISTS (
            SELECT r.id
            FROM roms r
            WHERE r.romfile_id = rf.id
            AND (?1 IS NULL OR r.size IN (SELECT value FROM json_each(?1)))
        )
        ORDER BY rf.id
        ",
        rom_sizes,
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding linked CHD romfiles")
}

/// The linked CHD romfiles of any system that may be a given file, by its size,
/// its name or its SHA-1s. It selects more than the size alone would, as a row
/// holds the size its file had when imported, or 0 from before sizes were recorded.
pub async fn find_linked_chd_romfile_candidates(
    connection: &mut SqliteConnection,
    file_size: u64,
    file_names: [Option<&str>; 2],
    chd_sha1: Option<&str>,
    data_size: u64,
    data_sha1: Option<&str>,
) -> Vec<Romfile> {
    let file_size = i64::try_from(file_size).unwrap();
    let [file_name, other_file_name] = file_names;
    // read from the CHD's header, which may be damaged
    let data_size = i64::try_from(data_size).ok();
    sqlx::query_as!(
        Romfile,
        "
        SELECT *
        FROM romfiles rf
        WHERE rf.path LIKE '%.chd'
        AND (
            rf.size = ?1
            OR rf.size = 0
            OR substr(rf.path, -length(?2)) = ?2
            OR substr(rf.path, -length(?3)) = ?3
            -- a disk's size is 0; the index on the SHA-1 starts with the size
            OR rf.id IN (
                SELECT r.romfile_id
                FROM roms r
                WHERE (r.size = 0 AND r.sha1 = ?4)
                OR (r.size = ?5 AND r.sha1 = ?6)
            )
        )
        AND EXISTS (
            SELECT r.id
            FROM roms r
            WHERE r.romfile_id = rf.id
        )
        ORDER BY rf.id
        ",
        file_size,
        file_name,
        other_file_name,
        chd_sha1,
        data_size,
        data_sha1,
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding linked CHD romfiles")
}

/// The romfiles in use that may be a given file, by its name, or its size and
/// the hash it matched by: those of a ROM of any system, a playlist, a patch or
/// a clone stub, that is all but orphans and trashed duplicates. The case of the
/// name does not matter, as some file systems ignore it. It reads every row: a
/// name is only the end of a path. The subqueries depend on no outer row, so
/// SQLite runs each once whatever its statistics say of the indexes.
pub async fn find_used_romfile_candidates(
    connection: &mut SqliteConnection,
    file_names: [Option<&str>; 2],
    file_size: u64,
    hash: Option<&str>,
) -> Vec<Romfile> {
    let [file_name, other_file_name] = file_names;
    let file_size = i64::try_from(file_size).unwrap();
    let hash = hash.map(str::to_lowercase);
    sqlx::query_as!(
        Romfile,
        "
        SELECT *
        FROM romfiles rf
        WHERE (
            lower(substr(rf.path, -length(?1))) = lower(?1)
            OR lower(substr(rf.path, -length(?2))) = lower(?2)
            OR (
                rf.size = ?3
                AND rf.id IN (
                    SELECT r.romfile_id
                    FROM roms r
                    WHERE ?4 IN (r.crc, r.md5, r.sha1)
                )
            )
        )
        AND (
            rf.romfile_type = 3
            OR rf.id IN (SELECT r.romfile_id FROM roms r)
            OR rf.id IN (SELECT g.playlist_id FROM games g)
            OR rf.id IN (SELECT p.romfile_id FROM patches p)
            OR (
                rf.romfile_type = 2
                AND rf.parent_id IN (SELECT p.romfile_id FROM patches p)
            )
        )
        ORDER BY rf.id
        ",
        file_name,
        other_file_name,
        file_size,
        hash,
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding used romfiles")
}

/// The romfiles in use, as [`find_used_romfile_candidates`] tells, stored at one
/// of `paths` outside the trash.
pub async fn find_used_romfiles_by_paths(
    connection: &mut SqliteConnection,
    paths: &[String],
) -> Vec<Romfile> {
    let paths = serde_json::to_string(paths).unwrap();
    sqlx::query_as!(
        Romfile,
        "
        SELECT *
        FROM romfiles rf
        WHERE rf.path IN (SELECT value FROM json_each(?))
        AND '/' || replace(rf.path, '\\', '/') NOT GLOB '*/Trash/*'
        AND (
            rf.romfile_type = 3
            OR EXISTS (
                SELECT r.id
                FROM roms r
                WHERE r.romfile_id = rf.id
            )
            OR EXISTS (
                SELECT g.id
                FROM games g
                WHERE g.playlist_id = rf.id
            )
            OR EXISTS (
                SELECT p.id
                FROM patches p
                WHERE p.romfile_id = rf.id
                OR (rf.romfile_type = 2 AND p.romfile_id = rf.parent_id)
            )
        )
        ORDER BY rf.id
        ",
        paths,
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding used romfiles by paths")
}

/// The romfiles outside the trash of the ROMs of any system with the size of
/// `rom` and one of its hashes. Its indexes are named: with statistics from when
/// `roms` held a few rows, the planner would read the whole table.
pub async fn find_romfiles_of_identical_roms(
    connection: &mut SqliteConnection,
    rom: &Rom,
) -> Vec<Romfile> {
    sqlx::query_as!(
        Romfile,
        "
        SELECT *
        FROM romfiles
        WHERE id IN (
            SELECT romfile_id
            FROM roms INDEXED BY roms_size_crc
            WHERE size = ?1 AND crc = ?2
            UNION ALL
            SELECT romfile_id
            FROM roms INDEXED BY roms_size_md5
            WHERE size = ?1 AND md5 = ?3
            UNION ALL
            SELECT romfile_id
            FROM roms INDEXED BY roms_size_sha1
            WHERE size = ?1 AND sha1 = ?4
        )
        AND '/' || replace(path, '\\', '/') NOT GLOB '*/Trash/*'
        ORDER BY id
        ",
        rom.size,
        rom.crc,
        rom.md5,
        rom.sha1,
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding romfiles of identical ROMs")
}

pub async fn find_romfile_by_id(connection: &mut SqliteConnection, id: i64) -> Romfile {
    sqlx::query_as!(
        Romfile,
        "
        SELECT *
        FROM romfiles
        WHERE id = ?
        ",
        id,
    )
    .fetch_one(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding romfile with id {}", id))
}

/// The same lookup as `find_romfile_by_id`, but `None` instead of a panic when
/// the row is missing, for validating ids that come from untrusted input.
/// Query errors are returned rather than read as a missing row.
#[cfg(feature = "server")]
pub async fn find_romfile_by_id_opt(
    connection: &mut SqliteConnection,
    id: i64,
) -> Result<Option<Romfile>, sqlx::Error> {
    sqlx::query_as!(
        Romfile,
        "
        SELECT *
        FROM romfiles
        WHERE id = ?
        ",
        id,
    )
    .fetch_optional(connection)
    .await
}

pub async fn delete_romfile_by_id(connection: &mut SqliteConnection, id: i64) {
    sqlx::query!(
        "
        DELETE FROM romfiles
        WHERE id = ?
        ",
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while deleting romfile with id {}", id));
}

pub async fn create_header_from_xml(
    connection: &mut SqliteConnection,
    detector_xml: &DetectorXml,
    system_id: i64,
) -> i64 {
    let size = i64::from_str_radix(&detector_xml.rule.start_offset, 16).unwrap();
    sqlx::query!(
        "
        INSERT INTO headers (name, version, size, system_id)
        VALUES (?, ?, ?, ?)
        ",
        detector_xml.name,
        detector_xml.version,
        size,
        system_id,
    )
    .execute(connection)
    .await
    .expect("Error while creating header")
    .last_insert_rowid()
}

pub async fn update_header_from_xml(
    connection: &mut SqliteConnection,
    id: i64,
    detector_xml: &DetectorXml,
    system_id: i64,
) {
    let size = i64::from_str_radix(&detector_xml.rule.start_offset, 16).unwrap();
    sqlx::query!(
        "
        UPDATE headers
        SET name = ?, version = ?, size = ?, system_id = ?
        WHERE id = ?
        ",
        detector_xml.name,
        detector_xml.version,
        size,
        system_id,
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while updating header with id {}", id));
}

pub async fn find_header_by_system_id(
    connection: &mut SqliteConnection,
    system_id: i64,
) -> Option<Header> {
    sqlx::query_as!(
        Header,
        "
        SELECT *
        FROM headers
        WHERE system_id = ?
        ",
        system_id,
    )
    .fetch_optional(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding header with system id {}", system_id))
}

pub async fn create_rule_from_xml(
    connection: &mut SqliteConnection,
    data_xml: &DataXml,
    header_id: i64,
) -> i64 {
    let start_byte = i64::from_str_radix(&data_xml.offset, 16).unwrap();
    sqlx::query!(
        "
        INSERT INTO rules (start_byte, hex_value, header_id)
        VALUES (?, ?, ?)
        ",
        start_byte,
        data_xml.value,
        header_id,
    )
    .execute(connection)
    .await
    .expect("Error while creating rule")
    .last_insert_rowid()
}

pub async fn find_rules_by_header_id(
    connection: &mut SqliteConnection,
    header_id: i64,
) -> Vec<Rule> {
    sqlx::query_as!(
        Rule,
        "
        SELECT *
        FROM rules
        WHERE header_id = ?
        ",
        header_id,
    )
    .fetch_all(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding rules with header id {}", header_id))
}

pub async fn delete_rules_by_header_id(connection: &mut SqliteConnection, header_id: i64) {
    sqlx::query!(
        "
        DELETE FROM rules
        WHERE header_id = ?
        ",
        header_id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while deleting rules with header_id {}", header_id));
}

pub async fn create_setting(
    connection: &mut SqliteConnection,
    key: &str,
    value: Option<String>,
    system_id: Option<i64>,
) {
    sqlx::query!(
        "
        INSERT INTO settings (key, value, system_id)
        VALUES (?, ?, ?)
        ",
        key,
        value,
        system_id,
    )
    .execute(connection)
    .await
    .expect("Error while creating setting");
}

pub async fn update_setting(connection: &mut SqliteConnection, id: i64, value: Option<String>) {
    sqlx::query!(
        "
        UPDATE settings
        SET value = ?
        WHERE id = ?
        ",
        value,
        id,
    )
    .execute(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while updating setting with id {}", id));
}

pub async fn find_settings(
    connection: &mut SqliteConnection,
    system_id: Option<i64>,
) -> Vec<Setting> {
    sqlx::query_as!(
        Setting,
        "
        SELECT *
        FROM settings
        WHERE system_id IS ?
        ORDER BY key
        ",
        system_id,
    )
    .fetch_all(connection)
    .await
    .expect("Error while finding settings")
}

pub async fn find_setting_by_key(
    connection: &mut SqliteConnection,
    key: &str,
    system_id: Option<i64>,
) -> Option<Setting> {
    sqlx::query_as!(
        Setting,
        "
        SELECT *
        FROM settings
        WHERE key = ?
        AND system_id IS ?
        ",
        key,
        system_id,
    )
    .fetch_optional(connection)
    .await
    .unwrap_or_else(|_| panic!("Error while finding setting with key {}", key))
}

#[cfg(test)]
mod tests;
