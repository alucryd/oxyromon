//! The ORE details the ROM info modal asks lazily through `oreDetails`, with
//! the query text the web sends, which `frontend/src/api.rs` keeps the same.

use super::*;
use crate::config::{set_bool, set_string};
use crate::test_support::TestEnv;

const QUERY: &str = "{ oreDetails(romId: 1) { tool media platform fileName profile codec level \
    groupSize chunker size fileSize records store fileIndex decryptPolicy ticket \
    areas { kind count bytes codec keyreq } ledger { id bytes verified } \
    identity { view algo value } outdated } }";

#[tokio::test]
async fn test() {
    // given a Game Boy game
    let mut env = TestEnv::with_dat("Test System (20261114) (Game Boy).dat").await;
    let romfile_path = env.fixture("Test Game (USA, Europe).gb").await;
    env.import_roms(&[&romfile_path]).await;
    let schema = |env: &TestEnv| {
        let (sse_tx, _) = broadcast::channel::<SseMessage>(100);
        build_schema(
            env.pool.clone(),
            sse_tx,
            StoreIndexLoader::new(env.pool.clone()),
        )
    };

    // when its file is not an ORE, there is nothing to tell
    let response = schema(&env).execute(QUERY).await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    assert!(response.data.into_json().unwrap()["oreDetails"].is_null());

    // and once it is one, written before the system asked for a store and
    // the archive profile
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    let system = env.system().await;
    set_bool(&mut env.connection, "ORE_STORE", true, Some(system.id)).await;
    set_string(
        &mut env.connection,
        "ORE_PROFILE",
        "archive",
        Some(system.id),
    )
    .await;
    let response = schema(&env).execute(QUERY).await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);

    // then it tells what it is, and what rebuilding it would change
    let data = response.data.into_json().unwrap();
    let details = &data["oreDetails"];
    assert_eq!(details["platform"], "gb");
    assert_eq!(details["media"], "cartridge");
    assert_eq!(details["fileName"], "Test Game (USA, Europe).gb");
    assert_eq!(details["profile"], "stream");
    assert!(details["store"].is_null());
    assert_eq!(details["areas"][0]["kind"], "raw");
    assert_eq!(details["identity"][3]["algo"], "crc-32");
    assert_eq!(
        details["outdated"],
        serde_json::json!([
            "Standalone, but the system keeps a store",
            "Written with the stream profile, the system asks for archive",
        ])
    );
}
