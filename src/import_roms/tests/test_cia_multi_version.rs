use super::*;
use crate::test_support::{RecordingTerm, TestEnv, snapshot};

#[tokio::test]
async fn newest_tmd_inside_a_cia_determines_completion() {
    let mut env = TestEnv::new().await;
    // The fixture's TMD lists 7926fc67. Only the older version needs
    // 00000000, so the CIA alone should complete the title.
    let dat = env.fixture("Test System (20231024) (CIA).dat").await;
    let xml = std::fs::read_to_string(&dat)
        .unwrap()
        .replace("00000000", "7926fc67")
        .replace(
            "</game>",
            r#"<rom name="tmd.1" size="4660" crc="12345678"/>
            <rom name="00000000" size="1024" crc="87654321"/>
        </game>"#,
        );
    std::fs::write(&dat, xml).unwrap();
    env.run(&["import-dats", dat.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let cia = env.fixture("Test Game (USA, Europe).cia").await;
    let (progress_bar, term) = RecordingTerm::progress_bar();
    env.progress_bar = progress_bar;

    env.import_roms(&[&cia]).await;

    let romfile = env.single_romfile().await;
    assert!(romfile.path.ends_with(".cia"));
    assert!(
        term.contents().contains("Matches \"tmd.2145\""),
        "{}",
        term.contents()
    );
    assert!(!term.contents().contains('⚠'), "{}", term.contents());
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, Completion::Full as i64);

    let files = snapshot(&env.rom_directory);
    // A library imported before the fix can refresh completion in place.
    update_game_completion(&mut env.connection, games[0].id, Completion::Partial).await;
    env.run(&["purge-roms"]).await.unwrap();
    assert_eq!(snapshot(&env.rom_directory), files);
    assert!(!term.contents().contains('⚠'), "{}", term.contents());
    let games = find_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(games[0].completion, Completion::Full as i64);
}
