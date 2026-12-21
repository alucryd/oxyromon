use super::*;
use crate::test_support::TestEnv;

#[tokio::test]
async fn test() {
    // given two GDI games alike to the last file, one of them imported and its files right in
    // the system's directory, so that no folder's name tells which
    let mut env = TestEnv::new().await;
    let [game_a, mut game_b] = gdi_games_sharing_tracks();
    game_b.seed = game_a.seed;
    let set = env.create_synthetic_gdi_set("Sega - Dreamcast", &[game_a, game_b]);
    env.run(&["import-dats", set.dat_path.to_str().unwrap()])
        .await
        .unwrap();
    let folder = set.games[0].folder.to_str().unwrap();
    env.run(&["import-roms", "-u", "skip", folder])
        .await
        .unwrap();
    let system = env.system().await;
    let system_directory = env.system_directory(&system).await;
    for romfile in env.romfiles().await {
        let path = env.romfile_path(&romfile);
        let flat_path = system_directory.join(path.file_name().unwrap());
        std::fs::rename(&path, &flat_path).unwrap();
        let stored = env.stored_path(&flat_path);
        let size = romfile.size as u64;
        update_romfile(
            &mut env.connection,
            romfile.id,
            &stored,
            size,
            Some(system.id),
        )
        .await
        .unwrap();
    }
    std::fs::remove_dir(system_directory.join("Game A")).unwrap();
    let before = romfiles_on_disk(&mut env).await;
    assert_eq!(before.len(), 5);

    // when that directory is imported, taking the first match
    env.run(&[
        "import-roms",
        "-u",
        "first",
        system_directory.to_str().unwrap(),
    ])
    .await
    .unwrap();

    // then the other game takes none of its files
    assert_eq!(romfiles_on_disk(&mut env).await, before);
}
