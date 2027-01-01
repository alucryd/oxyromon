//! GraphQL client and typed query/mutation helpers.
//!
//! Queries POST to the same-origin `/graphql` endpoint served by the Axum
//! backend. Data-loading helpers take `AppState` and publish what they fetch
//! into its source signals; deriving the filtered and paginated views from
//! those is the job of the memos in `state.rs`.

use std::ops::ControlFlow;

use gloo_net::http::Request;
use leptos::prelude::*;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use crate::model::{
    ConversionPlan, Game, GameSizes, Info, LibraryStats, NotificationKind, OreDetails, PurgePlan,
    PurgeSelection, Rom, Setting, SortPlan, SortPreview, SortRegions, System, SystemDetails,
    SystemGameCounts,
};
use crate::notify::{Notifier, push_notification};
use crate::state::AppState;

/// The shape every GraphQL response arrives in.
#[derive(Deserialize)]
struct GraphQlResponse<T> {
    data: Option<T>,
    #[serde(default)]
    errors: Vec<GraphQlError>,
}

#[derive(Deserialize)]
struct GraphQlError {
    message: String,
}

/// POST a GraphQL document and deserialize its `data` into `T`.
///
/// `T` is the caller's own struct rather than a `serde_json::Value`, so the
/// body is parsed exactly once. Going through `Value` meant allocating the
/// whole response as a tree and then walking it again to build the real types,
/// which for a large system is several megabytes of pointless work.
async fn graphql<T: DeserializeOwned>(query: &str, variables: Value) -> Result<T, String> {
    let body = json!({ "query": query, "variables": variables });
    let response = Request::post("/graphql")
        .json(&body)
        .map_err(|e| e.to_string())?
        .send()
        .await
        .map_err(|e| e.to_string())?;
    // A failure the server did not answer in GraphQL, a crash or a proxy's
    // error page, is told by its status rather than as unparsable JSON.
    if !response.ok() {
        return Err(format!(
            "the server answered {} {}",
            response.status(),
            response.status_text()
        ));
    }
    let response: GraphQlResponse<T> = response.json().await.map_err(|e| e.to_string())?;
    // Surface the first message rather than the raw errors array, which is what
    // ends up in front of the user.
    if let Some(error) = response.errors.into_iter().next() {
        return Err(error.message);
    }
    response
        .data
        .ok_or_else(|| "the response contained no data".to_string())
}

/// Log a failed request and tell the user about it.
///
/// Without this the UI silently renders empty tables when the backend is
/// unreachable or a query fails.
pub fn report_error(notifier: Notifier, action: &str, error: &str) {
    leptos::logging::error!("{action}: {error}");
    push_notification(
        notifier,
        format!("{action} failed: {error}"),
        NotificationKind::Error,
    );
}

pub async fn get_info() -> Result<Info, String> {
    let query = r#"{
        version
        dependencies { name version }
        systemCount
        gameCount
        romCount
    }"#;
    graphql(query, Value::Null).await
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SystemSettingsData {
    system_settings: Vec<Setting>,
}

#[derive(Deserialize)]
struct SettingsData {
    settings: Vec<Setting>,
}

pub async fn get_raw_settings(system_id: Option<i64>) -> Result<Vec<Setting>, String> {
    match system_id {
        Some(id) => {
            let query = format!(
                "{{ systemSettings(systemId: {}) {{ key value systemId }} }}",
                id
            );
            let data: SystemSettingsData = graphql(&query, Value::Null).await?;
            Ok(data.system_settings)
        }
        None => {
            let query = "{ settings { key value systemId } }";
            let data: SettingsData = graphql(query, Value::Null).await?;
            Ok(data.settings)
        }
    }
}

#[derive(Deserialize)]
struct SystemsData {
    systems: Vec<System>,
}

pub async fn fetch_systems(notifier: Notifier) -> Option<Vec<System>> {
    let query = r#"{
        systems { id name description completion merging arcade custom gamesComplete gamesTotal }
    }"#;
    match graphql::<SystemsData>(query, Value::Null).await {
        Ok(data) => Some(data.systems),
        Err(e) => {
            report_error(notifier, "Loading systems", &e);
            None
        }
    }
}

#[derive(Deserialize)]
struct GamesData {
    games: Vec<Game>,
}

/// How many games to ask for at a time.
///
/// Big enough that a console system arrives in one request, small enough that
/// an arcade set starts appearing almost immediately. The per request overhead
/// is about two milliseconds, so the extra round trips cost nothing next to
/// the wait they remove.
const GAMES_CHUNK: i64 = 10_000;

async fn fetch_games_chunk(
    notifier: Notifier,
    system_id: i64,
    offset: i64,
    limit: i64,
) -> Option<Vec<Game>> {
    let query = format!(
        "{{ games(systemId: {system_id}, offset: {offset}, limit: {limit}) \
         {{ id name description completion sorting }} }}"
    );
    match graphql::<GamesData>(&query, Value::Null).await {
        Ok(data) => {
            let mut games = data.games;
            for game in &mut games {
                game.name_lower = game.name.to_lowercase();
            }
            Some(games)
        }
        Err(e) => {
            report_error(notifier, "Loading games", &e);
            None
        }
    }
}

/// Fetch a system's games a chunk at a time, handing each one to `receive` as
/// it lands so the list can be browsed while the rest is still coming.
///
/// `receive` returns [`ControlFlow::Break`] to abandon the rest, which is how
/// the caller drops a stream whose system is no longer selected.
/// Returns false when a request failed, so a failed load can offer a retry.
pub async fn stream_games(
    notifier: Notifier,
    system_id: i64,
    mut receive: impl FnMut(Vec<Game>) -> ControlFlow<()>,
) -> bool {
    if system_id < 0 {
        return true;
    }
    let mut offset = 0;
    loop {
        let Some(chunk) = fetch_games_chunk(notifier, system_id, offset, GAMES_CHUNK).await else {
            return false;
        };
        let received = chunk.len() as i64;
        if receive(chunk).is_break() {
            return true;
        }
        // A short chunk means we reached the end.
        if received < GAMES_CHUNK {
            return true;
        }
        offset += received;
    }
}

#[derive(Deserialize)]
struct RomsData {
    roms: Vec<Rom>,
}

/// Fetch the roms of a game, or nothing when no game or system is selected.
pub async fn fetch_roms(notifier: Notifier, game_id: i64, system_id: i64) -> Option<Vec<Rom>> {
    if game_id < 0 || system_id < 0 {
        return Some(Vec::new());
    }
    let query = format!(
        "{{ roms(gameId: {}) {{ id name size crc md5 sha1 romfile {{ id path serverPath size }} ignored(systemId: {}) }} }}",
        game_id, system_id
    );
    match graphql::<RomsData>(&query, Value::Null).await {
        Ok(data) => Some(data.roms),
        Err(e) => {
            report_error(notifier, "Loading ROMs", &e);
            None
        }
    }
}

/// The roms of one game, for its info modal: the same rows the ROMs panel
/// shows, for a game that may not be the selected one, and without the
/// `ignored` flag, which needs the system and belongs to the lists anyway.
pub async fn fetch_game_roms(game_id: i64) -> Result<Vec<Rom>, String> {
    let query = format!(
        "{{ roms(gameId: {}) {{ id name size crc md5 sha1 romfile {{ id path size }} }} }}",
        game_id
    );
    graphql::<RomsData>(&query, Value::Null)
        .await
        .map(|data| data.roms)
}

/// Fetch the whole library's figures for the statistics card.
pub async fn fetch_library_stats(notifier: Notifier) -> LibraryStats {
    #[derive(Deserialize)]
    struct Data {
        #[serde(rename = "libraryStats")]
        stats: LibraryStats,
    }
    let query = "{ libraryStats { systems games gamesComplete gamesIncomplete gamesIgnored roms romfiles patches totalOriginalSize oneRegionOriginalSize totalActualSize oneRegionActualSize storeDedupSaved storeParityCost } }";
    match graphql::<Data>(query, Value::Null).await {
        Ok(data) => data.stats,
        Err(e) => {
            report_error(notifier, "Loading statistics", &e);
            LibraryStats::default()
        }
    }
}

/// How many games of each system are complete, incomplete, wanted and ignored.
pub async fn fetch_game_counts() -> Result<Vec<SystemGameCounts>, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Data {
        game_counts: Vec<SystemGameCounts>,
    }
    let query = "{ gameCounts { systemId complete incomplete wanted ignored } }";
    let data: Data = graphql(query, Value::Null).await?;
    Ok(data.game_counts)
}

/// Everything the system info modal shows, in one request: the counts the
/// row already had, the DAT, the four sizes, and the store beneath it.
///
/// The query text is pinned verbatim by `src/server/tests/test_info_fields.rs`
/// against the live schema — change one, change the other.
pub async fn fetch_system_details(system_id: i64) -> Result<SystemDetails, String> {
    let query = format!(
        "{{ system(systemId: {id}) {{ name version gamesComplete gamesTotal completion }} \
         totalOriginalSize(systemId: {id}) oneRegionOriginalSize(systemId: {id}) \
         totalActualSize(systemId: {id}) oneRegionActualSize(systemId: {id}) \
         systemStore(systemId: {id}) {{ path size dedupSaved parityCost systemDedupSaved systemParityCost systems }} }}",
        id = system_id
    );
    graphql(&query, Value::Null).await
}

/// Where a system's files go. The query text is pinned by
/// `src/server/tests/test_practice.rs`.
pub async fn fetch_system_directory(system_id: i64) -> Result<Option<String>, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Data {
        system_directory: Option<String>,
    }
    let query = format!("{{ systemDirectory(systemId: {system_id}) }}");
    let data: Data = graphql(&query, Value::Null).await?;
    Ok(data.system_directory)
}

/// What the ORE holding a ROM records about itself, for its info modal:
/// none when its file is not an ORE. Its query text is pinned by
/// `src/server/tests/test_ore_details.rs`.
pub async fn fetch_ore_details(rom_id: i64) -> Result<Option<OreDetails>, String> {
    let query = format!(
        "{{ oreDetails(romId: {rom_id}) {{ tool media platform fileName profile codec level \
         groupSize chunker size fileSize records store fileIndex decryptPolicy ticket \
         areas {{ kind count bytes codec keyreq }} ledger {{ id bytes verified }} \
         identity {{ view algo value }} outdated }} }}"
    );
    #[derive(Deserialize)]
    struct Data {
        #[serde(rename = "oreDetails")]
        details: Option<OreDetails>,
    }
    graphql::<Data>(&query, Value::Null)
        .await
        .map(|data| data.details)
}

/// What one game weighs, for its info modal: the DAT's figure, the disk's,
/// and the three an ORE adds. The store's index is read server-side only
/// when the question needs it. Its query text is pinned by
/// `src/server/tests/test_info_fields.rs`.
pub async fn fetch_game_sizes(game_id: i64) -> Result<GameSizes, String> {
    let query = format!(
        "{{ gameSizes(gameId: {id}) {{ originalSize actualSize oreOwn oreShare oreStandalone }} }}",
        id = game_id
    );
    #[derive(Deserialize)]
    struct Data {
        #[serde(rename = "gameSizes")]
        sizes: GameSizes,
    }
    graphql::<Data>(&query, Value::Null)
        .await
        .map(|data| data.sizes)
}

fn system_id_var(system_id: Option<i64>) -> Value {
    match system_id {
        Some(id) => json!(id),
        None => Value::Null,
    }
}

pub async fn add_to_list(key: &str, value: &str, system_id: Option<i64>) -> Result<(), String> {
    let mutation = r#"mutation AddToList($key: String!, $value: String!, $systemId: Int) {
        addToList(key: $key, value: $value, systemId: $systemId)
    }"#;
    graphql(
        mutation,
        json!({ "key": key, "value": value, "systemId": system_id_var(system_id) }),
    )
    .await
    .map(|_: serde::de::IgnoredAny| ())
}

pub async fn remove_from_list(
    key: &str,
    value: &str,
    system_id: Option<i64>,
) -> Result<(), String> {
    let mutation = r#"mutation RemoveFromList($key: String!, $value: String!, $systemId: Int) {
        removeFromList(key: $key, value: $value, systemId: $systemId)
    }"#;
    graphql(
        mutation,
        json!({ "key": key, "value": value, "systemId": system_id_var(system_id) }),
    )
    .await
    .map(|_: serde::de::IgnoredAny| ())
}

pub async fn set_bool(key: &str, value: bool, system_id: Option<i64>) -> Result<(), String> {
    let mutation = r#"mutation SetBool($key: String!, $value: Boolean!, $systemId: Int) {
        setBool(key: $key, value: $value, systemId: $systemId)
    }"#;
    graphql(
        mutation,
        json!({ "key": key, "value": value, "systemId": system_id_var(system_id) }),
    )
    .await
    .map(|_: serde::de::IgnoredAny| ())
}

pub async fn set_game_subfolders(value: &str, system_id: Option<i64>) -> Result<(), String> {
    let mutation = r#"mutation SetGameSubfolders($value: String!, $systemId: Int) {
        setGameSubfolders(value: $value, systemId: $systemId)
    }"#;
    graphql(
        mutation,
        json!({ "value": value, "systemId": system_id_var(system_id) }),
    )
    .await
    .map(|_: serde::de::IgnoredAny| ())
}

pub async fn set_prefer_regions(value: &str, system_id: Option<i64>) -> Result<(), String> {
    let mutation = r#"mutation SetPreferRegions($value: String!, $systemId: Int) {
        setPreferRegions(value: $value, systemId: $systemId)
    }"#;
    graphql(
        mutation,
        json!({ "value": value, "systemId": system_id_var(system_id) }),
    )
    .await
    .map(|_: serde::de::IgnoredAny| ())
}

pub async fn set_prefer_versions(value: &str, system_id: Option<i64>) -> Result<(), String> {
    let mutation = r#"mutation SetPreferVersions($value: String!, $systemId: Int) {
        setPreferVersions(value: $value, systemId: $systemId)
    }"#;
    graphql(
        mutation,
        json!({ "value": value, "systemId": system_id_var(system_id) }),
    )
    .await
    .map(|_: serde::de::IgnoredAny| ())
}

pub async fn set_prefer_format(value: &str, system_id: Option<i64>) -> Result<(), String> {
    let mutation = r#"mutation SetPreferFormat($value: String!, $systemId: Int) {
        setPreferFormat(value: $value, systemId: $systemId)
    }"#;
    graphql(
        mutation,
        json!({ "value": value, "systemId": system_id_var(system_id) }),
    )
    .await
    .map(|_: serde::de::IgnoredAny| ())
}

pub async fn unset_prefer_format(system_id: Option<i64>) -> Result<(), String> {
    let mutation = r#"mutation UnsetPreferFormat($systemId: Int) {
        unsetPreferFormat(systemId: $systemId)
    }"#;
    graphql(mutation, json!({ "systemId": system_id_var(system_id) }))
        .await
        .map(|_: serde::de::IgnoredAny| ())
}

pub async fn set_subfolder_scheme(
    key: &str,
    value: &str,
    system_id: Option<i64>,
) -> Result<(), String> {
    let mutation = r#"mutation SetSubfolderScheme($key: String!, $value: String!, $systemId: Int) {
        setSubfolderScheme(key: $key, value: $value, systemId: $systemId)
    }"#;
    graphql(
        mutation,
        json!({ "key": key, "value": value, "systemId": system_id_var(system_id) }),
    )
    .await
    .map(|_: serde::de::IgnoredAny| ())
}

pub async fn set_ore_compression_algorithm(
    value: &str,
    system_id: Option<i64>,
) -> Result<(), String> {
    let mutation = r#"mutation SetOreCompressionAlgorithm($value: String!, $systemId: Int) {
        setOreCompressionAlgorithm(value: $value, systemId: $systemId)
    }"#;
    graphql(
        mutation,
        json!({ "value": value, "systemId": system_id_var(system_id) }),
    )
    .await
    .map(|_: serde::de::IgnoredAny| ())
}

pub async fn set_ore_profile(value: &str, system_id: Option<i64>) -> Result<(), String> {
    let mutation = r#"mutation SetOreProfile($value: String!, $systemId: Int) {
        setOreProfile(value: $value, systemId: $systemId)
    }"#;
    graphql(
        mutation,
        json!({ "value": value, "systemId": system_id_var(system_id) }),
    )
    .await
    .map(|_: serde::de::IgnoredAny| ())
}

pub async fn set_ore_store_batch(value: &str, system_id: Option<i64>) -> Result<(), String> {
    let mutation = r#"mutation SetOreStoreBatch($value: String!, $systemId: Int) {
        setOreStoreBatch(value: $value, systemId: $systemId)
    }"#;
    graphql(
        mutation,
        json!({ "value": value, "systemId": system_id_var(system_id) }),
    )
    .await
    .map(|_: serde::de::IgnoredAny| ())
}

pub async fn set_ore_store_parity(value: u32, system_id: Option<i64>) -> Result<(), String> {
    let mutation = r#"mutation SetOreStoreParity($value: Int!, $systemId: Int) {
        setOreStoreParity(value: $value, systemId: $systemId)
    }"#;
    graphql(
        mutation,
        json!({ "value": value, "systemId": system_id_var(system_id) }),
    )
    .await
    .map(|_: serde::de::IgnoredAny| ())
}

pub async fn set_directory(key: &str, value: &str, system_id: Option<i64>) -> Result<(), String> {
    let mutation = r#"mutation SetDirectory($key: String!, $value: String!, $systemId: Int) {
        setDirectory(key: $key, value: $value, systemId: $systemId)
    }"#;
    graphql(
        mutation,
        json!({ "key": key, "value": value, "systemId": system_id_var(system_id) }),
    )
    .await
    .map(|_: serde::de::IgnoredAny| ())
}

#[derive(Deserialize)]
struct DownloadableSystemsData {
    #[serde(rename = "downloadableSystems")]
    downloadable_systems: Vec<String>,
}

/// Redump systems the server can fetch: new ones, or with `update`, the ones
/// already imported whose DATs can be refreshed.
pub async fn fetch_downloadable_systems(notifier: Notifier, update: bool) -> Vec<String> {
    let query = r#"query Downloadable($update: Boolean!) {
        downloadableSystems(update: $update)
    }"#;
    match graphql::<DownloadableSystemsData>(query, json!({ "update": update })).await {
        Ok(data) => data.downloadable_systems,
        Err(e) => {
            report_error(notifier, "Loading downloadable systems", &e);
            Vec::new()
        }
    }
}

/// Hand an action over to the server, reporting a refusal; the work itself
/// reports over SSE.
///
/// The busy flags the callers set stay up until the server reports the action
/// finished (see `on_finished` in `sse.rs`), so that a menu stays out of reach
/// for as long as it runs; only a refused request clears one here.
async fn request_action(
    state: AppState,
    label: &str,
    mutation: &str,
    variables: serde_json::Value,
) -> Result<(), String> {
    graphql::<serde::de::IgnoredAny>(mutation, variables)
        .await
        .map(|_| ())
        .inspect_err(|e| report_error(state.notifier, label, e))
}

/// Ask the server to fetch and import the named systems' DATs.
pub async fn download_dats(state: AppState, systems: Vec<String>) -> bool {
    let mutation = r#"mutation DownloadDats($systems: [String!]!) {
        downloadDats(systems: $systems)
    }"#;
    request_action(
        state,
        "Downloading DATs",
        mutation,
        json!({ "systems": systems }),
    )
    .await
    .is_ok()
}

pub async fn purge_system(state: AppState, system_id: i64) {
    state.purging_system_id.set(system_id);
    let mutation = r#"mutation PurgeSystem($systemId: Int!) {
        purgeSystem(systemId: $systemId)
    }"#;
    let variables = json!({ "systemId": system_id });
    if request_action(state, "Purging the system", mutation, variables)
        .await
        .is_err()
    {
        state.purging_system_id.set(-1);
    }
}

/// Where sorting one system, or all of them, would move files now.
pub async fn fetch_sort_plan(system_id: Option<i64>) -> Result<SortPlan, String> {
    let query = r#"query SortPlan($systemId: Int) {
        sortPlan(systemId: $systemId) {
            fingerprint
            systems {
                name unchanged changedGames cloneStubs
                moves { release from to destination copy restored why sharedWith { name why } }
            }
        }
    }"#;
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Data {
        sort_plan: SortPlan,
    }
    let data: Data = graphql(query, json!({ "systemId": system_id })).await?;
    Ok(data.sort_plan)
}

/// What the preferences, or the regions `proposed` for them, do to one title:
/// the one of the game `game_id`, or one the server picks.
pub async fn fetch_sort_preview(
    system_id: Option<i64>,
    game_id: Option<i64>,
    proposed: Option<SortRegions>,
) -> Result<SortPreview, String> {
    let query = r#"query SortPreview($systemId: Int, $gameId: Int, $proposed: SortRegions) {
        sortPreview(systemId: $systemId, gameId: $gameId, proposed: $proposed) {
            ungrouped
            example { system releases { id name owned destination why } }
        }
    }"#;
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Data {
        sort_preview: SortPreview,
    }
    let variables = json!({ "systemId": system_id, "gameId": game_id, "proposed": proposed });
    let data: Data = graphql(query, variables).await?;
    Ok(data.sort_preview)
}

/// Replaces both region lists of a system, or the global ones.
pub async fn set_sort_regions(regions: &SortRegions, system_id: Option<i64>) -> Result<(), String> {
    let mutation = r#"mutation SetSortRegions($regions: SortRegions!, $systemId: Int) {
        setSortRegions(regions: $regions, systemId: $systemId)
    }"#;
    let variables = json!({ "regions": regions, "systemId": system_id });
    graphql::<Value>(mutation, variables).await.map(|_| ())
}

/// Has a system follow the global value of a setting again.
pub async fn inherit_setting(key: &str, system_id: i64) -> Result<(), String> {
    let mutation = r#"mutation InheritSetting($key: String!, $systemId: Int!) {
        inheritSetting(key: $key, systemId: $systemId)
    }"#;
    graphql::<Value>(mutation, json!({ "key": key, "systemId": system_id }))
        .await
        .map(|_| ())
}

/// Ask the server to sort the ROMs of one system, or of all, as the plan
/// `reviewed` is the fingerprint of says.
pub async fn sort_roms(
    state: AppState,
    system_id: Option<i64>,
    reviewed: String,
) -> Result<(), String> {
    state.sorting_system_id.set(system_id.unwrap_or(-2));
    let mutation = r#"mutation SortRoms($systemId: Int, $reviewed: String!) {
        sortRoms(systemId: $systemId, reviewed: $reviewed)
    }"#;
    let variables = json!({ "systemId": system_id, "reviewed": reviewed });
    request_action(state, "Sorting ROMs", mutation, variables)
        .await
        .inspect_err(|_| state.sorting_system_id.set(-1))
}

/// What one system's files weigh on disk.
pub async fn fetch_actual_size(system_id: i64) -> Result<i64, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Data {
        total_actual_size: i64,
    }
    let query = "query ActualSize($systemId: Int!) { totalActualSize(systemId: $systemId) }";
    let data: Data = graphql(query, json!({ "systemId": system_id })).await?;
    Ok(data.total_actual_size)
}

/// Ask the server to check the integrity of one system's ROMs, or of all
/// systems without an id.
pub async fn check_roms(
    state: AppState,
    system_id: Option<i64>,
    report_only: bool,
) -> Result<(), String> {
    state.checking_system_id.set(system_id.unwrap_or(-2));
    let mutation = r#"mutation CheckRoms($systemId: Int, $reportOnly: Boolean!) {
        checkRoms(systemId: $systemId, reportOnly: $reportOnly)
    }"#;
    let variables = json!({ "systemId": system_id, "reportOnly": report_only });
    request_action(state, "Checking ROMs", mutation, variables)
        .await
        .inspect_err(|_| state.checking_system_id.set(-1))
}

/// Ask the server to purge every IRD (JB folder) game of one system.
pub async fn purge_irds(state: AppState, system_id: i64) {
    state.purging_irds_system_id.set(system_id);
    let mutation = r#"mutation PurgeIrds($systemId: Int!) {
        purgeIrds(systemId: $systemId)
    }"#;
    let variables = json!({ "systemId": system_id });
    if request_action(state, "Purging the IRDs", mutation, variables)
        .await
        .is_err()
    {
        state.purging_irds_system_id.set(-1);
    }
}

/// Ask the server to move the files of one game to its system's Trash.
pub async fn purge_game(state: AppState, game_id: i64) {
    state.purging_game_id.set(game_id);
    let mutation = r#"mutation PurgeGames($gameIds: [Int!]!) {
        purgeGames(gameIds: $gameIds)
    }"#;
    let variables = json!({ "gameIds": [game_id] });
    if request_action(state, "Purging the game", mutation, variables)
        .await
        .is_err()
    {
        state.purging_game_id.set(-1);
    }
}

/// Ask the server to generate M3U playlists for every system.
pub async fn generate_playlists(state: AppState) {
    state.generating_playlists.set(true);
    let mutation = r#"mutation GeneratePlaylists {
        generatePlaylists
    }"#;
    if request_action(state, "Generating playlists", mutation, json!({}))
        .await
        .is_err()
    {
        state.generating_playlists.set(false);
    }
}

/// What purging the selected categories of ROM files would delete now.
pub async fn fetch_purge_plan(selection: PurgeSelection) -> Result<PurgePlan, String> {
    let query = r#"query PurgePlan($missing: Boolean!, $orphan: Boolean!, $trash: Boolean!, $foreign: Boolean!) {
        purgePlan(missing: $missing, orphan: $orphan, trash: $trash, foreign: $foreign) {
            fingerprint
            candidates { reason root path size }
        }
    }"#;
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Data {
        purge_plan: PurgePlan,
    }
    let data: Data = graphql(query, json!(selection)).await?;
    Ok(data.purge_plan)
}

/// Ask the server to purge the files of the plan `reviewed` is the
/// fingerprint of, and no other.
pub async fn purge_roms(
    state: AppState,
    selection: PurgeSelection,
    reviewed: String,
) -> Result<(), String> {
    let mutation = r#"mutation PurgeRoms($missing: Boolean!, $orphan: Boolean!, $trash: Boolean!, $foreign: Boolean!, $reviewed: String!) {
        purgeRoms(missing: $missing, orphan: $orphan, trash: $trash, foreign: $foreign, reviewed: $reviewed)
    }"#;
    let mut variables = json!(selection);
    variables["reviewed"] = json!(reviewed);
    state.purge_roms_error.set(None);
    state.purging_roms.set(true);
    request_action(state, "Purging ROM files", mutation, variables)
        .await
        .inspect_err(|e| {
            state.purge_roms_error.set(Some(e.clone()));
            state.purging_roms.set(false);
        })
}

/// What converting a system would find, by target format.
pub async fn fetch_conversion_plan(system_id: i64) -> Result<ConversionPlan, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Data {
        conversion_plan: ConversionPlan,
    }
    let query = r#"query ConversionPlan($systemId: Int!) {
        conversionPlan(systemId: $systemId) {
            directory incomplete largest
            current { format games }
            targets { format convertible already unsupported }
        }
    }"#;
    let data: Data = graphql(query, json!({ "systemId": system_id })).await?;
    Ok(data.conversion_plan)
}

/// The formats a system can be exported to.
pub async fn fetch_export_formats(system_id: i64) -> Result<Vec<String>, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Data {
        export_formats: Vec<String>,
    }
    let query = "query ExportFormats($systemId: Int!) { exportFormats(systemId: $systemId) }";
    let data: Data = graphql(query, json!({ "systemId": system_id })).await?;
    Ok(data.export_formats)
}

/// The command that exports a system, or one of its games, quoted for `shell`.
pub async fn fetch_export_command(
    system_id: i64,
    game_id: Option<i64>,
    format: String,
    directory: String,
    shell: String,
) -> Result<String, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Data {
        export_command: String,
    }
    let query = r#"query ExportCommand($systemId: Int!, $gameId: Int, $format: String!, $directory: String!, $shell: Shell!) {
        exportCommand(systemId: $systemId, gameId: $gameId, format: $format, directory: $directory, shell: $shell)
    }"#;
    let variables = json!({
        "systemId": system_id, "gameId": game_id, "format": format,
        "directory": directory, "shell": shell,
    });
    let data: Data = graphql(query, variables).await?;
    Ok(data.export_command)
}

/// Ask the server to convert the ROM files of one system to a format.
pub async fn convert_roms(state: AppState, system_id: i64, format: String) -> Result<(), String> {
    let mutation = r#"mutation ConvertRoms($systemId: Int!, $format: String!) {
        convertRoms(systemId: $systemId, format: $format)
    }"#;
    let variables = json!({ "systemId": system_id, "format": format });
    request_action(state, "Converting the ROM files", mutation, variables).await
}

pub async fn identify(rom_id: i64) -> Result<String, String> {
    let query = format!("{{ identify(romId: {rom_id}) }}");
    graphql::<crate::model::Identification>(&query, Value::Null)
        .await
        .map(|data| data.identify.join("\n"))
}
