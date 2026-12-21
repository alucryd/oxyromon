use super::*;
use crate::test_support::{SyntheticGdiSpec, TestEnv};

#[tokio::test]
async fn test() {
    // given a flat staging folder holding a GDI game's files and two of another game's ROMs, one
    // of them alike in both
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[
            SyntheticGdiSpec {
                game_name: "Game A",
                companion_name: Some("IP.BIN"),
                seed: 11,
                shared_audio_seed: Some(99),
                ..Default::default()
            },
            SyntheticGdiSpec {
                game_name: "Game B",
                companion_name: Some("IP.BIN"),
                seed: 22,
                shared_audio_seed: Some(99),
                ..Default::default()
            },
        ],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let staging = env.tmp_directory.join("flat");
    std::fs::create_dir(&staging).unwrap();
    for name in set.games[0].file_hashes.keys() {
        std::fs::rename(set.games[0].folder.join(name), staging.join(name)).unwrap();
    }
    std::fs::rename(
        set.games[1].folder.join("track01.bin"),
        staging.join("other.bin"),
    )
    .unwrap();
    std::fs::rename(
        set.games[1].folder.join("track02.raw"),
        staging.join("other.raw"),
    )
    .unwrap();
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;

    // when
    env.run(&["import-roms", "-u", "skip", staging.to_str().unwrap()])
        .await
        .unwrap();

    // then the GDI game is imported whole, the others on their own, and the emptied folder removed
    let full_games = find_full_games_by_system_id(&mut env.connection, system.id).await;
    let full_names: Vec<&str> = full_games.iter().map(|game| game.name.as_str()).collect();
    assert_eq!(full_names, vec!["Game A"]);
    assert_eq!(env.romfiles().await.len(), 7);
    for name in ["track01.bin", "track02.raw"] {
        let other = system_directory.join("Game B").join(name);
        assert!(other.is_file(), "missing {}", other.display());
    }
    assert!(!staging.exists());
}
