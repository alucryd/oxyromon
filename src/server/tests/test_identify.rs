use super::*;

#[tokio::test]
async fn identify_stored_file() {
    let mut env = TestEnv::with_dat("Test System (20261114) (Game Boy).dat").await;
    let path = env.fixture("Test Game (USA, Europe).gb").await;
    env.import_roms(&[&path]).await;
    env.run(&["convert-roms", "-f", "ORE", "-a"]).await.unwrap();
    let (tx, _) = broadcast::channel::<SseMessage>(100);
    let schema = build_schema(
        env.pool.clone(),
        tx,
        StoreIndexLoader::new(env.pool.clone()),
    );
    let response = schema.execute("{ identify(romId: 1) }").await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let data = response.data.into_json().unwrap();
    assert!(
        data["identify"].to_string().contains("gb cartridge"),
        "{data}"
    );
}
