//! A store's index rewritten after a request loaded it: what the request
//! weighs through the old index is not kept as the new one's.

use super::*;
use crate::config::{set_bool, set_string};
use crate::test_support::TestEnv;
use async_graphql::dataloader::Loader;

#[tokio::test]
async fn test() {
    // given a game's ORE in its system's store
    let mut env = TestEnv::with_dat("Test System (20261114) (Game Boy).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe).gb").await;
    env.import_roms(&[&romfile_path]).await;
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
    let store = env.system_directory(&system).await.join(ore_rs::STORE_DIR);
    let romfile = env.single_romfile().await;
    let ore = env.romfile_path(&romfile);

    // when a request loads the store's index, the index is then rewritten,
    // and the request weighs the ORE through the index it already holds
    let loader = StoreIndexLoader::new(env.pool.clone());
    let first = loader.load(&[system.id]).await.unwrap()[&system.id].clone();
    assert!(first.index().await.is_some());
    let index = store.join("store.index");
    let rewritten = store.join("store.index.rewritten");
    std::fs::copy(&index, &rewritten).unwrap();
    std::fs::rename(&rewritten, &index).unwrap();
    let sizes = first.sizes_for(&store, vec![ore.clone()]).await.unwrap();
    assert!(sizes[0].is_some());

    // then the next request does not take those sizes as the new index's:
    // it reads the ORE again
    let next = StoreIndexLoader::new(env.pool.clone());
    let second = next.load(&[system.id]).await.unwrap()[&system.id].clone();
    let again = second.sizes_for(&store, vec![ore]).await.unwrap();
    assert_eq!(again, sizes);
    assert_eq!(next.reads(), 1);
}
