use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given a GDI game imported as a CHD and its sheet, without its IP.BIN
    let mut env = TestEnv::new().await;
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &gdi_games_sharing_tracks()[..1]);
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    let folder = &set.games[0].folder;
    let chd_path = gdi_chd(&env, &folder.join("disc.gdi"), "game-a").await;
    let sheet_path = env.tmp_directory.join("disc.gdi");
    std::fs::copy(folder.join("disc.gdi"), &sheet_path).unwrap();
    for path in [&chd_path, &sheet_path] {
        env.run(&["import-roms", "-u", "skip", path.to_str().unwrap()])
            .await
            .unwrap();
    }
    assert_eq!(env.romfiles().await.len(), 2);

    // when importing its folder, deleting what is invalid or already there
    let dump = gdi_dump(&env, folder, "dump", None);
    env.run(&["import-roms", "-d", "-u", "skip", dump.to_str().unwrap()])
        .await
        .unwrap();

    // then only IP.BIN is imported, and the tracks the CHD holds stay in the folder
    assert_eq!(env.romfiles().await.len(), 3);
    assert!(system_directory.join("Game A").join("IP.BIN").is_file());
    let full_games = find_full_games_by_system_id(&mut env.connection, system.id).await;
    assert_eq!(full_games.len(), 1);
    assert_eq!(
        file_names(&dump),
        ["disc.gdi", "track01.bin", "track02.raw", "track03.bin"]
    );
}
