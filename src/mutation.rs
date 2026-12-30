use super::check_roms;
use super::compact_roms;
use super::config::{
    add_to_list, check_custom_system, inherit_setting, remove_from_list, replace_list, set_bool,
    set_directory, set_integer, set_string,
};
use super::convert_roms;
use super::database::*;
use super::download_dats::download_redump_systems;
use super::generate_playlists;
use super::import_metadata;
use super::mcp::WRITE_LOCK;
use super::ore::{ORE_STORE_PARITY_RANGE, settings_system_id};
use super::progress::*;
use super::purge_games;
use super::purge_irds;
use super::purge_roms;
use super::purge_systems::purge_system;
use super::server::Jobs;
use super::sort_roms;
use super::validator::*;
use async_graphql::{Context, Object, Result};
use futures::FutureExt;
use futures::future::BoxFuture;
use serde_json::json;
use sqlx::SqliteConnection;
use sqlx::SqlitePool;
use std::panic::AssertUnwindSafe;
#[cfg(test)]
use tokio::sync::broadcast;

/// Spawn a background task that runs a CLI subcommand's `main()` and reports the
/// outcome over SSE as `{prefix}_started` / `{prefix}_complete` / `{prefix}_error`.
///
/// `run` can return the outcome event to send instead of `complete_message`: an
/// error when its `success` is false.
///
/// The connection is acquired *inside* the task and a failure to acquire is
/// reported as an SSE error rather than a panic, so the UI never hangs waiting
/// for a completion event that will never arrive. `{prefix}_started` goes out
/// first: the action then waits for `WRITE_LOCK`, behind any other action, and
/// for a connection, and the UI should show it has begun rather than nothing at
/// all.
fn spawn_cli_action(
    pool: SqlitePool,
    sse_tx: Jobs,
    prefix: &'static str,
    start_message: String,
    complete_message: String,
    fail_prefix: &'static str,
    run: impl for<'a> FnOnce(
        &'a mut SqliteConnection,
    ) -> BoxFuture<'a, anyhow::Result<Option<serde_json::Value>>>
    + Send
    + 'static,
) {
    let task = sse_tx.queue(prefix, start_message.clone());
    tokio::spawn(async move {
        task.send(
            &format!("{prefix}_started"),
            json!({ "message": start_message }),
        );
        let _write_guard = WRITE_LOCK.lock().await;
        task.running();
        let mut connection = match pool.acquire().await {
            Ok(connection) => connection,
            Err(e) => {
                let message = format!("{fail_prefix}: {e}");
                task.finish(
                    &format!("{prefix}_error"),
                    json!({ "success": false, "message": message }),
                );
                log::error!("{message}");
                return;
            }
        };
        // The query helpers in database.rs panic on sqlx errors (a contended
        // write lock is enough), which would kill this task before either
        // terminal event is sent and leave the UI spinning until reload.
        // Catch the panic and report it through the same `_error` path.
        // `_write_guard` drops either way, so later jobs are not blocked.
        // This requires unwinding: `catch_unwind` cannot catch anything in a
        // `panic = "abort"` build, so the release profile must not abort.
        let outcome = AssertUnwindSafe(run(&mut connection))
            .catch_unwind()
            .await
            .unwrap_or_else(|panic| {
                let reason = panic
                    .downcast_ref::<String>()
                    .map(String::as_str)
                    .or_else(|| panic.downcast_ref::<&str>().copied())
                    .unwrap_or("unknown panic");
                anyhow::bail!("panicked: {reason}")
            });
        match outcome {
            Ok(result) => {
                let data = result
                    .unwrap_or_else(|| json!({ "success": true, "message": complete_message }));
                let outcome = if data["success"] == false {
                    "error"
                } else {
                    "complete"
                };
                log::info!("{}", data["message"].as_str().unwrap_or_default());
                task.finish(&format!("{prefix}_{outcome}"), data);
            }
            Err(e) => {
                let message = format!("{fail_prefix}: {e:#}");
                task.finish(
                    &format!("{prefix}_error"),
                    json!({ "success": false, "message": message }),
                );
                log::error!("{message}");
            }
        }
    });
}

/// The arguments of `sort-roms` for one system, or all. The web UI asked for the
/// confirmation, so it is answered instead of waiting on a TTY.
pub(crate) fn sort_matches(system_name: Option<String>) -> anyhow::Result<clap::ArgMatches> {
    let mut arguments = vec!["sort-roms".to_string(), "-y".to_string()];
    match system_name {
        Some(name) => arguments.extend(["-s".to_string(), name]),
        None => arguments.push("-a".to_string()),
    }
    Ok(sort_roms::subcommand().try_get_matches_from(arguments)?)
}

/// The typed error returned by every mutation that resolves a caller-supplied
/// `system_id` before doing work.
fn system_not_found(system_id: i64) -> async_graphql::Error {
    async_graphql::Error::new(format!("System {system_id} not found"))
}

/// Acquire a pooled connection for a request-path mutation, turning a pool
/// failure into a typed GraphQL error instead of a panic. The spawned actions
/// hold their connections for the whole run, so under concurrency a request-path
/// acquire can genuinely fail; that must surface as an error, not a 500.
async fn acquire_connection(pool: &SqlitePool) -> Result<sqlx::pool::PoolConnection<sqlx::Sqlite>> {
    pool.acquire().await.map_err(|e| {
        async_graphql::Error::new(format!("Failed to acquire database connection: {e}"))
    })
}

pub struct Mutation;

#[Object]
impl Mutation {
    async fn add_to_list(
        &self,
        ctx: &Context<'_>,
        key: String,
        value: String,
        system_id: Option<i64>,
    ) -> Result<bool> {
        log::debug!("mutation::add_to_list({}, {})", key, value);
        let pool = ctx.data_unchecked::<SqlitePool>();
        let progress_bar = get_progress_bar(0, get_none_progress_style());
        let mut connection = acquire_connection(pool).await?;
        add_to_list(&mut connection, &progress_bar, &key, &value, system_id).await?;
        Ok(true)
    }

    async fn remove_from_list(
        &self,
        ctx: &Context<'_>,
        key: String,
        value: String,
        system_id: Option<i64>,
    ) -> Result<bool> {
        log::debug!("mutation::remove_to_list({}, {})", key, value);
        let pool = ctx.data_unchecked::<SqlitePool>();
        let progress_bar = get_progress_bar(0, get_none_progress_style());
        let mut connection = acquire_connection(pool).await?;
        remove_from_list(&mut connection, &progress_bar, &key, &value, system_id).await?;
        Ok(true)
    }

    async fn set_bool(
        &self,
        ctx: &Context<'_>,
        key: String,
        value: bool,
        system_id: Option<i64>,
    ) -> Result<bool> {
        log::debug!("mutation::set_bool({}, {})", key, value);
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = acquire_connection(pool).await?;
        let system_id = settings_system_id(&mut connection, &key, system_id).await?;
        check_custom_system(&mut connection, &key, system_id).await?;
        set_bool(&mut connection, &key, value, system_id).await;
        Ok(true)
    }

    /// Replaces `REGIONS_ONE` and `REGIONS_ALL` together.
    async fn set_sort_regions(
        &self,
        ctx: &Context<'_>,
        regions: sort_roms::SortRegions,
        system_id: Option<i64>,
    ) -> Result<bool> {
        log::debug!("mutation::set_sort_regions({regions:?}, {system_id:?})");
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = acquire_connection(pool).await?;
        let mut transaction = begin_immediate_transaction(&mut connection).await;
        for (key, values) in [("REGIONS_ONE", &regions.one), ("REGIONS_ALL", &regions.all)] {
            let values: Vec<&str> = values.iter().map(String::as_str).collect();
            replace_list(&mut transaction, key, &values, system_id).await?;
        }
        commit_transaction(transaction).await;
        Ok(true)
    }

    /// Drops a system's own value of a setting: the global one applies again.
    async fn inherit_setting(
        &self,
        ctx: &Context<'_>,
        key: String,
        system_id: i64,
    ) -> Result<bool> {
        log::debug!("mutation::inherit_setting({key}, {system_id})");
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = acquire_connection(pool).await?;
        let system_id = settings_system_id(&mut connection, &key, Some(system_id)).await?;
        inherit_setting(&mut connection, &key, system_id).await?;
        Ok(true)
    }

    async fn set_prefer_regions(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "PreferRegionValidator::new()"))] value: String,
        system_id: Option<i64>,
    ) -> Result<bool> {
        log::debug!("mutation::set_prefer_regions({})", value);
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = acquire_connection(pool).await?;
        set_string(&mut connection, "PREFER_REGIONS", &value, system_id).await;
        Ok(true)
    }

    async fn set_prefer_versions(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "PreferVersionValidator::new()"))] value: String,
        system_id: Option<i64>,
    ) -> Result<bool> {
        log::debug!("mutation::set_prefer_versions({})", value);
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = acquire_connection(pool).await?;
        set_string(&mut connection, "PREFER_VERSIONS", &value, system_id).await;
        Ok(true)
    }

    async fn set_prefer_format(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "PreferFormatValidator::new()"))] value: String,
        system_id: Option<i64>,
    ) -> Result<bool> {
        log::debug!("mutation::set_prefer_format({})", value);
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = acquire_connection(pool).await?;
        if let Some(system_id) = system_id
            && let Some(system) = find_system_by_id_opt(&mut connection, system_id).await
            && !convert_roms::format_supported_for_system(&system, &value)
        {
            return Err(async_graphql::Error::new(format!(
                "Only {:?} are supported for arcade systems",
                convert_roms::ARCADE_FORMATS
            )));
        }
        set_string(&mut connection, "PREFER_FORMAT", &value, system_id).await;
        Ok(true)
    }

    async fn unset_prefer_format(&self, ctx: &Context<'_>, system_id: Option<i64>) -> Result<bool> {
        log::debug!("mutation::unset_prefer_format()");
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = acquire_connection(pool).await?;
        if let Some(setting) =
            find_setting_by_key(&mut connection, "PREFER_FORMAT", system_id).await
        {
            update_setting(&mut connection, setting.id, None).await;
        }
        Ok(true)
    }

    async fn set_game_subfolders(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "GameSubfoldersValidator::new()"))] value: String,
        system_id: Option<i64>,
    ) -> Result<bool> {
        log::debug!("mutation::set_game_subfolders({})", value);
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = acquire_connection(pool).await?;
        set_string(&mut connection, "GAME_SUBFOLDERS", &value, system_id).await;
        Ok(true)
    }
    async fn set_subfolder_scheme(
        &self,
        ctx: &Context<'_>,
        key: String,
        #[graphql(validator(custom = "SubfolderSchemeValidator::new()"))] value: String,
        system_id: Option<i64>,
    ) -> Result<bool> {
        log::debug!("mutation::set_subfolder_scheme({}, {})", key, value);
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = acquire_connection(pool).await?;
        set_string(&mut connection, &key, &value, system_id).await;
        Ok(true)
    }

    async fn set_ore_compression_algorithm(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "OreCompressionAlgorithmValidator::new()"))] value: String,
        system_id: Option<i64>,
    ) -> Result<bool> {
        log::debug!("mutation::set_ore_compression_algorithm({})", value);
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = acquire_connection(pool).await?;
        set_string(
            &mut connection,
            "ORE_COMPRESSION_ALGORITHM",
            &value,
            system_id,
        )
        .await;
        Ok(true)
    }

    async fn set_ore_profile(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "OreProfileValidator::new()"))] value: String,
        system_id: Option<i64>,
    ) -> Result<bool> {
        log::debug!("mutation::set_ore_profile({})", value);
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = acquire_connection(pool).await?;
        let system_id = settings_system_id(&mut connection, "ORE_PROFILE", system_id).await?;
        set_string(&mut connection, "ORE_PROFILE", &value, system_id).await;
        Ok(true)
    }

    async fn set_ore_store_batch(
        &self,
        ctx: &Context<'_>,
        #[graphql(validator(custom = "OreStoreBatchValidator::new()"))] value: String,
        system_id: Option<i64>,
    ) -> Result<bool> {
        log::debug!("mutation::set_ore_store_batch({})", value);
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = acquire_connection(pool).await?;
        let system_id = settings_system_id(&mut connection, "ORE_STORE_BATCH", system_id).await?;
        set_string(&mut connection, "ORE_STORE_BATCH", &value, system_id).await;
        Ok(true)
    }

    async fn set_ore_store_parity(
        &self,
        ctx: &Context<'_>,
        value: usize,
        system_id: Option<i64>,
    ) -> Result<bool> {
        log::debug!("mutation::set_ore_store_parity({})", value);
        let [min, max] = ORE_STORE_PARITY_RANGE;
        if !(min..=max).contains(&value) {
            return Err(async_graphql::Error::new(format!(
                "Valid range: {:?}",
                ORE_STORE_PARITY_RANGE
            )));
        }
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = acquire_connection(pool).await?;
        let system_id = settings_system_id(&mut connection, "ORE_STORE_PARITY", system_id).await?;
        set_integer(&mut connection, "ORE_STORE_PARITY", value, system_id).await;
        Ok(true)
    }

    async fn set_directory(
        &self,
        ctx: &Context<'_>,
        key: String,
        #[graphql(validator(custom = "DirectoryValidator::new()"))] value: String,
        system_id: Option<i64>,
    ) -> Result<bool> {
        log::debug!("mutation::set_directory({}, {})", key, value);
        let pool = ctx.data_unchecked::<SqlitePool>();
        let mut connection = acquire_connection(pool).await?;
        set_directory(&mut connection, &key, &value, system_id).await;
        Ok(true)
    }

    /// Fetch the named Redump systems' DAT files and import them.
    ///
    /// Returns as soon as the work is handed to a background task; progress and
    /// the outcome arrive over SSE, the same way importing an uploaded DAT does.
    async fn download_dats(&self, ctx: &Context<'_>, systems: Vec<String>) -> Result<bool> {
        log::debug!("mutation::download_dats({:?})", systems);
        let pool = ctx.data_unchecked::<SqlitePool>().clone();
        let sse_tx = ctx.data_unchecked::<Jobs>().clone();

        let label = match systems.as_slice() {
            [system] => format!("Downloading DAT for {system}"),
            systems => format!("Downloading {} system DAT files", systems.len()),
        };
        let task = sse_tx.queue("download_dats", label);
        tokio::spawn(async move {
            let _write_guard = WRITE_LOCK.lock().await;
            task.running();
            let mut connection = match pool.acquire().await {
                Ok(connection) => connection,
                Err(e) => {
                    task.finish(
                        "download_dats_error",
                        json!({
                            "success": false,
                            "message": format!("Failed to download DAT files: {e}"),
                        }),
                    );
                    log::error!("Failed to acquire connection to download DAT files: {e}");
                    return;
                }
            };
            let progress_bar = ProgressBar::hidden();
            let total = systems.len();

            task.send(
                "download_dats_started",
                json!({
                    "total": total,
                    "message": format!("Downloading {} DAT file(s)", total),
                }),
            );

            // Deliberately quiet between the two: a per-system event would mean
            // a toast each, and this list can run to the whole catalogue.
            let outcomes =
                download_redump_systems(&mut connection, &progress_bar, &systems, false).await;
            let failed: Vec<String> = outcomes
                .failed
                .into_iter()
                .map(|(system_name, e)| {
                    log::error!("Failed to download {}: {:#}", system_name, e);
                    system_name
                })
                .collect();

            if failed.is_empty() {
                task.finish(
                    "download_dats_complete",
                    json!({
                        "total": total,
                        "skipped": outcomes.imported.is_empty(),
                        "success": true,
                        "message": format!(
                            "Imported {} DAT file(s), {} already up to date",
                            outcomes.imported.len(),
                            outcomes.up_to_date.len()
                        ),
                    }),
                );
            } else {
                task.finish(
                    "download_dats_error",
                    json!({
                        "success": false,
                        "failed": failed,
                        "message": format!("Failed to download: {}", failed.join(", ")),
                    }),
                );
            }
        });

        Ok(true)
    }

    async fn purge_system(&self, ctx: &Context<'_>, system_id: i64) -> Result<bool> {
        log::debug!("mutation::purge_system({})", system_id);
        let pool = ctx.data_unchecked::<SqlitePool>().clone();
        let sse_tx = ctx.data_unchecked::<Jobs>().clone();
        let mut connection = acquire_connection(&pool).await?;

        let system = match find_system_by_id_opt(&mut connection, system_id).await {
            Some(system) => system,
            None => return Err(system_not_found(system_id)),
        };
        let system_name = system.name.clone();

        // Spawn background task for deletion
        let task = sse_tx.queue("purge", format!("Deleting system '{system_name}'"));
        tokio::spawn(async move {
            let _write_guard = WRITE_LOCK.lock().await;
            task.running();
            let mut connection = match pool.acquire().await {
                Ok(connection) => connection,
                Err(e) => {
                    task.finish(
                        "purge_error",
                        json!({
                            "system_id": system_id,
                            "system_name": system_name,
                            "success": false,
                            "error": format!("{e}"),
                            "message": format!("Failed to delete system '{}': {e}", system_name)
                        }),
                    );
                    log::error!("Failed to acquire connection to purge system {system_id}: {e}");
                    return;
                }
            };
            let progress_bar = ProgressBar::hidden();

            // Send start notification
            task.send(
                "purge_started",
                json!({
                    "system_id": system_id,
                    "system_name": system_name,
                    "message": format!("Starting deletion of system '{}'", system_name)
                }),
            );

            // Perform the actual deletion
            match purge_system(&mut connection, &progress_bar, &system).await {
                Ok(_) => {
                    task.finish("purge_complete",
                        json!({
                            "system_id": system_id,
                            "system_name": system_name,
                            "success": true,
                            "message": format!("System '{}' has been successfully deleted", system_name)
                        }),
                    );
                    log::info!("Successfully purged system: {}", system_name);
                }
                Err(e) => {
                    task.finish(
                        "purge_error",
                        json!({
                            "system_id": system_id,
                            "system_name": system_name,
                            "success": false,
                            "error": format!("{:#}", e),
                            "message": format!("Failed to delete system '{}': {:#}", system_name, e)
                        }),
                    );
                    log::error!("Failed to purge system {}: {:#}", system_name, e);
                }
            }
        });

        Ok(true)
    }

    /// Move the files of the given games to their system's Trash directory.
    /// The games stay in the catalog, now missing; a file shared with a game
    /// not being purged is left in place.
    ///
    /// Returns as soon as the work is handed to a background task; the outcome
    /// arrives over SSE as `purge_games_*`.
    async fn purge_games(&self, ctx: &Context<'_>, game_ids: Vec<i64>) -> Result<bool> {
        log::debug!("mutation::purge_games({:?})", game_ids);
        let pool = ctx.data_unchecked::<SqlitePool>().clone();
        let sse_tx = ctx.data_unchecked::<Jobs>().clone();
        let mut connection = acquire_connection(&pool).await?;

        if game_ids.is_empty() {
            return Err(async_graphql::Error::new("No games given"));
        }
        let games = find_games_by_ids(&mut connection, &game_ids).await;
        if let Some(game_id) = game_ids
            .iter()
            .find(|id| !games.iter().any(|game| game.id == **id))
        {
            return Err(async_graphql::Error::new(format!(
                "Game {game_id} not found"
            )));
        }
        let (message, complete_message) = match games.as_slice() {
            [game] => (
                format!("Purging '{}'", game.name),
                format!("Purged '{}'", game.name),
            ),
            _ => (
                format!("Purging {} games", games.len()),
                format!("Purged {} games", games.len()),
            ),
        };

        spawn_cli_action(
            pool,
            sse_tx,
            "purge_games",
            message,
            complete_message,
            "Failed to purge games",
            move |connection| {
                Box::pin(async move {
                    let progress_bar = ProgressBar::hidden();
                    purge_games::purge_games(connection, &progress_bar, &games)
                        .await
                        .map(|()| None)
                })
            },
        );

        Ok(true)
    }

    /// Sort the ROMs of the given system, or of every system when none is
    /// given, according to the region and version preferences.
    ///
    /// Returns as soon as the work is handed to a background task; the outcome
    /// arrives over SSE, the same way purging a system does.
    ///
    /// `reviewed` is the fingerprint of the `sortPlan` of the same systems: when
    /// sorting would no longer do what it lists, the job fails and moves nothing.
    async fn sort_roms(
        &self,
        ctx: &Context<'_>,
        system_id: Option<i64>,
        reviewed: String,
    ) -> Result<bool> {
        log::debug!("mutation::sort_roms({:?})", system_id);
        let pool = ctx.data_unchecked::<SqlitePool>().clone();
        let sse_tx = ctx.data_unchecked::<Jobs>().clone();
        let mut connection = acquire_connection(&pool).await?;

        let system_name = match system_id {
            Some(system_id) => match find_system_by_id_opt(&mut connection, system_id).await {
                Some(system) => Some(system.name),
                None => return Err(system_not_found(system_id)),
            },
            None => None,
        };

        let message = match &system_name {
            Some(name) => format!("Sorting the ROMs of '{}'", name),
            None => "Sorting the ROMs of all systems".to_string(),
        };
        let complete_message = match &system_name {
            Some(name) => format!("Sorted the ROMs of '{}'", name),
            None => "Sorted the ROMs of all systems".to_string(),
        };

        let sorted = complete_message.clone();
        spawn_cli_action(
            pool,
            sse_tx,
            "sort_roms",
            message,
            complete_message,
            "Failed to sort ROMs",
            move |connection| {
                Box::pin(async move {
                    let progress_bar = ProgressBar::hidden();
                    let matches = sort_matches(system_name)?;
                    let moved =
                        sort_roms::sort_reviewed(connection, &matches, &progress_bar, &reviewed)
                            .await?;
                    let message = format!("{sorted}: {moved}");
                    Ok(Some(json!({ "success": true, "message": message })))
                })
            },
        );

        Ok(true)
    }

    /// Check the integrity of the ROMs of the given system, or of every system
    /// when none is given, by re-hashing them; corrupt files are moved to the
    /// Trash directory and ORE stores repaired, unless `report_only` is true.
    async fn check_roms(
        &self,
        ctx: &Context<'_>,
        system_id: Option<i64>,
        #[graphql(default = false)] report_only: bool,
    ) -> Result<bool> {
        log::debug!("mutation::check_roms({system_id:?}, report_only={report_only})");
        let pool = ctx.data_unchecked::<SqlitePool>().clone();
        let sse_tx = ctx.data_unchecked::<Jobs>().clone();
        let mut connection = acquire_connection(&pool).await?;

        let system_name = match system_id {
            Some(system_id) => match find_system_by_id_opt(&mut connection, system_id).await {
                Some(system) => Some(system.name),
                None => return Err(system_not_found(system_id)),
            },
            None => None,
        };

        let message = match &system_name {
            Some(name) => format!("Checking the ROMs of '{}'", name),
            None => "Checking the ROMs of all systems".to_string(),
        };
        let complete_message = match &system_name {
            Some(name) => format!("Checked the ROMs of '{}'", name),
            None => "Checked the ROMs of all systems".to_string(),
        };

        let checked = complete_message.clone();
        spawn_cli_action(
            pool,
            sse_tx,
            "check_roms",
            message,
            complete_message,
            "Failed to check ROMs",
            move |connection| {
                Box::pin(async move {
                    let progress_bar = ProgressBar::hidden();
                    let mut arguments: Vec<String> = vec!["check-roms".to_string()];
                    match system_name {
                        Some(name) => {
                            arguments.push("--system".to_string());
                            arguments.push(name);
                        }
                        None => arguments.push("-a".to_string()),
                    }
                    if report_only {
                        arguments.push("--report-only".to_string());
                    }
                    let matches = check_roms::subcommand().try_get_matches_from(arguments)?;
                    let report = check_roms::check(connection, &matches, &progress_bar).await?;
                    Ok(Some(report.event(&checked)))
                })
            },
        );

        Ok(true)
    }

    /// Generate M3U playlists for every multi-disc game, across all systems.
    async fn generate_playlists(&self, ctx: &Context<'_>) -> Result<bool> {
        log::debug!("mutation::generate_playlists()");
        let pool = ctx.data_unchecked::<SqlitePool>().clone();
        let sse_tx = ctx.data_unchecked::<Jobs>().clone();

        spawn_cli_action(
            pool,
            sse_tx,
            "generate_playlists",
            "Generating playlists for all systems".to_string(),
            "Generated playlists for all systems".to_string(),
            "Failed to generate playlists",
            |connection| {
                Box::pin(async move {
                    let progress_bar = ProgressBar::hidden();
                    let arguments = vec!["generate-playlists".to_string(), "-a".to_string()];
                    let matches =
                        generate_playlists::subcommand().try_get_matches_from(arguments)?;
                    generate_playlists::main(connection, &matches, &progress_bar)
                        .await
                        .map(|()| None)
                })
            },
        );

        Ok(true)
    }

    /// Import oxyromon-metadata annotation files, or directories of them: the
    /// per-release languages and refresh rates DAT names don't carry. A file
    /// goes to the system its name gives, and entries match ROMs by SHA1, so
    /// DAT renames leave them matching.
    async fn import_metadata(
        &self,
        ctx: &Context<'_>,
        paths: Vec<String>,
        force: Option<bool>,
    ) -> Result<bool> {
        log::debug!("mutation::import_metadata({paths:?}, {:?})", force);
        let pool = ctx.data_unchecked::<SqlitePool>().clone();
        let sse_tx = ctx.data_unchecked::<Jobs>().clone();

        spawn_cli_action(
            pool,
            sse_tx,
            "import_metadata",
            "Importing metadata annotations".to_string(),
            "Imported the metadata annotations".to_string(),
            "Failed to import metadata annotations",
            move |connection| {
                Box::pin(async move {
                    let progress_bar = ProgressBar::hidden();
                    let mut arguments: Vec<String> = vec!["import-metadata".to_string()];
                    if force.unwrap_or(false) {
                        arguments.push("--force".to_string());
                    }
                    arguments.extend(paths);
                    let matches = import_metadata::subcommand().try_get_matches_from(arguments)?;
                    import_metadata::main(connection, &matches, &progress_bar)
                        .await
                        .map(|()| None)
                })
            },
        );

        Ok(true)
    }

    /// Purge the selected categories of ROM files: missing, orphan, trashed,
    /// and foreign.
    /// Purge the files and records the `purgePlan` of the same selection
    /// lists. `reviewed` is that plan's fingerprint: when anything it lists
    /// changed since, or would join it, the job fails and nothing is purged.
    async fn purge_roms(
        &self,
        ctx: &Context<'_>,
        missing: bool,
        orphan: bool,
        trash: bool,
        foreign: bool,
        reviewed: String,
    ) -> Result<bool> {
        log::debug!(
            "mutation::purge_roms({}, {}, {}, {})",
            missing,
            orphan,
            trash,
            foreign
        );
        if !(missing || orphan || trash || foreign) {
            return Err(async_graphql::Error::new("No ROM files selected to purge"));
        }
        let pool = ctx.data_unchecked::<SqlitePool>().clone();
        let sse_tx = ctx.data_unchecked::<Jobs>().clone();

        spawn_cli_action(
            pool,
            sse_tx,
            "purge_roms",
            "Purging ROM files".to_string(),
            "Purged ROM files".to_string(),
            "Failed to purge ROM files",
            move |connection| {
                Box::pin(async move {
                    let progress_bar = ProgressBar::hidden();
                    let mut arguments: Vec<String> = vec!["purge-roms".to_string()];
                    if missing {
                        arguments.push("-m".to_string());
                    }
                    if orphan {
                        arguments.push("-o".to_string());
                    }
                    if trash {
                        arguments.push("-t".to_string());
                    }
                    if foreign {
                        arguments.push("-f".to_string());
                    }
                    arguments.extend(["-y".to_string(), format!("--reviewed={reviewed}")]);
                    let matches = purge_roms::subcommand().try_get_matches_from(arguments)?;
                    purge_roms::main(connection, &matches, &progress_bar)
                        .await
                        .map(|()| None)
                })
            },
        );

        Ok(true)
    }

    /// Compact every system's ORE store, dropping what no game uses; with
    /// `recompress`, pack every group again.
    async fn compact_roms(&self, ctx: &Context<'_>, recompress: bool) -> Result<bool> {
        log::debug!("mutation::compact_roms({})", recompress);
        let pool = ctx.data_unchecked::<SqlitePool>().clone();
        let sse_tx = ctx.data_unchecked::<Jobs>().clone();

        spawn_cli_action(
            pool,
            sse_tx,
            "compact_roms",
            "Compacting ORE stores".to_string(),
            "Compacted ORE stores".to_string(),
            "Failed to compact ORE stores",
            move |connection| {
                Box::pin(async move {
                    let progress_bar = ProgressBar::hidden();
                    let mut arguments = vec!["compact-roms".to_string(), "-a".to_string()];
                    if recompress {
                        arguments.push("-r".to_string());
                    }
                    let matches = compact_roms::subcommand().try_get_matches_from(arguments)?;
                    compact_roms::main(connection, &matches, &progress_bar)
                        .await
                        .map(|()| None)
                })
            },
        );

        Ok(true)
    }

    /// Convert the ROM files of the given system to the given format.
    /// Each converted file is integrity-checked and the conversion reverted
    /// on failure unless `no_check` is true.
    async fn convert_roms(
        &self,
        ctx: &Context<'_>,
        system_id: i64,
        format: String,
        #[graphql(default = false)] no_check: bool,
    ) -> Result<bool> {
        log::debug!(
            "mutation::convert_roms({}, {:?}, no_check={})",
            system_id,
            format,
            no_check
        );
        let pool = ctx.data_unchecked::<SqlitePool>().clone();
        let sse_tx = ctx.data_unchecked::<Jobs>().clone();
        let mut connection = acquire_connection(&pool).await?;

        let Some(system) = find_system_by_id_opt(&mut connection, system_id).await else {
            return Err(system_not_found(system_id));
        };
        if !convert_roms::ALL_FORMATS.contains(&format.as_str()) {
            return Err(async_graphql::Error::new(format!(
                "Unsupported format '{}'; expected one of {}",
                format,
                convert_roms::ALL_FORMATS.join(", ")
            )));
        }
        if !convert_roms::format_supported_for_system(&system, &format) {
            return Err(async_graphql::Error::new(format!(
                "Arcade systems only convert to {}",
                convert_roms::ARCADE_FORMATS.join(" or ")
            )));
        }
        let system_name = system.name;

        let message = format!("Converting the ROMs of '{}' to {}", system_name, format);
        let complete_message = format!("Converted the ROMs of '{}' to {}", system_name, format);

        let converted = complete_message.clone();
        spawn_cli_action(
            pool,
            sse_tx,
            "convert_roms",
            message,
            complete_message,
            "Failed to convert ROMs",
            move |connection| {
                Box::pin(async move {
                    let progress_bar = ProgressBar::hidden();
                    let mut arguments: Vec<String> = vec![
                        "convert-roms".to_string(),
                        "-s".to_string(),
                        system_name,
                        "-f".to_string(),
                        format,
                    ];
                    if no_check {
                        arguments.push("--no-check".to_string());
                    }
                    let matches = convert_roms::subcommand().try_get_matches_from(arguments)?;
                    let mut report = convert_roms::report::Report::weighing();
                    convert_roms::convert(connection, &matches, &progress_bar, &mut report).await?;
                    Ok(Some(report.event(&converted)))
                })
            },
        );

        Ok(true)
    }

    /// Purge every IRD (JB folder) game of one system.
    async fn purge_irds(&self, ctx: &Context<'_>, system_id: i64) -> Result<bool> {
        log::debug!("mutation::purge_irds({})", system_id);
        let pool = ctx.data_unchecked::<SqlitePool>().clone();
        let sse_tx = ctx.data_unchecked::<Jobs>().clone();
        let mut connection = acquire_connection(&pool).await?;
        let system_name = match find_system_by_id_opt(&mut connection, system_id).await {
            Some(system) => system.name,
            None => return Err(system_not_found(system_id)),
        };

        let message = format!("Purging the IRDs of '{}'", system_name);
        let complete_message = format!("Purged the IRDs of '{}'", system_name);

        spawn_cli_action(
            pool,
            sse_tx,
            "purge_irds",
            message,
            complete_message,
            "Failed to purge IRDs",
            move |connection| {
                Box::pin(async move {
                    let progress_bar = ProgressBar::hidden();
                    let arguments = vec![
                        "purge-irds".to_string(),
                        "--system".to_string(),
                        system_name,
                    ];
                    let matches = purge_irds::subcommand().try_get_matches_from(arguments)?;
                    purge_irds::main(connection, &matches, &progress_bar)
                        .await
                        .map(|()| None)
                })
            },
        );

        Ok(true)
    }
}

#[cfg(test)]
mod tests;
