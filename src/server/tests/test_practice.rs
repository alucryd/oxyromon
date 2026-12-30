use super::*;
use crate::database::find_romfiles;
use crate::test_support::TestEnv;

/// The welcome screen's practice files do what it says: the renamed dump is
/// added under its game's name, where the page said, and the other is not.
#[tokio::test]
async fn test() {
    let mut env = TestEnv::new().await;
    let practice = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("frontend/practice");
    env.run(&[
        "import-dats",
        practice.join("practice.dat").to_str().unwrap(),
    ])
    .await
    .unwrap();
    let system = env.system().await;
    assert_eq!(system.name, "Practice - Fictional Handheld");

    let (sse_tx, _) = broadcast::channel::<SseMessage>(100);
    let loader = StoreIndexLoader::new(env.pool.clone());
    let schema = build_schema(env.pool.clone(), sse_tx, loader);
    let query = format!("{{ systemDirectory(systemId: {}) }}", system.id);
    let response = schema.execute(query).await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let directory = response.data.into_json().unwrap()["systemDirectory"].clone();
    let directory = PathBuf::from(directory.as_str().unwrap());

    let state = app_state(&env);
    for (name, message) in [
        ("dump_01.rom", "Imported \"Signal Lake (USA)\"."),
        ("unknown.rom", "No match for unknown.rom. Nothing added."),
    ] {
        let data = std::fs::read(practice.join(name)).unwrap();
        let (_, finished) = upload_rom_to(&state, name, &data, &[]).await;
        assert_eq!(finished["message"], message);
    }
    assert!(directory.join("Signal Lake (USA).rom").is_file());
    assert_eq!(find_romfiles(&mut env.connection).await.len(), 1);
}
