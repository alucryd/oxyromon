use super::*;
use crate::test_support::TestEnv;

/// An upload is only said to be imported when a ROM was added.
#[tokio::test]
async fn test_upload_rom_outcome() {
    // given
    let mut env = TestEnv::with_dat("Test System (20200721).dat").await;
    let system = env.system().await;
    let rom = std::fs::read(env.fixture_source("Test Game (USA, Europe).rom")).unwrap();
    let state = app_state(&env);

    for (name, data, event, status, outcome, message) in [
        (
            "unknown.rom",
            b"unknown".as_slice(),
            "import_rom_complete",
            "skipped",
            "unmatched",
            "No match for unknown.rom. Nothing added.",
        ),
        (
            "renamed.rom",
            &rom,
            "import_rom_complete",
            "completed",
            "added",
            "Imported \"Test Game (USA, Europe)\".",
        ),
        (
            "again.rom",
            &rom,
            "import_rom_complete",
            "skipped",
            "present",
            "again.rom is already in the library. Nothing added.",
        ),
        (
            "empty.rom",
            b"",
            "import_rom_error",
            "failed",
            "failed",
            "empty.rom: the file is empty. Nothing added.",
        ),
    ] {
        // when
        let (result, finished) = upload_rom_to(&state, name, data, &[]).await;

        // then
        assert_eq!(result.event, event, "{name}");
        assert_eq!(finished["status"], status, "{name}");
        assert_eq!(finished["message"], message);
        assert_eq!(finished["import"][outcome], 1, "{name}");
        assert_eq!(finished["import"]["files"][0]["name"], name);
        let games = finished["import"]["games"].as_array().unwrap();
        assert_eq!(games.len(), usize::from(outcome == "added"), "{name}");
        if let [game] = games.as_slice() {
            assert_eq!(game["system_id"], system.id);
        }
    }
    assert_eq!(env.romfiles().await.len(), 1);
}
