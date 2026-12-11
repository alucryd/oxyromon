//! The statistics card over two systems grouped into one store: the
//! store's figures counted once, and its index read once for the request.

use super::*;
use crate::database::find_romfiles;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a base system with two subsystems grouped in its directory,
    // a Wii U disc under one and its eShop update under the other, both
    // thin OREs of the one store
    let mut env = TestEnv::new().await;
    env.import_dats(&[
        "Test System (20200721).dat",
        "Test System (20261025) (WUD).dat",
        "Test System (20261025) (CDN).dat",
    ])
    .await;
    let systems = find_systems(&mut env.connection).await;
    let base = systems.iter().find(|s| s.name == "Test System").unwrap();
    crate::config::set_bool(&mut env.connection, "ORE_STORE", true, Some(base.id)).await;
    let disc = env.fixture("Test Game (USA).wud").await;
    env.run(&["import-roms", disc.to_str().unwrap()])
        .await
        .unwrap();
    let update = env.fixture("Test Game (USA) (Update)").await;
    env.run(&["import-roms", update.to_str().unwrap()])
        .await
        .unwrap();
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();

    // when the card asks
    let loader = StoreIndexLoader::new(env.pool.clone());
    let (sse_tx, _) = broadcast::channel::<SseMessage>(100);
    let schema = build_schema(env.pool.clone(), sse_tx, loader.clone());
    let response = schema
        .execute("{ libraryStats { storeDedupSaved storeParityCost } }")
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();

    // then the store's parity is counted once, not once per system: the
    // systems' shares add up to the whole, give or take the envelope
    // headers and the room no game lies in
    let store = env.system_directory(base).await.join(ore_rs::STORE_DIR);
    let stats = ore_rs::store_stats(&store).unwrap();
    let paid = data["libraryStats"]["storeParityCost"].as_i64().unwrap() as u64;
    assert!(
        paid.abs_diff(stats.parity) < stats.parity / 8,
        "{paid} against {}",
        stats.parity
    );
    let saved = data["libraryStats"]["storeDedupSaved"].as_i64().unwrap() as u64;
    assert!(saved.abs_diff(stats.dedup_saved) < 0x400);

    // and the three systems' fields shared one read of the store's index,
    // and one read of each ORE's header between the total, the 1G1R and
    // the savings
    assert_eq!(loader.loads(), 1);
    let ores = find_romfiles(&mut env.connection)
        .await
        .into_iter()
        .filter(|romfile| romfile.path.ends_with(".ore"))
        .count();
    assert!(ores > 0);
    assert_eq!(loader.reads(), ores);

    // when the card asks again, with nothing changed since
    let again = StoreIndexLoader::new(env.pool.clone());
    let (sse_tx, _) = broadcast::channel::<SseMessage>(100);
    let schema = build_schema(env.pool.clone(), sse_tx, again.clone());
    let response = schema
        .execute("{ libraryStats { storeDedupSaved storeParityCost } }")
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);

    // then the same figures come back without reading the index or a
    // header: the sizes were kept, their files and index unchanged
    assert_eq!(response.data.into_json().unwrap(), data);
    assert_eq!(again.loads(), 0);
    assert_eq!(again.reads(), 0);

    // when the store's index is written again, as a commit replaces it
    let index = store.join("store.index");
    let rewritten = store.join("store.index.rewritten");
    std::fs::copy(&index, &rewritten).unwrap();
    std::fs::rename(&rewritten, &index).unwrap();
    let rewrite = StoreIndexLoader::new(env.pool.clone());
    let (sse_tx, _) = broadcast::channel::<SseMessage>(100);
    let schema = build_schema(env.pool.clone(), sse_tx, rewrite.clone());
    let response = schema
        .execute("{ libraryStats { storeDedupSaved storeParityCost } }")
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);

    // then every ORE is weighed again, against the new index
    assert_eq!(response.data.into_json().unwrap(), data);
    assert_eq!(rewrite.loads(), 1);
    assert_eq!(rewrite.reads(), ores);
}
