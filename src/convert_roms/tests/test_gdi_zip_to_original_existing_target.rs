use super::*;
use crate::test_support::{SyntheticGdiSpec, TestEnv, write_zip};

#[tokio::test]
async fn test() {
    // given two GDI games in ZIPs, a stray file where the first one's last track would go
    let mut env = TestEnv::new().await;
    let system_directory = loose_gdi_games(&mut env).await;
    env.run(&["convert-roms", "-f", "ZIP", "-a"]).await.unwrap();
    let folder = system_directory.join(BAD_GDI_GAME);
    let stray = folder.join("track03.bin");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(&stray, b"stray").unwrap();

    // when, then the first game is skipped and the second extracted
    assert_bad_gdi_game_skipped(
        &mut env,
        &system_directory,
        &["convert-roms", "-f", "ORIGINAL", "-a"],
        "track03.bin\" already exists",
    )
    .await;
    assert_eq!(std::fs::read(&stray).unwrap(), b"stray");
    assert!(
        system_directory
            .join(GOOD_GDI_GAME)
            .join("track03.bin")
            .is_file()
    );
}

#[tokio::test]
async fn test_companion_already_loose() {
    // given a GDI game in a ZIP but for its IP.BIN, loose in the game's folder
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set(
        "Sega - Dreamcast",
        &[SyntheticGdiSpec {
            game_name: GOOD_GDI_GAME,
            companion_name: Some("IP.BIN"),
            seed: 64,
            ..Default::default()
        }],
    );
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let game = &set.games[0];
    let names = ["disc.gdi", "track01.bin", "track02.raw", "track03.bin"];
    let files = names.map(|name| (name, std::fs::read(game.folder.join(name)).unwrap()));
    let entries = files
        .each_ref()
        .map(|(name, bytes)| (*name, bytes.as_slice()));
    write_zip(&game.zip_path, &entries, zip::CompressionMethod::Stored);
    let system = env.system().await;
    env.set_string("PREFER_FORMAT", "ZIP", system.id).await;
    env.import_roms(&[&game.zip_path]).await;
    let companion = game.folder.join("IP.BIN");
    env.run(&["import-roms", "--as-is", companion.to_str().unwrap()])
        .await
        .unwrap();
    let system_directory = env.system_directory(&system).await;
    let folder = system_directory.join(GOOD_GDI_GAME);
    assert!(folder.join("IP.BIN").is_file());
    let zip_path = system_directory.join(format!("{GOOD_GDI_GAME}.zip"));
    assert!(zip_path.is_file());

    // when
    env.run(&["convert-roms", "-f", "ORIGINAL", "-a"])
        .await
        .unwrap();

    // then the ZIP is extracted beside that companion
    assert!(!zip_path.exists());
    assert_eq!(dir_entry_names(&folder).len(), 5);
}
