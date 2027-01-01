use super::*;

#[tokio::test]
async fn renamed_cartridge() {
    let mut env = TestEnv::with_dat("Test System (20261114) (Game Boy).dat").await;
    let path = env.tmp_directory.join("unknown");
    std::fs::copy(env.fixture_source("Test Game (USA, Europe).gb"), &path).unwrap();
    let text = identify(&mut env, &path, false).await;
    for fact in [
        "GB (signature)",
        "Title: TEST GAME",
        "CRC32: f5bf02ce",
        "MD5: 0f09ff2f88b346516ce4f2e399518708",
        "SHA-1: bc75108c798b3e9574f17bd4bc642473f28510dd",
        "Test System (Game Boy) / Test Game (USA, Europe) / Test Game (USA, Europe).gb",
    ] {
        assert!(text.contains(fact), "{text}");
    }
    assert!(
        identify_roms(&mut env.connection, 32768, "f5bf02ce", "wrong", "wrong")
            .await
            .unwrap()
            .is_empty()
    );
    assert!(path.exists());
    assert!(env.romfiles().await.is_empty());
}
