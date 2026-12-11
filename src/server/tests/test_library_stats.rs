//! The statistics card's library-wide figures, through the query text the
//! web sends: counts, the sizes the systems add up to, and the store
//! figures only once a store exists.

use super::*;
use crate::config::{set_bool, set_string};
use crate::database::create_patch;
use crate::test_support::TestEnv;

/// Verbatim from `frontend/src/api.rs::fetch_library_stats`.
const QUERY: &str = "{ libraryStats { systems games gamesComplete gamesIncomplete gamesIgnored roms romfiles patches totalOriginalSize oneRegionOriginalSize totalActualSize oneRegionActualSize storeDedupSaved storeParityCost } }";

async fn library_stats(env: &TestEnv) -> serde_json::Value {
    let (sse_tx, _) = broadcast::channel::<SseMessage>(100);
    let schema = build_schema(
        env.pool.clone(),
        sse_tx,
        StoreIndexLoader::new(env.pool.clone()),
    );
    let response = schema.execute(QUERY).await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    response.data.into_json().unwrap()["libraryStats"].clone()
}

#[tokio::test]
async fn test() {
    // given a system with its one game imported
    let mut env = TestEnv::with_dat("Test System (20261114) (Game Boy).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe).gb").await;
    let declared = tokio::fs::metadata(&romfile_path).await.unwrap().len() as i64;
    env.import_roms(&[&romfile_path]).await;

    // when the card asks
    let stats = library_stats(&env).await;

    // then it counts the library, weighs it, and has no store to tell of
    assert_eq!(stats["systems"].as_i64().unwrap(), 1);
    assert_eq!(stats["games"].as_i64().unwrap(), 1);
    assert_eq!(stats["gamesComplete"].as_i64().unwrap(), 1);
    assert_eq!(stats["gamesIncomplete"].as_i64().unwrap(), 0);
    assert_eq!(stats["roms"].as_i64().unwrap(), 1);
    assert_eq!(stats["romfiles"].as_i64().unwrap(), 1);
    assert_eq!(stats["gamesIgnored"].as_i64().unwrap(), 0);
    assert_eq!(stats["patches"].as_i64().unwrap(), 0);
    assert_eq!(stats["totalOriginalSize"].as_i64().unwrap(), declared);
    assert_eq!(stats["totalActualSize"].as_i64().unwrap(), declared);
    assert!(stats["storeDedupSaved"].is_null());
    assert!(stats["storeParityCost"].is_null());

    // when the game moves into the system's store
    let system = env.system().await;
    set_bool(&mut env.connection, "ORE_STORE", true, Some(system.id)).await;
    set_string(
        &mut env.connection,
        "ORE_STORE_BATCH",
        "game",
        Some(system.id),
    )
    .await;
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    let stats = library_stats(&env).await;

    // then the store's figures are the system's share of it
    let store = env.system_directory(&system).await.join(ore_rs::STORE_DIR);
    let savings = ore_rs::store_stats(&store).unwrap();
    assert_eq!(stats["storeDedupSaved"].as_i64().unwrap(), 0);
    let parity = stats["storeParityCost"].as_i64().unwrap();
    assert!(parity > 0 && parity <= savings.parity as i64);
    assert!(stats["totalActualSize"].as_i64().unwrap() > 0);

    // when a patch is imported for the game's ROM and sorting ignores it
    let romfile = env.single_romfile().await;
    let rom_id: i64 = sqlx::query_scalar("SELECT id FROM roms WHERE romfile_id = ?")
        .bind(romfile.id)
        .fetch_one(&mut *env.connection)
        .await
        .unwrap();
    create_patch(&mut env.connection, "Test Patch", 0, rom_id, romfile.id).await;
    sqlx::query("UPDATE games SET sorting = 2")
        .execute(&mut *env.connection)
        .await
        .unwrap();
    let stats = library_stats(&env).await;

    // then the patch is counted, and the game moves from the games to the
    // ignored ones
    assert_eq!(stats["patches"].as_i64().unwrap(), 1);
    assert_eq!(stats["gamesIgnored"].as_i64().unwrap(), 1);
    assert_eq!(stats["games"].as_i64().unwrap(), 0);
    assert_eq!(stats["gamesComplete"].as_i64().unwrap(), 0);
}
